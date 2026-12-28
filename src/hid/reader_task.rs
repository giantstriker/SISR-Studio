//! Stop synchronous HID preview reads even when the device goes quiet.
//! Cancellation targets only a dedicated read-only thread. It never closes a
//! handle in use, blocks the UI waiting for a driver, or touches a relay writer.
use std::{
    os::windows::io::AsRawHandle,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
};
use windows_sys::Win32::System::IO::CancelSynchronousIo;

static RETIRING: Mutex<Vec<(String, JoinHandle<()>)>> = Mutex::new(Vec::new());

pub(super) struct ReaderTask {
    path: String,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl ReaderTask {
    pub fn start(path: &str, run: impl FnOnce(&AtomicBool) + Send + 'static) -> Option<Self> {
        Self::spawn(path, false, run)
    }

    /// The motion page owns one preview. On a source change, enqueue the new
    /// read now, but do not open the device until the old read has retired.
    /// This wait belongs to the new worker, never to the renderer or relay.
    pub(super) fn start_preview(
        path: &'static str,
        run: impl FnOnce(&AtomicBool) + Send + 'static,
    ) -> Option<Self> {
        use std::time::Duration;
        Self::spawn(path, true, move |stop| {
            let mut delay = Duration::from_millis(1);
            while !stop.load(Ordering::Acquire) && Self::retiring(path) {
                std::thread::park_timeout(delay);
                delay = (delay * 2).min(Duration::from_millis(32));
            }
            if !stop.load(Ordering::Acquire) {
                run(stop);
            }
        })
    }

    fn spawn(
        path: &str,
        wait_for_previous: bool,
        run: impl FnOnce(&AtomicBool) + Send + 'static,
    ) -> Option<Self> {
        let mut waiting = RETIRING.lock().unwrap_or_else(|e| e.into_inner());
        waiting.retain(|(_, t)| !t.is_finished());
        if waiting.len() >= 32
            || (!wait_for_previous && waiting.iter().any(|(p, _)| p.eq_ignore_ascii_case(path)))
        {
            return None;
        }
        drop(waiting);
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let task = std::thread::Builder::new()
            .name("hid-preview".into())
            .spawn(move || {
                if !flag.load(Ordering::Acquire) {
                    run(&flag);
                }
            })
            .ok()?;
        Some(Self {
            path: path.to_owned(),
            stop,
            handle: Some(task),
        })
    }
    /// A hot switch can arrive between setting stop and the old worker
    /// actually leaving its blocking read. Do not wait on that thread.
    /// Only nudge a retired preview with the same key, never an active pad.
    pub(super) fn retiring(path: &str) -> bool {
        use std::sync::TryLockError;
        let tasks = match RETIRING.try_lock() {
            Ok(tasks) => tasks,
            Err(TryLockError::WouldBlock) => return true,
            Err(TryLockError::Poisoned(e)) => e.into_inner(),
        };
        for (p, task) in tasks.iter() {
            if p.eq_ignore_ascii_case(path) && !task.is_finished() {
                cancel(task);
                return true;
            }
        }
        false
    }

    pub fn is_finished(&self) -> bool {
        self.handle.as_ref().is_none_or(JoinHandle::is_finished)
    }
}

fn cancel(t: &JoinHandle<()>) {
    // The JoinHandle owns a live OS handle across this call. ERROR_NOT_FOUND
    // simply means there is no pending synchronous operation at this instant.
    unsafe {
        CancelSynchronousIo(t.as_raw_handle());
    }
}

impl Drop for ReaderTask {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(task) = self.handle.take()
            && !task.is_finished()
        {
            task.thread().unpark();
            cancel(&task);
            RETIRING
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push((std::mem::take(&mut self.path), task));
        }
    }
}

// Called by the existing hardware monitor. Retry a cancellation if the
// worker was between its stop check and ReadFile when the UI let it go.
pub(super) fn reap() {
    RETIRING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(_, t)| {
            if t.is_finished() {
                return false;
            }
            cancel(t);
            true
        });
}

#[test]
fn silent_reader_retires_even_if_the_device_never_sends_again() {
    use std::io::Read;
    use std::time::{Duration, Instant};
    let (mut reader, writer) = std::io::pipe().unwrap();
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let key = "test:quiet-preview";
    let worker = ReaderTask::start(key, move |stop| {
        tx.send(()).unwrap();
        let mut b = [0u8; 8];
        while !stop.load(Ordering::Acquire) {
            if !matches!(reader.read(&mut b), Ok(1..)) {
                break;
            }
        }
        tx.send(()).unwrap();
    })
    .unwrap();
    rx.recv_timeout(Duration::from_secs(3)).unwrap();
    std::thread::sleep(Duration::from_millis(3));
    drop(worker);
    let start = Instant::now();
    loop {
        reap();
        if rx.recv_timeout(Duration::from_millis(5)).is_ok() {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "reader stuck awaiting input"
        );
    }
    drop(writer);
    while RETIRING.lock().unwrap().iter().any(|(p, _)| p == key) {
        reap();
        std::thread::yield_now();
        assert!(start.elapsed() < Duration::from_secs(4));
    }
}

#[test]
fn queued_preview_waits_for_release_and_cancels_superseded_requests() {
    use std::{sync::mpsc, time::Duration};
    const KEY: &str = "test:queued-preview";
    let (send, recv) = mpsc::channel();
    let (release, hold) = mpsc::channel();
    let entered = send.clone();
    let original = ReaderTask::start(KEY, move |_| {
        entered.send(0).unwrap();
        let _ = hold.recv_timeout(Duration::from_secs(5));
    })
    .unwrap();
    assert_eq!(recv.recv_timeout(Duration::from_secs(2)), Ok(0));
    drop(original);
    assert!(ReaderTask::start(KEY, |_| {}).is_none());
    for i in 1..=12 {
        let expired = send.clone();
        let request = ReaderTask::start_preview(KEY, move |_| {
            let _ = expired.send(i);
        })
        .unwrap();
        drop(request);
    }
    let latest = ReaderTask::start_preview(KEY, move |_| {
        send.send(13).unwrap();
    })
    .unwrap();
    assert_eq!(
        recv.recv_timeout(Duration::from_millis(25)),
        Err(mpsc::RecvTimeoutError::Timeout)
    );
    release.send(()).unwrap();
    assert_eq!(recv.recv_timeout(Duration::from_secs(3)), Ok(13));
    drop(latest);
    assert!(recv.recv_timeout(Duration::from_secs(2)).is_err());
    reap();
}

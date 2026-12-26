//! Per-attachment feedback. One sleeping writer, one latest pulse, and a stop
//! barrier. Device I/O is never performed while holding the mailbox lock.
use super::super::mapped;
use std::{
    os::windows::io::AsRawHandle,
    sync::{Arc, Condvar, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const MAX_AGE: Duration = Duration::from_millis(300);
const AUTO_STOP: Duration = Duration::from_millis(450);

pub(in crate::hid) trait Output: Send + 'static {
    fn rumble(&mut self, large: u8, small: u8) -> bool;
    fn nudge(&mut self) {}
    fn acknowledge(&self, seq: u64, ok: bool) {
        mapped::acknowledge(seq, ok);
    }
}

#[derive(Default)]
struct Mailbox {
    latest: Option<(u64, u8, u8, Instant)>,
    stop: bool,
    nudge: bool,
    closed: bool,
}
enum Action {
    Pulse(u64, u8, u8, Instant),
    Stop,
    Nudge,
    Exit,
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Mailbox>,
    wake: Condvar,
}

impl Shared {
    fn next(&self, deadline: Option<Instant>) -> Action {
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if q.closed {
                return Action::Exit;
            }
            if std::mem::take(&mut q.stop) {
                return Action::Stop;
            }
            if let Some((seq, l, r, at)) = q.latest.take() {
                return Action::Pulse(seq, l, r, at);
            }
            if std::mem::take(&mut q.nudge) {
                return Action::Nudge;
            }
            q = if let Some(end) = deadline {
                let Some(wait) = end.checked_duration_since(Instant::now()) else {
                    return Action::Stop;
                };
                self.wake
                    .wait_timeout(q, wait)
                    .unwrap_or_else(|e| e.into_inner())
                    .0
            } else {
                self.wake.wait(q).unwrap_or_else(|e| e.into_inner())
            }
        }
    }

    fn run(&self, mut output: impl Output) {
        let mut deadline = None;
        loop {
            match self.next(deadline) {
                Action::Pulse(seq, large, small, at) => {
                    if at.elapsed() > MAX_AGE {
                        output.acknowledge(seq, false);
                        continue;
                    }
                    let ok = output.rumble(large, small);
                    output.acknowledge(seq, ok);
                    // Even an unconfirmed transfer may have reached the pad.
                    deadline = Some(at + AUTO_STOP);
                }
                Action::Stop => {
                    deadline = if output.rumble(0, 0) {
                        None
                    } else {
                        Some(Instant::now() + AUTO_STOP)
                    };
                }
                Action::Nudge => output.nudge(),
                Action::Exit => {
                    if deadline.is_some() {
                        output.rumble(0, 0);
                    }
                    break;
                }
            }
        }
    }
}

#[derive(Default)]
pub(in crate::hid) struct Feedback {
    writer: Option<(Arc<Shared>, JoinHandle<()>)>,
}

impl Feedback {
    fn post<O: Output>(
        &mut self,
        source: impl FnOnce() -> O,
        pulse: Option<(u64, u8, u8, Instant)>,
    ) {
        if self.writer.is_none() {
            let shared = Arc::new(Shared::default());
            let worker = Arc::clone(&shared);
            let output = source();
            let task = thread::Builder::new()
                .name("controller-feedback".into())
                .spawn(move || worker.run(output));
            let Ok(task) = task else {
                if let Some((seq, _, _, _)) = pulse {
                    mapped::acknowledge(seq, false);
                }
                return;
            };
            self.writer = Some((shared, task));
        }
        let Some((shared, _)) = &self.writer else {
            return;
        };
        let mut q = shared.queue.lock().unwrap_or_else(|e| e.into_inner());
        match pulse {
            None => q.nudge = true,
            Some((_, 0, 0, _)) => {
                q.latest = None;
                q.stop = true;
            }
            Some(pulse) => q.latest = Some(pulse),
        }
        drop(q);
        shared.wake.notify_one();
    }

    pub(in crate::hid) fn poll<O: Output>(&mut self, source: impl FnOnce() -> O) {
        let mut seq = 0;
        if let Some((large, small)) = mapped::take_rumble(&mut seq) {
            self.post(source, Some((seq, large, small, Instant::now())));
        }
    }

    pub(in crate::hid) fn nudge<O: Output>(&mut self, source: impl FnOnce() -> O) {
        self.post(source, None);
    }

    pub(in crate::hid) fn close(&mut self) {
        if let Some((shared, task)) = self.writer.take() {
            shared
                .queue
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .closed = true;
            shared.wake.notify_one();
            // Native HID's final fallback is synchronous. If a driver stalls on
            // removal, request cancellation on this writer only. Joining still
            // guards the lifetime of its buffers and any outstanding transfers.
            unsafe {
                use windows_sys::Win32::{
                    Foundation::WAIT_TIMEOUT,
                    System::{IO::CancelSynchronousIo, Threading::WaitForSingleObject},
                };
                let handle = task.as_raw_handle();
                while WaitForSingleObject(handle, 750) == WAIT_TIMEOUT {
                    CancelSynchronousIo(handle);
                }
            }
            let _ = task.join();
        }
    }
}

impl Drop for Feedback {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, Sender, channel};

    #[derive(Debug, PartialEq)]
    enum Log {
        Write(u8, u8),
        Ack(u64, bool),
        Nudge,
    }

    struct Probe(Sender<Log>, Option<Receiver<()>>);
    impl Output for Probe {
        fn rumble(&mut self, l: u8, r: u8) -> bool {
            self.0.send(Log::Write(l, r)).unwrap();
            if let Some(release) = self.1.take() {
                release.recv_timeout(Duration::from_secs(3)).unwrap();
            }
            l != 42
        }
        fn acknowledge(&self, seq: u64, ok: bool) {
            self.0.send(Log::Ack(seq, ok)).unwrap();
        }
        fn nudge(&mut self) {
            self.0.send(Log::Nudge).unwrap();
        }
    }

    fn read(rx: &Receiver<Log>) -> Log {
        rx.recv_timeout(Duration::from_secs(3)).unwrap()
    }
    fn never() -> Probe {
        panic!("one writer per attachment")
    }

    #[test]
    fn slow_output_cannot_block_producer_and_stop_wins() {
        let mut f = Feedback::default();
        let (tx, rx) = channel();
        let (release, blocked) = channel();
        f.post(|| Probe(tx, Some(blocked)), Some((1, 2, 3, Instant::now())));
        assert_eq!(read(&rx), Log::Write(2, 3));
        for i in 2..1002 {
            f.post(never, Some((i, 4, 5, Instant::now())));
        }
        f.post(never, Some((1002, 0, 0, Instant::now())));
        f.post(never, Some((1003, 42, 6, Instant::now())));
        f.nudge(never);
        assert!(rx.try_recv().is_err()); // no acknowledgement until write returns
        release.send(()).unwrap();
        assert_eq!(read(&rx), Log::Ack(1, true));
        assert_eq!(read(&rx), Log::Write(0, 0));
        assert_eq!(read(&rx), Log::Write(42, 6));
        assert_eq!(read(&rx), Log::Ack(1003, false));
        assert_eq!(read(&rx), Log::Nudge);
        f.close();
        assert_eq!(read(&rx), Log::Write(0, 0)); // even after an uncertain write
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn expiry_and_watchdog_are_independent_of_input_reports() {
        let mut f = Feedback::default();
        let (tx, rx) = channel();
        f.post(
            || Probe(tx, None),
            Some((5, 23, 42, Instant::now() - Duration::from_secs(1))),
        );
        assert_eq!(read(&rx), Log::Ack(5, false));
        f.post(never, Some((6, 4, 8, Instant::now())));
        assert_eq!(read(&rx), Log::Write(4, 8));
        assert_eq!(read(&rx), Log::Ack(6, true));
        assert_eq!(read(&rx), Log::Write(0, 0));
        drop(f);
        assert!(rx.try_recv().is_err());
    }
}

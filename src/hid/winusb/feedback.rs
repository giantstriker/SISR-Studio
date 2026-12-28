//! Per-attachment feedback. One sleeping writer, one latest pulse, and a stop
//! barrier. Device I/O is never performed while holding the mailbox lock.
use super::super::mapped;
use std::{
    os::windows::io::AsRawHandle,
    sync::{Arc, Condvar, Mutex, Weak},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const AUTO_STOP: Duration = Duration::from_millis(450);

// The bundled SDL drivers space Pro Controller reports at least 30 ms
// apart and refresh at 50 ms. The Pro 2 consumes a new sample every 12 ms.
#[derive(Clone, Copy)]
pub(in crate::hid) enum Timing {
    Latched,
    Switch,
    Switch2,
}

impl Timing {
    fn limits(self) -> (Duration, Option<Duration>) {
        let ms = Duration::from_millis;
        match self {
            Self::Latched => (Duration::ZERO, None),
            Self::Switch => (ms(30), Some(ms(50))),
            Self::Switch2 => (ms(12), Some(ms(12))),
        }
    }
}

pub(in crate::hid) trait Output: Send + 'static {
    fn timing(&self) -> Timing {
        Timing::Latched
    }
    fn rumble(&mut self, large: u8, small: u8) -> bool;
    fn prepare(&mut self) {}
    fn nudge(&mut self) {}
    fn acknowledge(&self, seq: u64, ok: bool) {
        mapped::acknowledge(seq, ok);
    }
}

#[derive(Default)]
struct Mailbox {
    latest: Option<(u64, u8, u8, Instant)>,
    stop: Option<u64>,
    nudge: bool,
    closed: bool,
}
enum Action {
    Pulse(u64, u8, u8, Instant),
    Stop(u64),
    Timer,
    Nudge,
    Exit,
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Mailbox>,
    wake: Condvar,
}

// Only a physical reader publishes a mailbox. Producers never own the
// reader, never touch HID handles and do not wait for the next input packet.
#[derive(Default)]
struct Relay(Mutex<Weak<Shared>>);
static RELAY: Relay = Relay(Mutex::new(Weak::new()));

impl Relay {
    fn attach(&self, shared: &Arc<Shared>) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Arc::downgrade(shared);
    }

    fn submit(&self, pulse: (u64, u8, u8, Instant)) -> bool {
        let writer = self.0.lock().unwrap_or_else(|e| e.into_inner()).upgrade();
        writer.is_some_and(|w| w.enqueue(Some(pulse)))
    }
}

pub(in crate::hid) fn submit(seq: u64, left: u8, right: u8) -> bool {
    RELAY.submit((seq, left, right, Instant::now()))
}

impl Shared {
    fn enqueue(&self, pulse: Option<(u64, u8, u8, Instant)>) -> bool {
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        if q.closed {
            return false;
        }
        match pulse {
            None => q.nudge = true,
            Some((seq, 0, 0, _)) => {
                q.latest = None;
                q.stop = Some(seq);
            }
            Some(pulse) => q.latest = Some(pulse),
        }
        drop(q);
        self.wake.notify_one();
        true
    }

    fn next(&self, earliest: Instant, deadline: Option<Instant>) -> Action {
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if q.closed {
                return Action::Exit;
            }
            // While rate limited, collect changes in the same one-slot mailbox.
            // A stop takes priority over every later nonzero command.
            if let Some(wait) = earliest.checked_duration_since(Instant::now()) {
                q = self
                    .wake
                    .wait_timeout(q, wait)
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
                continue;
            }
            if let Some(seq) = q.stop.take() {
                return Action::Stop(seq);
            }
            if let Some((seq, l, r, at)) = q.latest.take() {
                return Action::Pulse(seq, l, r, at);
            }
            if std::mem::take(&mut q.nudge) {
                return Action::Nudge;
            }
            q = if let Some(end) = deadline {
                let Some(wait) = end.checked_duration_since(Instant::now()) else {
                    return Action::Timer;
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
        output.prepare();
        let (minimum, period) = output.timing().limits();
        let mut earliest = Instant::now();
        let mut deadline = None;
        let mut refresh = None;
        loop {
            let wake = match (deadline, refresh) {
                (Some(stop), Some((at, _, _))) => Some(std::cmp::min(at, stop)),
                _ => deadline,
            };
            let action = self.next(earliest, wake);
            match action {
                Action::Pulse(seq, large, small, at) => {
                    if at.elapsed() > mapped::RUMBLE_MAX_AGE {
                        output.acknowledge(seq, false);
                        continue;
                    }
                    let ok = output.rumble(large, small);
                    output.acknowledge(seq, ok);
                    // Refreshes do not count as new game input. Only a producer
                    // can extend this watchdog, even when the UI stops ticking.
                    deadline = Some(at + AUTO_STOP);
                    refresh = period
                        .filter(|_| ok)
                        .map(|p| (Instant::now() + p, large, small));
                }
                Action::Timer if deadline.is_some_and(|end| Instant::now() < end) => {
                    if let Some((_, large, small)) = refresh.take()
                        && output.rumble(large, small)
                    {
                        refresh = period.map(|p| (Instant::now() + p, large, small));
                    }
                }
                Action::Stop(_) | Action::Timer => {
                    refresh = None;
                    let stopped = output.rumble(0, 0);
                    if let Action::Stop(seq) = action {
                        output.acknowledge(seq, stopped);
                    }
                    deadline = if stopped {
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
            earliest = Instant::now() + minimum;
        }
    }
}

#[derive(Default)]
pub(in crate::hid) struct Feedback {
    writer: Option<(Arc<Shared>, JoinHandle<()>)>,
}

impl Feedback {
    fn start<O: Output>(&mut self, source: impl FnOnce() -> O) -> Option<&Arc<Shared>> {
        if self.writer.is_none() {
            let shared = Arc::new(Shared::default());
            let worker = Arc::clone(&shared);
            let output = source();
            let task = thread::Builder::new()
                .name("controller-feedback".into())
                .spawn(move || worker.run(output))
                .ok()?;
            self.writer = Some((shared, task));
        }
        self.writer.as_ref().map(|(shared, _)| shared)
    }

    pub(in crate::hid) fn bind(&mut self, output: impl Output) {
        if let Some(shared) = self.start(|| output) {
            RELAY.attach(shared);
        }
    }

    pub(in crate::hid) fn post<O: Output>(
        &mut self,
        source: impl FnOnce() -> O,
        pulse: Option<(u64, u8, u8, Instant)>,
    ) {
        if !self.start(source).is_some_and(|w| w.enqueue(pulse))
            && let Some((seq, _, _, _)) = pulse
        {
            mapped::acknowledge(seq, false);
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

    struct Streamed(Sender<Log>, Timing);
    impl Output for Streamed {
        fn timing(&self) -> Timing {
            self.1
        }
        fn rumble(&mut self, l: u8, r: u8) -> bool {
            self.0.send(Log::Write(l, r)).unwrap();
            true
        }
        fn acknowledge(&self, seq: u64, ok: bool) {
            self.0.send(Log::Ack(seq, ok)).unwrap();
        }
    }

    #[test]
    fn switch_refreshes_keep_the_last_value_but_cannot_extend_the_watchdog() {
        for timing in [Timing::Switch, Timing::Switch2] {
            let (tx, rx) = channel();
            let mut f = Feedback::default();
            let at = Instant::now();
            f.post(|| Streamed(tx, timing), Some((4, 77, 19, at)));
            assert_eq!(read(&rx), Log::Write(77, 19));
            assert_eq!(read(&rx), Log::Ack(4, true));
            assert_eq!(read(&rx), Log::Write(77, 19));
            assert!(at.elapsed() >= timing.limits().0);
            loop {
                let event = read(&rx);
                if event == Log::Write(0, 0) {
                    break;
                }
                assert_eq!(event, Log::Write(77, 19));
                assert!(at.elapsed() < Duration::from_secs(3));
            }
            assert!(at.elapsed() >= AUTO_STOP);
            f.close();
            assert!(rx.try_recv().is_err());
        }
    }

    #[test]
    fn switch_stop_cancels_refresh_and_wins_over_a_queued_pulse() {
        let (tx, rx) = channel();
        let mut f = Feedback::default();
        f.post(
            || Streamed(tx, Timing::Switch),
            Some((1, 7, 8, Instant::now())),
        );
        assert_eq!(read(&rx), Log::Write(7, 8));
        assert_eq!(read(&rx), Log::Ack(1, true));
        f.post(never, Some((2, 0, 0, Instant::now())));
        f.post(never, Some((3, 27, 21, Instant::now())));
        expect_stop(&rx, Log::Write(7, 8));
        assert_eq!(read(&rx), Log::Ack(2, true));
        assert_eq!(read(&rx), Log::Write(27, 21));
        assert_eq!(read(&rx), Log::Ack(3, true));
        f.post(never, Some((4, 0, 0, Instant::now())));
        expect_stop(&rx, Log::Write(27, 21));
        assert_eq!(read(&rx), Log::Ack(4, true));
        f.close();
        assert!(rx.try_recv().is_err());
    }

    fn expect_stop(rx: &Receiver<Log>, previous: Log) {
        for _ in 0..128 {
            let event = read(rx);
            if event == Log::Write(0, 0) {
                return;
            }
            assert_eq!(event, previous);
        }
        panic!("switch refresh did not stop");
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
        assert_eq!(read(&rx), Log::Ack(1002, true));
        assert_eq!(read(&rx), Log::Write(42, 6));
        assert_eq!(read(&rx), Log::Ack(1003, false));
        assert_eq!(read(&rx), Log::Nudge);
        f.close();
        assert_eq!(read(&rx), Log::Write(0, 0)); // even after an uncertain write
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn relay_writes_without_an_input_report_and_never_replays_after_reconnect() {
        let port = Relay::default();
        let mut f = Feedback::default();
        let (tx, rx) = channel();
        assert!(!port.submit((7, 13, 22, Instant::now())));
        port.attach(f.start(|| Probe(tx, None)).unwrap());
        assert!(port.submit((8, 17, 29, Instant::now())));
        assert_eq!(read(&rx), Log::Write(17, 29));
        assert_eq!(read(&rx), Log::Ack(8, true));
        assert!(port.submit((9, 0, 0, Instant::now())));
        assert_eq!(read(&rx), Log::Write(0, 0));
        assert_eq!(read(&rx), Log::Ack(9, true));
        f.close();
        assert!(!port.submit((10, 13, 22, Instant::now())));
        let (tx, next) = channel();
        port.attach(f.start(|| Probe(tx, None)).unwrap());
        assert!(port.submit((11, 14, 7, Instant::now())));
        assert_eq!(read(&next), Log::Write(14, 7));
        assert_eq!(read(&next), Log::Ack(11, true));
        f.close();
        assert_eq!(read(&next), Log::Write(0, 0));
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

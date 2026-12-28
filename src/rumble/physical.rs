//! A user-initiated motor check while Steam/game controls native rumble.
//! This path has no emulator feedback, so it can never pass a relay probe.
use std::time::{Duration, Instant};

pub(super) const LENGTH_MS: u32 = 240;
const TIMEOUT: Duration = Duration::from_millis(1400);

// SDL takes a duration and owns its stop. Native writers return a sequence
// number and need their own stop on the same attachment.
pub(super) struct MotorTest {
    started: Instant,
    pulse: Option<u64>,
    accepted: bool,
    stop: Option<u64>,
}

impl MotorTest {
    pub(super) fn new(now: Instant, pulse: Option<u64>) -> Self {
        Self {
            started: now,
            pulse,
            accepted: false,
            stop: None,
        }
    }

    // Called only on a terminal result. A negative pulse receipt can
    // fall back to the same verified SDL pad once. A timeout may still
    // complete later, so it must never cause a second pulse.
    pub(super) fn retry_rejected(
        &mut self,
        now: Instant,
        retry: impl FnOnce(u64) -> bool,
    ) -> bool {
        if !self.accepted
            && now.saturating_duration_since(self.started) < TIMEOUT
            && let Some(seq) = self.pulse
            && retry(seq)
        {
            *self = Self::new(now, None);
            return true;
        }
        false
    }

    pub(super) fn poll(
        &mut self,
        now: Instant,
        receipt: impl Fn(u64) -> Option<bool>,
        stop: impl FnOnce(u64) -> Option<u64>,
    ) -> Option<&'static str> {
        let elapsed = now.saturating_duration_since(self.started);
        let due = elapsed >= Duration::from_millis(LENGTH_MS.into());
        let Some(seq) = self.pulse else {
            return due.then_some("已发送实体手柄测试振动，请确认振感");
        };
        if !self.accepted {
            match receipt(seq) {
                Some(true) => self.accepted = true,
                Some(false) => return Some("实体手柄测试写入失败"),
                None if elapsed >= TIMEOUT => return Some("实体手柄写入未确认"),
                None => return None,
            }
        }
        if !due {
            return None;
        }
        if self.stop.is_none() {
            self.stop = stop(seq);
        }
        let unconfirmed = "已写入实体手柄，停振未确认";
        let Some(stop_seq) = self.stop else {
            return Some(unconfirmed);
        };
        match receipt(stop_seq) {
            Some(true) => Some("实体手柄测试已写入并停振，请确认振感"),
            Some(false) => Some(unconfirmed),
            None if elapsed >= TIMEOUT => Some(unconfirmed),
            None => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_mode_waits_for_its_own_pulse_and_stop_and_stops_only_once() {
        let now = Instant::now();
        let end = now + Duration::from_millis(240);
        let mut test = MotorTest::new(now, Some(42));
        assert_eq!(
            test.poll(now, |seq| (seq == 41).then_some(true), |_| panic!()),
            None
        );
        assert_eq!(
            test.poll(now, |seq| (seq == 42).then_some(true), |_| panic!()),
            None
        );
        assert_eq!(
            test.poll(
                end,
                |_| None,
                |seq| {
                    assert_eq!(seq, 42);
                    Some(44)
                }
            ),
            None
        );
        assert_eq!(
            test.poll(end, |seq| (seq == 43).then_some(true), |_| panic!()),
            None
        );
        assert_eq!(
            test.poll(end, |seq| (seq == 44).then_some(true), |_| panic!()),
            Some("实体手柄测试已写入并停振，请确认振感")
        );
    }

    #[test]
    fn retry_is_bounded_and_cannot_repeat_a_stop_or_late_pulse() {
        let start = Instant::now();
        let mut test = MotorTest::new(start, Some(5));
        assert_eq!(
            test.poll(start, |_| Some(false), |_| panic!()),
            Some("实体手柄测试写入失败")
        );
        assert!(test.retry_rejected(start, |seq| seq == 5));
        assert!(!test.retry_rejected(start, |_| panic!()));
        let end = start + TIMEOUT;
        assert_eq!(
            test.poll(end, |_| panic!(), |_| panic!()),
            Some("已发送实体手柄测试振动，请确认振感")
        );
        let mut pending = MotorTest::new(start, Some(6));
        assert!(!pending.retry_rejected(end, |_| panic!()));
        let mut played = MotorTest::new(start, Some(7));
        assert!(played.poll(start, |_| Some(true), |_| panic!()).is_none());
        assert!(!played.retry_rejected(start, |_| panic!()));
    }

    #[test]
    fn native_test_does_not_write_over_sdl_or_pass_a_stale_or_rejected_receipt() {
        let now = Instant::now();
        let end = now + TIMEOUT;
        assert_eq!(
            MotorTest::new(now, None).poll(end, |_| panic!(), |_| panic!()),
            Some("已发送实体手柄测试振动，请确认振感")
        );
        assert_eq!(
            MotorTest::new(now, Some(2)).poll(end, |_| None, |_| panic!()),
            Some("实体手柄写入未确认")
        );
        assert_eq!(
            MotorTest::new(now, Some(2)).poll(end, |_| Some(false), |_| panic!()),
            Some("实体手柄测试写入失败")
        );
        assert_eq!(
            MotorTest::new(now, Some(2)).poll(end, |_| Some(true), |_| None),
            Some("已写入实体手柄，停振未确认")
        );
    }
}

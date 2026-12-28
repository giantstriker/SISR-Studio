//! A USB device can stay enumerated while Steam has temporarily lost its
//! feedback owner. Only manual tests wait here. Live game packets never do.
use std::time::{Duration, Instant};

const STABLE: Duration = Duration::from_millis(80);
const MAX_WAIT: Duration = Duration::from_millis(1200);

#[derive(Clone, Copy)]
pub(super) struct Request {
    pub at: Instant,
    pub button: u8,
    pub model: Option<i32>, // None is a physical-only check in game mode.
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum State {
    Hidden,
    Physical,
    Offline,
    Connecting,
    Ready,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Action {
    None,
    Waiting,
    Expired,
    Start(u8),
}

// Owned by the mixer for exactly one physical attachment and output model.
// No delayed task lives beyond a disconnect, page exit or mode change.
#[derive(Default)]
pub(super) struct Gate {
    ready_since: Option<Instant>,
    pending: Option<Request>,
}

impl Gate {
    pub(super) fn poll(&mut self, now: Instant, state: State, request: Option<Request>) -> Action {
        if state != State::Ready {
            self.ready_since = None;
        } else {
            self.ready_since.get_or_insert(now);
        }
        if matches!(state, State::Hidden | State::Offline | State::Physical) {
            // Never turn a pending round trip into a direct motor test.
            // Clear its waiting message even when leaving the settings page.
            let cancelled = self.pending.take().is_some();
            if state == State::Hidden || request.is_none() {
                return if cancelled {
                    Action::Expired
                } else {
                    Action::None
                };
            }
        }
        if let Some(req) = request {
            // A double click replaces the motor selection, not the deadline.
            self.pending.get_or_insert(req).button = req.button;
        }
        let Some(req) = self.pending else {
            return Action::None;
        };
        if now.saturating_duration_since(req.at) >= MAX_WAIT {
            self.pending = None;
            return Action::Expired;
        }
        if state == State::Connecting
            || self
                .ready_since
                .is_some_and(|t| now.saturating_duration_since(t) < STABLE)
        {
            return Action::Waiting;
        }
        self.pending = None;
        // test_plan reports the normal reason for an explicit offline click.
        Action::Start(req.button)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(at: Instant, button: u8) -> Option<Request> {
        Some(Request {
            at,
            button,
            model: Some(1),
        })
    }

    #[test]
    fn reconnect_waits_for_feedback_even_if_usb_was_never_unplugged() {
        let now = Instant::now();
        let mut gate = Gate::default();
        assert_eq!(
            gate.poll(now, State::Connecting, request(now, 3)),
            Action::Waiting
        );
        let rebind = now + Duration::from_millis(826);
        assert_eq!(gate.poll(rebind, State::Ready, None), Action::Waiting);
        assert_eq!(
            gate.poll(rebind + STABLE, State::Ready, None),
            Action::Start(3)
        );
        assert_eq!(gate.poll(rebind + STABLE, State::Ready, None), Action::None);
        assert_eq!(
            gate.poll(rebind + STABLE, State::Ready, request(rebind, 1)),
            Action::Start(1)
        );
    }

    #[test]
    fn interruptions_cannot_launch_late_pulses_on_another_page_or_route() {
        let now = Instant::now();
        for state in [State::Hidden, State::Offline, State::Physical] {
            let mut gate = Gate::default();
            assert_eq!(
                gate.poll(now, State::Connecting, request(now, 2)),
                Action::Waiting
            );
            assert_eq!(gate.poll(now, state, None), Action::Expired);
            assert_eq!(gate.poll(now, State::Ready, None), Action::None);
            assert_eq!(gate.poll(now + STABLE, State::Ready, None), Action::None);
        }
        let mut gate = Gate::default();
        assert_eq!(
            gate.poll(now, State::Physical, request(now, 2)),
            Action::Start(2)
        );
        assert_eq!(
            gate.poll(now, State::Offline, request(now, 0)),
            Action::Start(0)
        );
        assert_eq!(gate.poll(now, State::Hidden, request(now, 2)), Action::None);
    }

    #[test]
    fn only_the_last_button_is_sent_after_a_short_reconnect() {
        let now = Instant::now();
        let mut gate = Gate::default();
        gate.poll(now, State::Connecting, request(now, 1));
        gate.poll(now + STABLE, State::Ready, request(now + STABLE, 2));
        assert_eq!(
            gate.poll(now + STABLE * 2, State::Ready, None),
            Action::Start(2)
        );
        assert_eq!(
            gate.poll(now + STABLE * 3, State::Ready, None),
            Action::None
        );
    }

    #[test]
    fn restart_requires_continuous_readiness_and_never_extends_a_click() {
        let now = Instant::now();
        let mut gate = Gate::default();
        gate.poll(now, State::Ready, request(now, 1));
        gate.poll(now + STABLE / 2, State::Connecting, None);
        assert_eq!(gate.poll(now + STABLE, State::Ready, None), Action::Waiting);
        let end = now + MAX_WAIT;
        gate.poll(end - STABLE, State::Connecting, request(end - STABLE, 3));
        assert_eq!(gate.poll(end, State::Ready, None), Action::Expired);
        assert_eq!(gate.poll(end + STABLE, State::Ready, None), Action::None);
        assert_eq!(
            gate.poll(end + STABLE, State::Ready, request(now, 0)),
            Action::Expired
        );
    }
}

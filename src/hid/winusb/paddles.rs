//! Out-of-band back buttons for an authenticated DS4 bridge. This runs on
//! the physical reader, independently of the UI, and never alters the relay.
//! Only a changed mask or a held-state heartbeat crosses the C ABI.
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Feed {
    last: Option<(u64, u8, Instant)>,
}
impl Feed {
    fn next(&mut self, epoch: u64, native: u32, now: Instant) -> Option<(u64, u8)> {
        let keys = ((native >> 5) & 15) as u8;
        if epoch == 0 || (keys == 0 && self.last.is_none()) {
            return None;
        }
        if let Some((old_epoch, old_keys, at)) = self.last
            && epoch == old_epoch
            && keys == old_keys
            && now.saturating_duration_since(at) < Duration::from_millis(60)
        {
            return None;
        }
        self.last = (keys != 0).then_some((epoch, keys, now));
        Some((epoch, keys))
    }
    pub(super) fn submit(&mut self, native: u32) {
        if !super::super::mapped::source_bridge() {
            self.release();
            return;
        }
        if let Some((epoch, keys)) = self.next(super::source_epoch(), native, Instant::now()) {
            crate::engine::bridge_paddles(epoch, keys);
        }
    }
    pub(super) fn release(&mut self) {
        if let Some((epoch, _, _)) = self.last.take() {
            crate::engine::bridge_paddles(epoch, 0);
        }
    }
}
impl Drop for Feed {
    fn drop(&mut self) {
        self.release();
    }
}

#[test]
fn only_back_controls_cross_the_relay_and_a_release_is_never_coalesced() {
    let mut feed = Feed::default();
    let now = Instant::now();
    assert_eq!(feed.next(0, u32::MAX, now), None);
    assert_eq!(
        feed.next(1, (1 << 11) | (1 << 10) | (1 << 9) | 3, now),
        None
    );
    assert_eq!(
        feed.next(1, (1 << 5) | (1 << 8) | (1 << 10), now),
        Some((1, 9))
    );
    assert_eq!(feed.next(1, 9 << 5, now), None);
    let later = now + Duration::from_millis(80);
    assert_eq!(feed.next(1, 9 << 5, later), Some((1, 9)));
    assert_eq!(feed.next(2, 9 << 5, later), Some((2, 9)));
    assert_eq!(feed.next(2, 0, later), Some((2, 0)));
    assert_eq!(feed.next(2, 0, later), None);
}

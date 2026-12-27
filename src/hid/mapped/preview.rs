//! Verified standalone output only. Source DS4 uses a different pipe and is
//! never counted as the controller exposed to games.
use crate::engine::output::{Report, Reports};
use std::{
    collections::VecDeque,
    io::Read,
    sync::{
        Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

static ID: AtomicU32 = AtomicU32::new(0);
static FEED: Mutex<Option<Feed>> = Mutex::new(None);
struct Feed {
    id: u32,
    model: i32,
    packets: VecDeque<[u8; 24]>,
    serial: Option<u32>,
    updated: Instant,
}
impl Feed {
    fn new(id: u32, model: i32) -> Self {
        Self {
            id,
            model,
            packets: VecDeque::new(),
            serial: None,
            updated: Instant::now(),
        }
    }
    fn push(&mut self, frame: [u8; 24]) -> bool {
        let Some(r) = Report::read(&frame) else {
            return false;
        };
        if r.generation != self.id || r.model != self.model || !r.mapped {
            return false;
        }
        if self.serial.is_some_and(|s| s.wrapping_add(1) != r.serial) {
            self.packets.clear();
        }
        if self.packets.len() >= 64 {
            self.packets.pop_front();
        }
        self.serial = Some(r.serial);
        self.updated = Instant::now();
        self.packets.push_back(frame);
        true
    }
    fn snapshot(&self, cursor: u64) -> Option<Reports> {
        if self.updated.elapsed() >= Duration::from_millis(950) {
            return None;
        }
        let count = if cursor == 0 {
            1
        } else if self.id == ((cursor >> 32) as u32) {
            self.serial?.wrapping_sub(cursor as u32).max(1) as usize
        } else {
            self.packets.len()
        };
        Reports::from_pipe(
            self.packets
                .iter()
                .skip(self.packets.len().saturating_sub(count)),
        )
    }
}

pub(super) fn next_id() -> u32 {
    loop {
        let id = ID.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        if id != 0 {
            return id;
        }
    }
}
pub(super) fn begin(id: u32, model: i32) {
    if let Ok(mut guard) = FEED.lock() {
        *guard = Some(Feed::new(id, model));
    }
}
pub(super) fn stop() {
    if let Ok(mut guard) = FEED.lock() {
        *guard = None;
    }
}

pub(super) fn consume(id: u32, mut reader: impl Read) {
    let mut bytes = [0; 24];
    while reader.read_exact(&mut bytes).is_ok() {
        let Ok(mut guard) = FEED.lock() else { return };
        let Some(feed) = guard.as_mut().filter(|f| f.id == id) else {
            return;
        };
        if !feed.push(bytes) {
            break;
        }
    }
    if let Ok(mut guard) = FEED.lock()
        && guard.as_ref().is_some_and(|f| f.id == id)
    {
        *guard = None;
    }
}
pub(crate) fn standalone_reports(cursor: u64) -> Option<Reports> {
    if !super::started() || super::source_bridge() || super::pending() {
        return None;
    }
    FEED.lock().ok()?.as_ref()?.snapshot(cursor)
}

#[test]
fn standalone_feed_tracks_only_its_model_and_generation() {
    for model in 1..=3 {
        let mut feed = Feed::new(11, model);
        let make = |n: u32| {
            let mut b = [0; 24];
            b[..4].copy_from_slice(&[1, model as u8, 1, 0]);
            b[4..8].copy_from_slice(&11u32.to_le_bytes());
            b[8..12].copy_from_slice(&n.to_le_bytes());
            b[12] = (n % 2) as u8;
            b
        };
        let mut old = make(1);
        old[4] = 10;
        assert!(!feed.push(old));
        let mut other = make(1);
        other[1] = 5;
        assert!(!feed.push(other));
        for i in 1..=96 {
            assert!(feed.push(make(i)));
        }
        assert_eq!(feed.snapshot(0).unwrap().iter().count(), 1);
        let b = feed.snapshot(11 << 32 | 94).unwrap();
        assert_eq!(b.iter().map(|r| r.keys).collect::<Vec<_>>(), [1, 0]);
        assert!(feed.push(make(100)));
        assert_eq!(feed.snapshot(11 << 32 | 95).unwrap().iter().count(), 1);
        feed.updated -= Duration::from_secs(1);
        assert!(feed.snapshot(0).is_none());
    }
}

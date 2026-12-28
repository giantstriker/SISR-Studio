//! Heartbeat of the window thread. The observer never calls Slint, SDL or
//! the relay DLL and never tries to terminate a blocked device operation.
use std::{
    sync::{Arc, atomic::{AtomicU64, Ordering::Relaxed}},
    time::{Duration, Instant},
};

static BEAT: AtomicU64 = AtomicU64::new(0);
const PHASES: [&str; 16] = [
    "events", "engine", "access", "reports", "SDL update", "SDL enumerate",
    "SDL open", "pad state", "motors", "preview", "selection", "layout",
    "Steam sync", "SDL close", "inventory", "output switch",
];

#[repr(u8)]
pub(crate) enum Phase {
    Events, Engine, Access, Reports, SdlUpdate, SdlEnumerate, SdlOpen, PadState,
    Motors, Preview, Selection, Layout, SteamSync, SdlClose, Inventory, Switch,
}

pub(crate) fn mark(phase: Phase) {
    // Only the event loop writes. Count ticks even if the observer samples
    // exactly the same phase on two successive passes.
    let next = (BEAT.load(Relaxed) & !15).wrapping_add(16);
    BEAT.store(next | phase as u64, Relaxed);
}

#[derive(Default)]
struct Watch {
    last: u64,
    since: Option<Instant>,
    reported: bool,
}

impl Watch {
    fn observe(&mut self, now: Instant, beat: u64) -> Option<String> {
        let previous = self.last;
        let elapsed = now.saturating_duration_since(*self.since.get_or_insert(now));
        let phase = PHASES[(previous & 15) as usize];
        if previous != beat {
            self.last = beat;
            self.since = Some(now);
            if std::mem::take(&mut self.reported) {
                return Some(format!("UI resumed after {}ms phase={phase}", elapsed.as_millis()));
            }
        } else if beat != 0 && !self.reported && elapsed >= Duration::from_secs(2) {
            self.reported = true;
            return Some(format!("UI stalled >=2000ms phase={phase}"));
        }
        None
    }
}

pub(crate) fn start() -> Arc<()> {
    let guard = Arc::new(());
    let lifetime = Arc::downgrade(&guard);
    let path = crate::root().join("Data/output-switch.log");
    let _ = std::thread::Builder::new().name("ui-watch".into()).spawn(move || {
        let mut watch = Watch::default();
        loop {
            std::thread::sleep(Duration::from_millis(500));
            if lifetime.upgrade().is_none() {
                break;
            }
            if let Some(message) = watch.observe(Instant::now(), BEAT.load(Relaxed)) {
                crate::runtime_log::append(&path, &message);
            }
        }
    });
    guard
}

#[test]
fn no_alarm_on_same_phase_progress_and_one_report_per_stall() {
    let t = Instant::now();
    let mut w = Watch::default();
    for n in 1..=100 {
        assert!(w.observe(t + Duration::from_millis(n * 500), n * 16 + 6).is_none());
    }
    let at = |s| t + Duration::from_secs(s);
    assert!(w.observe(at(52), 1606).unwrap().contains("SDL open"));
    assert!(w.observe(at(60), 1606).is_none());
    assert!(w.observe(at(61), 1622).unwrap().contains("resumed"));
    assert!(w.observe(at(62), 1622).is_none());
}

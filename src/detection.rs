//! Counts transport reports, independently of UI refresh and input changes.
use std::{
    cell::RefCell,
    sync::atomic::{AtomicU64, Ordering::Relaxed},
    time::{Duration, Instant},
};
static RX: AtomicU64 = AtomicU64::new(0);
static BRIDGE: AtomicU64 = AtomicU64::new(0);
static LOCAL: AtomicU64 = AtomicU64::new(0);
static TRIGGERS: AtomicU64 = AtomicU64::new(0);

pub fn input(l: u8, r: u8) {
    TRIGGERS.store(u16::from_le_bytes([l, r]) as u64, Relaxed);
    RX.fetch_add(1, Relaxed);
}
pub fn sent(bridge: bool) {
    (if bridge { &BRIDGE } else { &LOCAL }).fetch_add(1, Relaxed);
}
#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub axes: [i16; 4],
    pub triggers: [u8; 2],
    pub rates: [Option<u32>; 3],
    pub peaks: [Option<u32>; 3],
}
#[derive(Default)]
struct Meter {
    start: Option<Instant>,
    counts: [u64; 3],
    route: (u64, bool, i32, bool),
    last_rx: u64,
    recent: Option<Instant>,
    sdl: [u8; 2],
    reading: Reading,
    history: std::collections::VecDeque<(Instant, [Option<u32>; 3])>,
}
impl Meter {
    fn tick(&mut self, now: Instant, counts: [u64; 3], route: (u64, bool, i32, bool)) {
        if self.route != route || self.start.is_none() {
            self.start = Some(now);
            self.counts = counts;
            self.route = route;
            self.reading.rates = [None; 3];
            self.history.clear();
            self.reading.peaks = [None; 3];
            self.recent = None;
            self.last_rx = counts[0];
        }
        if self.last_rx != counts[0] {
            self.last_rx = counts[0];
            self.recent = Some(now);
        }
        let dt = now.duration_since(self.start.unwrap());
        if dt >= Duration::from_millis(1000) {
            self.reading.rates = std::array::from_fn(|i| {
                let n = counts[i].saturating_sub(self.counts[i]);
                (n > 0 && dt < Duration::from_secs(3))
                    .then(|| (n as f64 / dt.as_secs_f64()).round() as u32)
            });
            if dt >= Duration::from_secs(3) {
                self.history.clear();
            }
            self.history.push_back((now, self.reading.rates));
            self.history.retain(|(at, _)| now.duration_since(*at) < Duration::from_secs(5));
            self.reading.peaks = std::array::from_fn(|i| {
                self.history.iter().filter_map(|(_, rates)| rates[i]).max()
            });
            self.counts = counts;
            self.start = Some(now);
        }
        self.reading.triggers = if self
            .recent
            .is_some_and(|t| now.duration_since(t) < Duration::from_millis(250))
        {
            (TRIGGERS.load(Relaxed) as u16).to_le_bytes()
        } else {
            self.sdl
        };
    }
}
thread_local! {static METER:RefCell<Meter>=RefCell::default();}
pub fn preview(axes: [i16; 4], triggers: [u8; 2]) {
    METER.with_borrow_mut(|m| {
        m.reading.axes = axes;
        m.sdl = triggers;
    });
}
pub fn read(model: i32) -> Reading {
    let bridge = crate::hid::mapped::source_bridge();
    let local = crate::hid::mapped::started() && !bridge;
    let counts = [
        RX.load(Relaxed),
        BRIDGE.load(Relaxed),
        if local {
            LOCAL.load(Relaxed)
        } else {
            crate::engine::completed_writes()
        },
    ];
    let route = (crate::physical::revision(), bridge, model, local);
    METER.with_borrow_mut(|m| {
        m.tick(Instant::now(), counts, route);
        m.reading
    })
}
#[test]
fn rates_are_elapsed_time_based_and_reset_on_switch() {
    let mut m = Meter::default();
    let t = Instant::now();
    let r = (1, true, 1, false);
    m.tick(t, [1, 3, 0], r);
    m.tick(t + Duration::from_millis(1200), [301, 123, 60], r);
    assert_eq!(m.reading.rates, [Some(250), Some(100), Some(50)]);
    m.tick(t + Duration::from_millis(2200), [301, 123, 60], r);
    assert_eq!(m.reading.rates, [None; 3]);
    m.tick(
        t + Duration::from_secs(4),
        [501, 423, 760],
        (2, false, 2, false),
    );
    assert_eq!(m.reading.rates, [None; 3]);
}

#[test]
fn peak_expires_without_changing_current_rate() {
    let mut meter = Meter::default();
    let t = Instant::now();
    for i in 0..=6 {
        let writes = if i == 0 { 0 } else { 900 + (i - 1) * 200 };
        meter.tick(t + Duration::from_secs(i), [0, 0, writes], (1, false, 1, false));
        if i >= 2 {
            assert_eq!(meter.reading.rates[2], Some(200));
            assert_eq!(meter.reading.peaks[2], Some(if i < 6 { 900 } else { 200 }));
        }
    }
    meter.tick(t + Duration::from_secs(7), [0, 0, 5000], (1, false, 2, false));
    assert_eq!(meter.reading.peaks, [None; 3]);
}

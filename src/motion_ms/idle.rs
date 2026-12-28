//! Optional, connection-local zero after a full idle minute. No polling:
//! the existing physical reader passes only its current normalized report.
use super::zero::Zero;
use std::time::{Duration, Instant};

const MINUTE: Duration = Duration::from_secs(60);
const MEASURE: Duration = Duration::from_secs(3);
const TAIL: Duration = MINUTE.saturating_sub(MEASURE);
const CONTINUOUS: Duration = Duration::from_millis(100);
const MAX_GAP: Duration = Duration::from_millis(500);
const MAX_MISSING: Duration = Duration::from_secs(2);

fn magnitude2(a: [f32; 3]) -> f32 {
    a.iter().map(|v| v * v).sum()
}

fn delta2(a: [f32; 3], b: [f32; 3]) -> f32 {
    magnitude2(std::array::from_fn(|i| a[i] - b[i]))
}

fn active(f: &[u8; 64], extra: u32) -> bool {
    // Byte 7 also contains the DS4 packet counter. Only its low bits
    // indicate buttons. Check ordinary buttons, paddles, analog triggers,
    // sticks and every available DS4 touch sample (both fingers).
    f[0] != 1
        || extra != 0
        || f[5] != 8
        || f[6] != 0
        || f[7] & 3 != 0
        || f[8] > 3
        || f[9] > 3
        || f[1..5].iter().any(|&s| s.abs_diff(128) > 8)
        || f[34..]
            .chunks_exact(9)
            .take(f[33] as usize)
            .any(|s| s[1] & 0x80 == 0 || s[5] & 0x80 == 0)
}

fn read_axes(f: &[u8; 64]) -> ([f32; 3], [f32; 3]) {
    let read = |i: usize| f32::from(i16::from_le_bytes([f[i], f[i + 1]]));
    (
        [13, 15, 17].map(|i| read(i) / 16.),
        [19, 21, 23].map(|i| read(i) / 8192.),
    )
}

#[derive(Default)]
struct Block {
    samples: u32,
    sum: [f64; 3],
    gyro_energy: f64,
    accel_energy: f64,
}
impl Block {
    fn add(&mut self, gyro: [f32; 3], acceleration_delta2: f32) {
        self.samples = self.samples.saturating_add(1);
        for (sum, g) in self.sum.iter_mut().zip(gyro) {
            *sum += f64::from(g);
        }
        self.gyro_energy += f64::from(magnitude2(gyro));
        self.accel_energy += f64::from(acceleration_delta2);
    }

    fn mean(&self) -> [f32; 3] {
        self.sum
            .map(|v| (v / f64::from(self.samples.max(1))) as f32)
    }

    fn quiet(&self, max_mean: f32) -> bool {
        // A slow, steady turn has very little variance but a nonzero
        // directional mean. Require both to be small. Never compare the
        // physical pad's gravity to an exact 1 g calibration.
        let n = f64::from(self.samples);
        self.samples >= 16
            && magnitude2(self.mean()) <= max_mean * max_mean
            && self.gyro_energy <= n * 0.30 * 0.30
            && self.accel_energy <= n * 0.018 * 0.018
    }
}

struct Window {
    last: Instant,
    observed: Duration,
    missing: Duration,
    block_time: Duration,
    measuring: Option<Instant>,
    anchor: [f32; 3],
    sticks: [u8; 4],
    block: Block,
    tail: Block,
    lo: [f32; 3],
    hi: [f32; 3],
}

#[derive(Default)]
pub(super) struct Tracker {
    policy: u64,
    window: Option<Window>,
    parked: bool,
}

#[derive(Debug, Copy, Clone)]
pub(super) struct Candidate {
    pub zero: Zero,
    pub last: [f32; 3],
    pub spread: f32,
}

impl Tracker {
    pub fn reset(&mut self) {
        self.window = None;
        self.parked = false;
    }

    pub fn committed(&mut self) {
        self.parked = true;
    }

    pub fn observe(
        &mut self,
        now: Instant,
        policy: u64,
        f: &[u8; 64],
        subs: Option<&[[i16; 6]; 3]>,
        extra: u32,
    ) -> Option<Candidate> {
        if self.policy != policy {
            self.reset();
            self.policy = policy;
        }
        if policy & 1 == 0 || active(f, extra) {
            self.reset();
            return None;
        }
        let (g, a) = read_axes(f);
        let moving = |v| magnitude2(v) > 1.1 * 1.1;
        if moving(g)
            || !(0.09..=2.56).contains(&magnitude2(a))
            || subs.is_some_and(|ss| {
                ss.iter()
                    .any(|s| moving(std::array::from_fn(|i| f32::from(s[i]) / 16.)))
            })
        {
            self.reset();
            return None;
        }
        let sticks = [f[1], f[2], f[3], f[4]];
        let w = self.window.get_or_insert_with(|| Window {
            last: now,
            observed: Duration::ZERO,
            missing: Duration::ZERO,
            block_time: Duration::ZERO,
            measuring: None,
            anchor: a,
            sticks,
            block: Block::default(),
            tail: Block::default(),
            lo: [f32::INFINITY; 3],
            hi: [f32::NEG_INFINITY; 3],
        });
        let drift2 = delta2(a, w.anchor);
        let Some(gap) = now.checked_duration_since(w.last) else {
            self.reset();
            return None;
        };
        if gap > MAX_GAP
            || drift2 > 0.06 * 0.06
            || (0..4).any(|i| sticks[i].abs_diff(w.sticks[i]) > 5)
        {
            self.reset();
            return None;
        }
        w.last = now;
        // One update per idle spell. In particular, never feed a corrected
        // output back into the estimator and never follow a moving cursor.
        if self.parked {
            return None;
        }
        if gap > CONTINUOUS {
            // A busy host can pause delivery without a device change. Never
            // count that time as stillness or splice two zero measurements.
            // A long or repeatedly interrupted stream must start over.
            w.missing += gap;
            if w.missing > MAX_MISSING {
                self.reset();
                return None;
            }
            w.observed = w.observed.min(TAIL);
            w.measuring = None;
            w.tail = Block::default();
            w.lo.fill(f32::INFINITY);
            w.hi.fill(f32::NEG_INFINITY);
        } else {
            w.observed += gap;
            w.block_time += gap;
        }
        w.block.add(g, drift2);
        if w.block_time >= Duration::from_secs(1) {
            if !w.block.quiet(0.15) {
                self.reset();
                return None;
            }
            w.block = Block::default();
            w.block_time = Duration::ZERO;
        }
        if w.observed < TAIL {
            return None;
        }
        let since = *w.measuring.get_or_insert(now);
        w.tail.add(g, drift2);
        for i in 0..3 {
            w.lo[i] = w.lo[i].min(g[i]);
            w.hi[i] = w.hi[i].max(g[i]);
        }
        if w.observed < MINUTE || now.duration_since(since) < MEASURE {
            return None;
        }
        let spread = (0..3).map(|i| w.hi[i] - w.lo[i]).fold(0.0, f32::max);
        if !w.tail.quiet(0.10) || spread > super::CALIB_SHAKE_LIMIT_DPS {
            self.reset();
            return None;
        }
        Some(Candidate {
            zero: Zero::measured(w.tail.mean(), w.lo, w.hi),
            last: g,
            spread,
        })
    }
}

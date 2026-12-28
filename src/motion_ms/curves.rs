//! MotionStudio (MIT) response curves, monotone-X cubic Bézier solver,
//! 1€ / Decay / EMA smoothers, deceleration brake, angle snap & click stability gate.
use super::math::Vec2;
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum CurveKind {
    #[default]
    Linear = 0,
    Natural = 1,
    Power = 2,
    Quadratic = 3,
    Sigmoid = 4,
    Jump = 5,
    Custom = 6,
    Bezier = 7,
}

impl CurveKind {
    pub const NAMES: [&'static str; 8] = [
        "线性",
        "自然",
        "幂函数",
        "二次",
        "S 曲线",
        "跳变",
        "自定义控制点",
        "贝塞尔曲线",
    ];

    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Natural,
            2 => Self::Power,
            3 => Self::Quadratic,
            4 => Self::Sigmoid,
            5 => Self::Jump,
            6 => Self::Custom,
            7 => Self::Bezier,
            _ => Self::Linear,
        }
    }

    pub fn uses_full_dps(self) -> bool {
        matches!(self, Self::Linear | Self::Quadratic | Self::Jump)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AccelParams {
    pub curve: CurveKind,
    pub start_dps: f32,
    pub full_dps: f32,
    pub fast_multiplier: f32,
    pub natural_half: f32,
    pub power_ref: f32,
    pub power_exp: f32,
    pub sigmoid_mid: f32,
    pub sigmoid_width: f32,
    pub jump_width: f32,
    pub custom_points: Vec<[f32; 2]>,
    pub bezier_points: Vec<[f32; 2]>,
}

impl Default for AccelParams {
    fn default() -> Self {
        Self {
            curve: CurveKind::Linear,
            start_dps: 40.0,
            full_dps: 180.0,
            fast_multiplier: 1.0,
            natural_half: 200.0,
            power_ref: 45.0,
            power_exp: 0.65,
            sigmoid_mid: 80.0,
            sigmoid_width: 24.0,
            jump_width: 8.0,
            custom_points: default_custom_points(),
            bezier_points: default_bezier_points(),
        }
    }
}

pub fn default_custom_points() -> Vec<[f32; 2]> {
    vec![[0.0, 1.0], [40.0, 1.0], [180.0, 1.0], [320.0, 1.0]]
}

pub fn default_bezier_points() -> Vec<[f32; 2]> {
    [0.0, 20.0, 35.0, 50.0, 100.0, 145.0, 220.0]
        .map(|x| [x, 1.0])
        .to_vec()
}

// Older partial presets omitted some parameters and relied on these ramps.
pub(super) fn legacy_custom_points() -> Vec<[f32; 2]> {
    vec![[0.0, 1.0], [40.0, 1.0], [180.0, 1.8], [320.0, 2.2]]
}

pub(super) fn legacy_bezier_points() -> Vec<[f32; 2]> {
    // 2-segment (7-point) smooth S-ramp: flat precision low-end, smooth acceleration to 2.0x
    vec![
        [0.0, 1.0],
        [20.0, 1.0],
        [35.0, 1.0],
        [50.0, 1.05],
        [100.0, 1.25],
        [145.0, 1.95],
        [220.0, 2.0],
    ]
}

/// Exact `cc::sensitivity` + `sample_curve` + `bezier::sample` gain evaluation from MotionStudio.
pub fn eval_gain(a: &AccelParams, speed_dps: f32) -> f32 {
    let speed = speed_dps.max(0.0);
    match a.curve {
        CurveKind::Bezier => {
            if bezier_validate(&a.bezier_points).is_ok() {
                bezier_sample(&a.bezier_points, speed, 0).clamp(0.05, 10.0)
            } else {
                1.0
            }
        }
        CurveKind::Custom => sample_custom(&a.custom_points, speed).clamp(0.05, 10.0),
        kind => {
            let start = a.start_dps.max(0.0);
            let full = a.full_dps.max(start + 0.1);
            let omega = (speed - start).max(0.0);
            let cap = full - start;
            let t = (omega / cap).clamp(0.0, 1.0);
            let (lo, hi) = (1.0f32, a.fast_multiplier.clamp(0.1, 10.0));
            match kind {
                CurveKind::Linear => lo * (1.0 - t) + hi * t,
                CurveKind::Natural => {
                    if a.natural_half <= 0.0 {
                        return hi;
                    }
                    let k = std::f32::consts::LN_2 / a.natural_half;
                    hi - (hi - lo) * (-k * omega).exp()
                }
                CurveKind::Power => {
                    if a.power_ref <= 0.0 {
                        return hi;
                    }
                    if a.power_exp <= 0.0 || omega <= 0.0 {
                        return lo;
                    }
                    let u = (omega / a.power_ref).powf(a.power_exp);
                    let p = (1.0 - (-u).exp()).clamp(0.0, 1.0);
                    lo + (hi - lo) * p
                }
                CurveKind::Quadratic => {
                    if cap <= 0.0 || omega >= cap {
                        return hi;
                    }
                    let q = omega / cap;
                    lo + (hi - lo) * q * q
                }
                CurveKind::Sigmoid => {
                    let w = if a.sigmoid_width > 0.0 { a.sigmoid_width } else { 1e-6 };
                    let raw = |x: f32| 1.0 / (1.0 + (-((x - a.sigmoid_mid) / w)).exp());
                    let at_rest = raw(0.0);
                    let denom = 1.0 - at_rest;
                    let s = if denom > 0.0 {
                        ((raw(omega) - at_rest) / denom).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    lo + (hi - lo) * s
                }
                CurveKind::Jump => {
                    if a.jump_width <= 0.0 {
                        return if omega < cap { lo } else { hi };
                    }
                    let raw = |x: f32| {
                        if x >= cap {
                            1.0
                        } else {
                            ((x - cap) / a.jump_width).exp()
                        }
                    };
                    let at_rest = raw(0.0);
                    let denom = 1.0 - at_rest;
                    let j = if denom > 0.0 {
                        ((raw(omega) - at_rest) / denom).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    lo + (hi - lo) * j
                }
                CurveKind::Custom | CurveKind::Bezier => unreachable!(),
            }
        }
    }
}

pub fn sample_custom(pts: &[[f32; 2]], x: f32) -> f32 {
    match pts.len() {
        0 => 1.0,
        1 => pts[0][1],
        _ => {
            if x <= pts[0][0] {
                return pts[0][1];
            }
            let last = pts.len() - 1;
            if x >= pts[last][0] {
                return pts[last][1];
            }
            let seg = pts.windows(2).position(|w| x <= w[1][0]).unwrap_or(last - 1);
            let p1 = pts[seg];
            let p2 = pts[seg + 1];
            let span = (p2[0] - p1[0]).max(1e-6);
            let t = ((x - p1[0]) / span).clamp(0.0, 1.0);
            p1[1] + (p2[1] - p1[1]) * t
        }
    }
}

// ── Monotone-X Cubic Bézier (Domain::Acceleration: X in 0..=4000 dps, Y in 0..=10x) ──

fn bezier_increasing(s: &[[f32; 2]], axis: usize) -> bool {
    let a = f64::from(s[1][axis]) - f64::from(s[0][axis]);
    let b = f64::from(s[2][axis]) - f64::from(s[1][axis]);
    let c = f64::from(s[3][axis]) - f64::from(s[2][axis]);
    a >= 0.0 && c >= 0.0 && b >= -(a * c).sqrt() - (a + c) * f64::from(f32::EPSILON)
}

pub fn bezier_validate(points: &[[f32; 2]]) -> Result<(), String> {
    let max_pts = 1 + 3 * (32 - 1);
    if !(4..=max_pts).contains(&points.len()) || (points.len() - 1) % 3 != 0 {
        return Err("贝塞尔曲线至少需要 2 个锚点（每段含 2 个控制柄）".into());
    }
    if !points
        .iter()
        .all(|p| p[0].is_finite() && p[1].is_finite() && (0.0..=4000.0).contains(&p[0]) && (0.0..=10.0).contains(&p[1]))
    {
        return Err("贝塞尔控制点超出转速 (0–4000 °/s) 或倍率 (0–10×) 范围".into());
    }
    for s in points.windows(4).step_by(3) {
        if !(s[3][0] > s[0][0] && bezier_increasing(s, 0)) {
            return Err("贝塞尔曲线的横轴角速度必须单调递增".into());
        }
    }
    Ok(())
}

fn bezier_upper(points: &[[f32; 2]], axis: usize, value: f32) -> usize {
    let mut lo = 0;
    let mut hi = (points.len() - 1) / 3;
    while lo < hi {
        let mid = (lo + hi) / 2;
        if points[mid * 3][axis] < value {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo * 3
}

fn bezier_coordinate(s: &[[f32; 2]], axis: usize, t: f64) -> f64 {
    let u = 1.0 - t;
    let a = f64::from(s[0][axis]);
    let b = f64::from(s[1][axis]);
    let c = f64::from(s[2][axis]);
    let d = f64::from(s[3][axis]);
    u * u * (u * a + 3.0 * t * b) + t * t * (3.0 * u * c + t * d)
}

fn bezier_parameter_at(s: &[[f32; 2]], axis: usize, value: f32) -> f64 {
    let value = f64::from(value);
    let [a, b, c, d] = std::array::from_fn(|i| f64::from(s[i][axis]));
    if (d - a).abs() <= f64::EPSILON {
        return 0.0;
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    let mut t = ((value - a) / (d - a)).clamp(0.0, 1.0);
    for _ in 0..160 {
        let sample = bezier_coordinate(s, axis, t);
        if sample == value {
            return t;
        }
        if sample < value {
            lo = t;
        } else {
            hi = t;
        }
        let u = 1.0 - t;
        let slope = 3.0 * (u * u * (b - a) + 2.0 * u * t * (c - b) + t * t * (d - c));
        let estimate = if slope.abs() > 1e-12 {
            t - (sample - value) / slope
        } else {
            -1.0
        };
        if estimate == t && slope > 0.0 {
            return t;
        }
        let next = if estimate > lo && estimate < hi {
            estimate
        } else {
            (lo + hi) * 0.5
        };
        if (next - t).abs() <= f64::EPSILON * t.max(1.0) {
            return next;
        }
        t = next;
    }
    t
}

pub fn bezier_sample(points: &[[f32; 2]], value: f32, axis: usize) -> f32 {
    if points.len() < 4 {
        return 1.0;
    }
    let last = points[points.len() - 1];
    if value <= points[0][axis] {
        return points[0][1 - axis];
    }
    if value > last[axis] {
        return last[1 - axis];
    }
    let end = bezier_upper(points, axis, value);
    if points[end][axis] == value {
        return points[end][1 - axis];
    }
    let s = &points[end - 3..=end];
    bezier_coordinate(s, 1 - axis, bezier_parameter_at(s, axis, value)) as f32
}

type Cubic = [[f64; 2]; 4];

fn bezier_subdivide(s: Cubic, t: f64) -> (Cubic, Cubic) {
    let lerp = |a: [f64; 2], b: [f64; 2]| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    let a = lerp(s[0], s[1]);
    let b = lerp(s[1], s[2]);
    let c = lerp(s[2], s[3]);
    let d = lerp(a, b);
    let e = lerp(b, c);
    let knot = lerp(d, e);
    ([s[0], a, d, knot], [knot, e, c, s[3]])
}

/// De Casteljau subdivision adds an editable anchor at `dps` without changing curve response.
pub fn bezier_split(mut points: Vec<[f32; 2]>, dps: f32) -> Result<(Vec<[f32; 2]>, usize), String> {
    bezier_validate(&points)?;
    let max_pts = 1 + 3 * (32 - 1);
    if !(0.0..=4000.0).contains(&dps) {
        return Err("新增锚点转速需在 0–4000 °/s 之间".into());
    }
    let first = points[0];
    let last = points[points.len() - 1];
    if dps < first[0] || dps > last[0] {
        if points.len() >= max_pts {
            return Err("已达到贝塞尔曲线锚点上限".into());
        }
        let left = dps < first[0];
        let (a, b, y) = if left {
            (dps, first[0], first[1])
        } else {
            (last[0], dps, last[1])
        };
        let h1 = [a + (b - a) / 3.0, y];
        let h2 = [b - (b - a) / 3.0, y];
        let idx = if left {
            points.splice(0..0, [[a, y], h1, h2]);
            0
        } else {
            points.extend([h1, h2, [b, y]]);
            points.len() - 1
        };
        bezier_validate(&points)?;
        return Ok((points, idx));
    }
    let end = bezier_upper(&points, 0, dps);
    if (points[end][0] - dps).abs() < 0.05 {
        return Ok((points, end));
    }
    if points.len() >= max_pts {
        return Err("已达到贝塞尔曲线锚点上限".into());
    }
    let seg: Cubic = std::array::from_fn(|i| points[end - 3 + i].map(f64::from));
    let t = bezier_parameter_at(&points[end - 3..=end], 0, dps);
    let (left, right) = bezier_subdivide(seg, t);
    let knot = [f64::from(dps), left[3][1]];
    points.splice(
        end - 2..end,
        [left[1], left[2], knot, right[1], right[2]].map(|p| p.map(|v| v as f32)),
    );
    bezier_validate(&points)?;
    Ok((points, end))
}

// ── Filters & Steadying (OneEuro, Decay, Brake, AngleSnap, ClickStabilityGate) ──

#[derive(Default, Clone, Copy)]
struct LowPass {
    prev: f32,
    started: bool,
}

impl LowPass {
    fn filter(&mut self, x: f32, alpha: f32) -> f32 {
        if !self.started {
            self.prev = x;
            self.started = true;
        }
        self.prev = alpha * x + (1.0 - alpha) * self.prev;
        self.prev
    }
}

#[derive(Default, Clone, Copy)]
pub struct OneEuro {
    value: LowPass,
    derivative: LowPass,
    prev: f32,
    started: bool,
}

const D_CUTOFF: f32 = 1.0;

fn euro_alpha(cutoff: f32, dt: f32) -> f32 {
    let tau = 1.0 / (std::f32::consts::TAU * cutoff.max(1e-6));
    1.0 / (1.0 + tau / dt.max(1e-6))
}

impl OneEuro {
    pub fn filter(&mut self, x: f32, dt: f32, min_cutoff: f32, beta: f32) -> f32 {
        let dx = if self.started {
            (x - self.prev) / dt.max(1e-6)
        } else {
            0.0
        };
        self.prev = x;
        self.started = true;
        let smoothed_dx = self.derivative.filter(dx, euro_alpha(D_CUTOFF, dt));
        let cutoff = min_cutoff.max(0.05) + beta.max(0.0) * smoothed_dx.abs();
        self.value.filter(x, euro_alpha(cutoff, dt))
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[derive(Default, Clone, Copy)]
pub struct Decay {
    x: f32,
    y: f32,
    started: bool,
}

impl Decay {
    pub fn smooth(&mut self, x: f32, y: f32, dt: f32, time_s: f32, threshold_dps: f32) -> Vec2 {
        if time_s <= 0.0 || threshold_dps <= 0.0 {
            self.started = false;
            return Vec2::new(x, y);
        }
        let speed = (x * x + y * y).sqrt();
        let fast = (speed / threshold_dps).clamp(0.0, 1.0);
        let smoothed_share = (1.0 - fast) * (1.0 - fast);
        let immediate_share = 1.0 - smoothed_share;
        let target = (x * smoothed_share, y * smoothed_share);
        if !self.started {
            self.x = target.0;
            self.y = target.1;
            self.started = true;
        }
        let effective = time_s * smoothed_share;
        let a = if effective <= 1e-6 {
            1.0
        } else {
            1.0 - (-dt / effective).exp()
        };
        self.x += a * (target.0 - self.x);
        self.y += a * (target.1 - self.y);
        Vec2::new(self.x + x * immediate_share, self.y + y * immediate_share)
    }

    pub fn reset(&mut self) {
        self.started = false;
    }
}

const BRAKE_WINDOW: f32 = 0.010;
const BRAKE_SPEED_MIN: f32 = 2.0;
const BRAKE_SPEED_MAX: f32 = 60.0;
const BRAKE_ENGAGE: f32 = 0.010;
const BRAKE_RELEASE: f32 = 0.006;
const BRAKE_FULL: f32 = 3.5;

#[derive(Default)]
pub struct Brake {
    history: VecDeque<(f32, f32)>,
    engagement: f32,
}

impl Brake {
    pub fn tick(&mut self, strength: f32, threshold_dps: f32, dt: f32, speed_now: f32, omega: f32) -> f32 {
        let strength = strength.clamp(0.0, 1.0);
        if strength <= 0.0 {
            self.engagement = 0.0;
            self.history.clear();
            return 1.0;
        }
        for (_, age) in self.history.iter_mut() {
            *age += dt;
        }
        while self.history.front().is_some_and(|(_, age)| *age > 0.050) {
            self.history.pop_front();
        }
        self.history.push_back((speed_now, 0.0));

        let was = self
            .history
            .iter()
            .rev()
            .find(|(_, age)| *age >= BRAKE_WINDOW)
            .map(|(v, _)| *v)
            .unwrap_or(speed_now);
        let slope = (speed_now - was) / BRAKE_WINDOW;
        let slowing = (-slope).max(0.0);
        let onset = threshold_dps.max(0.1) / BRAKE_WINDOW;
        let full = onset * BRAKE_FULL;
        let span = (full - onset).max(1e-6);

        let in_band = (BRAKE_SPEED_MIN..=BRAKE_SPEED_MAX).contains(&omega);
        let want = if in_band {
            ((slowing - onset) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        if in_band && want > 0.0 {
            self.engagement += (dt / BRAKE_ENGAGE) * want;
        } else {
            self.engagement -= dt / BRAKE_RELEASE;
        }
        self.engagement = self.engagement.clamp(0.0, 1.0);
        1.0 - strength * self.engagement
    }

    pub fn reset(&mut self) {
        self.history.clear();
        self.engagement = 0.0;
    }
}

pub fn angle_snap(snap_deg: f32, ease: bool, x: f32, y: f32) -> Vec2 {
    if snap_deg <= 0.0 || (x == 0.0 && y == 0.0) {
        return Vec2::new(x, y);
    }
    let mag = (x * x + y * y).sqrt();
    if mag <= 0.0 {
        return Vec2::new(x, y);
    }
    let snap = snap_deg.clamp(0.0, 44.0).to_radians();
    let off_horizontal = if x == 0.0 {
        std::f32::consts::FRAC_PI_2
    } else {
        (y / x).abs().atan()
    };
    let blend = |how_far_in: f32| {
        if ease {
            let v = how_far_in.clamp(0.0, 1.0);
            v * v * (3.0 - 2.0 * v)
        } else {
            1.0
        }
    };
    if off_horizontal > std::f32::consts::FRAC_PI_2 - snap {
        let k = blend(1.0 - (std::f32::consts::FRAC_PI_2 - off_horizontal) / snap);
        Vec2::new(x * (1.0 - k), y * (1.0 - k) + mag.copysign(y) * k)
    } else if off_horizontal < snap {
        let k = blend(1.0 - off_horizontal / snap);
        Vec2::new(x * (1.0 - k) + mag.copysign(x) * k, y * (1.0 - k))
    } else {
        Vec2::new(x, y)
    }
}

/// Port of MotionStudio `SampleClickGate` (`ButtonStability`): holds 2D aim velocity
/// at the 30 ms pre-click median across button press/release microswitch jolts.
#[derive(Default)]
pub struct ClickStabilityGate {
    clock_s: f64,
    prev_mask: Option<u16>,
    history: VecDeque<(f64, Vec2)>,
    hold: Option<(f64, f64, Vec2)>,
}

fn median(v: &mut [f32]) -> f32 {
    v.sort_unstable_by(|a, b| a.total_cmp(b));
    let n = v.len();
    if n == 0 {
        0.0
    } else if n % 2 == 1 {
        v[n / 2]
    } else {
        0.5 * (v[n / 2 - 1] + v[n / 2])
    }
}

impl ClickStabilityGate {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn filter(
        &mut self,
        enabled: bool,
        watched_mask: u16,
        current_mask: u16,
        on_press: bool,
        on_release: bool,
        strength: f32,
        hold_ms: f32,
        recover_ms: f32,
        rate: Vec2,
        dt: f32,
    ) -> Vec2 {
        if !enabled || watched_mask == 0 || strength <= 0.0 || hold_ms <= 0.0 {
            self.prev_mask = Some(current_mask & watched_mask);
            self.history.clear();
            self.hold = None;
            return rate;
        }
        self.clock_s += f64::from(dt.max(1e-5));
        let now = self.clock_s;
        let active = current_mask & watched_mask;
        let hold_s = f64::from(hold_ms.clamp(0.0, 120.0) / 1000.0);
        let rel_s = f64::from(recover_ms.clamp(0.0, 100.0) / 1000.0);

        if let Some(was) = self.prev_mask {
            let pressed_edge = on_press && (active & !was) != 0;
            let released_edge = on_release && (was & !active) != 0;
            if pressed_edge || released_edge {
                let end = now + hold_s;
                match &mut self.hold {
                    Some((_, h_end, _)) if now <= *h_end + rel_s => {
                        *h_end = h_end.max(end);
                    }
                    _ => {
                        let ref_val = self.reference(now, rate);
                        self.hold = Some((now, end, ref_val));
                    }
                }
            }
        }
        self.prev_mask = Some(active);

        self.history.push_back((now, rate));
        let oldest = now - 0.040;
        while self.history.len() > 1 && self.history[1].0 < oldest {
            self.history.pop_front();
        }

        let strength = strength.clamp(0.0, 1.0);
        match self.hold {
            Some((_, end, _)) if now >= end + rel_s => {
                self.hold = None;
                rate
            }
            Some((_, end, val)) if now >= end => {
                let t = if rel_s > 1e-6 {
                    ((now - end) / rel_s) as f32
                } else {
                    1.0
                };
                let held = val.lerp(rate, t.clamp(0.0, 1.0));
                rate.lerp(held, strength)
            }
            Some((start, _, val)) if now >= start => rate.lerp(val, strength),
            _ => rate,
        }
    }

    fn reference(&self, start: f64, fallback: Vec2) -> Vec2 {
        let from = start - 0.030;
        let mut xs = Vec::with_capacity(self.history.len());
        let mut ys = Vec::with_capacity(self.history.len());
        for &(t, v) in &self.history {
            if t >= from && t < start {
                xs.push(v.x);
                ys.push(v.y);
            }
        }
        if xs.is_empty() {
            return self.history.front().map_or(fallback, |&(_, v)| v);
        }
        Vec2::new(median(&mut xs), median(&mut ys))
    }
}

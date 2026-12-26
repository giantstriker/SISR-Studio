//! MotionStudio (MIT) gyro space, filtering & 8-curve pre-processor for Relay Controller A,
//! paired with Steam Input's assembly-verified 1:1 lossless linear VDF base.
pub mod curves;
pub mod math;
pub mod profiles;

use crate::vdf::{quote, read};
use curves::{
    AccelParams, Brake, ClickStabilityGate, CurveKind, Decay, OneEuro, angle_snap, bezier_validate,
    default_bezier_points, default_custom_points, eval_gain,
};
use math::{Quat, Vec2, Vec3};
use profiles::{RuntimeSetTracker, SetSwitchRule, VdfMsProfile};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering},
    },
};

pub const PREF_KEY: &str = "MsGyroCurve";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum SpaceKind {
    #[default]
    LocalYaw = 0,
    YawPlusRoll = 1,
    PlayerTurn = 2,
    PlayerLean = 3,
    WorldTurn = 4,
    WorldLean = 5,
}

impl SpaceKind {
    pub const NAMES: [&'static str; 6] = [
        "本地坐标",
        "偏航与横滚合成",
        "玩家空间（转动）",
        "玩家空间（侧倾）",
        "世界空间（转动）",
        "世界空间（侧倾）",
    ];

    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::YawPlusRoll,
            2 => Self::PlayerTurn,
            3 => Self::PlayerLean,
            4 => Self::WorldTurn,
            5 => Self::WorldLean,
            _ => Self::LocalYaw,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum SmoothingKind {
    #[default]
    Ema = 0,
    Decay = 1,
    OneEuro = 2,
}

impl SmoothingKind {
    pub const NAMES: [&'static str; 3] = [
        "EMA 时间平滑",
        "随速度衰减的平滑",
        "One Euro 自适应滤波",
    ];

    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Decay,
            2 => Self::OneEuro,
            _ => Self::Ema,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum AxisMask {
    #[default]
    Both = 0,
    Horizontal = 1,
    Vertical = 2,
}

impl AxisMask {
    pub const NAMES: [&'static str; 3] = ["水平与垂直", "仅水平（左右）", "仅垂直（上下）"];

    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Horizontal,
            2 => Self::Vertical,
            _ => Self::Both,
        }
    }

    #[inline]
    pub fn select(self, original: Vec2, processed: Vec2) -> Vec2 {
        match self {
            Self::Both => processed,
            Self::Horizontal => Vec2::new(processed.x, original.y),
            Self::Vertical => Vec2::new(original.x, processed.y),
        }
    }
}

/// Physical controller button bit flags decoded from DS4-normalized frame for ButtonStability & Recenter.
pub const PHYS_BTN_LABELS: [(u16, &str); 10] = [
    (1 << 0, "右扳机 (R2)"),
    (1 << 1, "左扳机 (L2)"),
    (1 << 2, "右肩键 (R1)"),
    (1 << 3, "左肩键 (L1)"),
    (1 << 4, "A / 南键 (×)"),
    (1 << 5, "B / 东键 (○)"),
    (1 << 6, "X / 西键 (□)"),
    (1 << 7, "Y / 北键 (△)"),
    (1 << 8, "左摇杆按下 (L3)"),
    (1 << 9, "右摇杆按下 (R3)"),
];

pub fn physical_buttons_mask(ds4: &[u8; 64]) -> u16 {
    let mut m = 0u16;
    let face = ds4[5];
    let sh = ds4[6];
    let sys = ds4[7];
    if ds4[9] >= 36 || (sh & 0x08) != 0 {
        m |= 1 << 0; // R2
    }
    if ds4[8] >= 36 || (sh & 0x04) != 0 {
        m |= 1 << 1; // L2
    }
    if (sh & 0x02) != 0 {
        m |= 1 << 2; // R1
    }
    if (sh & 0x01) != 0 {
        m |= 1 << 3; // L1
    }
    if (face & 0x20) != 0 {
        m |= 1 << 4; // Cross / A
    }
    if (face & 0x40) != 0 {
        m |= 1 << 5; // Circle / B
    }
    if (face & 0x10) != 0 {
        m |= 1 << 6; // Square / X
    }
    if (face & 0x80) != 0 {
        m |= 1 << 7; // Triangle / Y
    }
    if (sh & 0x40) != 0 {
        m |= 1 << 8; // L3
    }
    if (sh & 0x80) != 0 {
        m |= 1 << 9; // R3
    }
    if (sys & 0x02) != 0 {
        m |= 1 << 10; // Touchpad click / Capture
    }
    if (sh & 0x10) != 0 {
        m |= 1 << 11; // Share / View / Minus
    }
    m
}

#[derive(Clone, Debug, PartialEq)]
pub struct MsGyroConfig {
    pub space: SpaceKind,
    pub sensitivity: f32,
    pub vertical_ratio: f32,
    pub invert_x: bool,
    pub invert_y: bool,
    pub roll_contribution: f32,
    pub hold_angles: [f32; 3], // [pitch, yaw, roll] deg
    pub neutral_button: i32,
    pub auto_calibrate: bool,

    pub smoothing: SmoothingKind,
    pub smooth_axis: AxisMask,
    pub smoothing_ms: f32,
    pub decay_threshold: f32,
    pub one_euro_cutoff: f32,
    pub one_euro_beta: f32,

    pub noise_threshold: f32,
    pub cutoff_dps: f32,
    pub recovery_ms: f32,
    pub idle_axis: AxisMask,

    pub brake_strength: f32,
    pub brake_threshold: f32,
    pub brake_axis: AxisMask,

    pub angle_snap: f32,
    pub angle_snap_ease: bool,
    pub snap_axis: AxisMask,

    pub stability_enabled: bool,
    pub stability_buttons: u16,
    pub stability_axis: AxisMask,
    pub stability_press: bool,
    pub stability_release: bool,
    pub stability_strength: f32,
    pub stability_hold_ms: f32,
    pub stability_recover_ms: f32,

    pub accel: AccelParams,
}

impl Default for MsGyroConfig {
    fn default() -> Self {
        Self {
            space: SpaceKind::LocalYaw,
            sensitivity: 1.0,
            vertical_ratio: 1.0,
            invert_x: false,
            invert_y: false,
            roll_contribution: 0.0,
            hold_angles: [0.0; 3],
            neutral_button: 0,
            auto_calibrate: true,

            smoothing: SmoothingKind::OneEuro,
            smooth_axis: AxisMask::Both,
            smoothing_ms: 0.0,
            decay_threshold: 60.0,
            one_euro_cutoff: 8.0,
            one_euro_beta: 0.35,

            noise_threshold: 0.0,
            cutoff_dps: 0.0,
            recovery_ms: 0.0,
            idle_axis: AxisMask::Both,

            brake_strength: 0.0,
            brake_threshold: 25.0,
            brake_axis: AxisMask::Both,

            angle_snap: 0.0,
            angle_snap_ease: true,
            snap_axis: AxisMask::Both,

            stability_enabled: false,
            stability_buttons: (1 << 0) | (1 << 2), // R2 + R1 default fire buttons
            stability_axis: AxisMask::Both,
            stability_press: true,
            stability_release: true,
            stability_strength: 0.80,
            stability_hold_ms: 25.0,
            stability_recover_ms: 35.0,

            accel: AccelParams::default(),
        }
    }
}

impl MsGyroConfig {
    pub fn to_json(&self) -> Value {
        let mut m = serde_json::Map::with_capacity(48);
        m.insert("space".into(), json!(self.space as i32));
        m.insert("sensitivity".into(), json!(self.sensitivity));
        m.insert("vertical_ratio".into(), json!(self.vertical_ratio));
        m.insert("invert_x".into(), json!(self.invert_x));
        m.insert("invert_y".into(), json!(self.invert_y));
        m.insert("roll_contribution".into(), json!(self.roll_contribution));
        m.insert("hold_angles".into(), json!(self.hold_angles));
        m.insert("neutral_button".into(), json!(self.neutral_button));
        m.insert("auto_calibrate".into(), json!(self.auto_calibrate));
        m.insert("smoothing".into(), json!(self.smoothing as i32));
        m.insert("smooth_axis".into(), json!(self.smooth_axis as i32));
        m.insert("smoothing_ms".into(), json!(self.smoothing_ms));
        m.insert("decay_threshold".into(), json!(self.decay_threshold));
        m.insert("one_euro_cutoff".into(), json!(self.one_euro_cutoff));
        m.insert("one_euro_beta".into(), json!(self.one_euro_beta));
        m.insert("noise_threshold".into(), json!(self.noise_threshold));
        m.insert("cutoff_dps".into(), json!(self.cutoff_dps));
        m.insert("recovery_ms".into(), json!(self.recovery_ms));
        m.insert("idle_axis".into(), json!(self.idle_axis as i32));
        m.insert("brake_strength".into(), json!(self.brake_strength));
        m.insert("brake_threshold".into(), json!(self.brake_threshold));
        m.insert("brake_axis".into(), json!(self.brake_axis as i32));
        m.insert("angle_snap".into(), json!(self.angle_snap));
        m.insert("angle_snap_ease".into(), json!(self.angle_snap_ease));
        m.insert("snap_axis".into(), json!(self.snap_axis as i32));
        m.insert("stability_enabled".into(), json!(self.stability_enabled));
        m.insert("stability_buttons".into(), json!(self.stability_buttons));
        m.insert("stability_axis".into(), json!(self.stability_axis as i32));
        m.insert("stability_press".into(), json!(self.stability_press));
        m.insert("stability_release".into(), json!(self.stability_release));
        m.insert("stability_strength".into(), json!(self.stability_strength));
        m.insert("stability_hold_ms".into(), json!(self.stability_hold_ms));
        m.insert("stability_recover_ms".into(), json!(self.stability_recover_ms));
        m.insert("curve".into(), json!(self.accel.curve as i32));
        m.insert("start_dps".into(), json!(self.accel.start_dps));
        m.insert("full_dps".into(), json!(self.accel.full_dps));
        m.insert("fast_multiplier".into(), json!(self.accel.fast_multiplier));
        m.insert("natural_half".into(), json!(self.accel.natural_half));
        m.insert("power_ref".into(), json!(self.accel.power_ref));
        m.insert("power_exp".into(), json!(self.accel.power_exp));
        m.insert("sigmoid_mid".into(), json!(self.accel.sigmoid_mid));
        m.insert("sigmoid_width".into(), json!(self.accel.sigmoid_width));
        m.insert("jump_width".into(), json!(self.accel.jump_width));
        m.insert("custom_points".into(), json!(self.accel.custom_points));
        m.insert("bezier_points".into(), json!(self.accel.bezier_points));
        Value::Object(m)
    }

    pub fn from_json(j: &Value) -> Self {
        let d = Self::default();
        let f = |k: &str, def: f32, lo: f32, hi: f32| {
            j[k].as_f64()
                .map(|v| v as f32)
                .filter(|v| v.is_finite())
                .unwrap_or(def)
                .clamp(lo, hi)
        };
        let i = |k: &str, def: i32| j[k].as_i64().map_or(def, |v| v as i32);
        let b = |k: &str, def: bool| j[k].as_bool().unwrap_or(def);

        let parse_pts = |k: &str| -> Option<Vec<[f32; 2]>> {
            let arr = j[k].as_array()?;
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                let pair = item.as_array()?;
                let x = pair.first()?.as_f64()? as f32;
                let y = pair.get(1)?.as_f64()? as f32;
                if !x.is_finite() || !y.is_finite() {
                    return None;
                }
                out.push([x.clamp(0.0, 4000.0), y.clamp(0.0, 10.0)]);
            }
            Some(out)
        };

        let custom_points = parse_pts("custom_points")
            .filter(|pts| (2..=32).contains(&pts.len()) && pts.windows(2).all(|w| w[1][0] > w[0][0]))
            .unwrap_or_else(default_custom_points);

        let bezier_points = parse_pts("bezier_points")
            .filter(|pts| bezier_validate(pts).is_ok())
            .unwrap_or_else(default_bezier_points);

        let start_dps = f("start_dps", d.accel.start_dps, 0.0, 1000.0);
        let full_dps = f("full_dps", d.accel.full_dps, (start_dps + 1.0).min(2000.0), 2000.0);

        let hold_angles = j["hold_angles"]
            .as_array()
            .filter(|a| a.len() == 3)
            .map(|a| {
                [
                    a[0].as_f64().unwrap_or(0.0) as f32,
                    a[1].as_f64().unwrap_or(0.0) as f32,
                    a[2].as_f64().unwrap_or(0.0) as f32,
                ]
                .map(|v| if v.is_finite() { v.clamp(-90.0, 90.0) } else { 0.0 })
            })
            .unwrap_or(d.hold_angles);

        Self {
            space: SpaceKind::from_i32(i("space", d.space as i32)),
            sensitivity: f("sensitivity", d.sensitivity, 0.10, 5.00),
            vertical_ratio: f("vertical_ratio", d.vertical_ratio, 0.10, 2.50),
            invert_x: b("invert_x", d.invert_x),
            invert_y: b("invert_y", d.invert_y),
            roll_contribution: f("roll_contribution", d.roll_contribution, -100.0, 100.0),
            hold_angles,
            neutral_button: i("neutral_button", d.neutral_button).clamp(0, 7),
            auto_calibrate: b("auto_calibrate", d.auto_calibrate),

            smoothing: SmoothingKind::from_i32(i("smoothing", d.smoothing as i32)),
            smooth_axis: AxisMask::from_i32(i("smooth_axis", d.smooth_axis as i32)),
            smoothing_ms: f("smoothing_ms", d.smoothing_ms, 0.0, 100.0),
            decay_threshold: f("decay_threshold", d.decay_threshold, 5.0, 300.0),
            one_euro_cutoff: f("one_euro_cutoff", d.one_euro_cutoff, 0.1, 30.0),
            one_euro_beta: f("one_euro_beta", d.one_euro_beta, 0.0, 2.0),

            noise_threshold: f("noise_threshold", d.noise_threshold, 0.0, 5.0),
            cutoff_dps: f("cutoff_dps", d.cutoff_dps, 0.0, 15.0),
            recovery_ms: f("recovery_ms", d.recovery_ms, 0.0, 250.0),
            idle_axis: AxisMask::from_i32(i("idle_axis", d.idle_axis as i32)),

            brake_strength: f("brake_strength", d.brake_strength, 0.0, 1.0),
            brake_threshold: f("brake_threshold", d.brake_threshold, 1.0, 150.0),
            brake_axis: AxisMask::from_i32(i("brake_axis", d.brake_axis as i32)),

            angle_snap: f("angle_snap", d.angle_snap, 0.0, 30.0),
            angle_snap_ease: b("angle_snap_ease", d.angle_snap_ease),
            snap_axis: AxisMask::from_i32(i("snap_axis", d.snap_axis as i32)),

            stability_enabled: b("stability_enabled", d.stability_enabled),
            stability_buttons: (i("stability_buttons", d.stability_buttons as i32) as u16) & 0x03FF,
            stability_axis: AxisMask::from_i32(i("stability_axis", d.stability_axis as i32)),
            stability_press: b("stability_press", d.stability_press),
            stability_release: b("stability_release", d.stability_release),
            stability_strength: f("stability_strength", d.stability_strength, 0.0, 1.0),
            stability_hold_ms: f("stability_hold_ms", d.stability_hold_ms, 0.0, 120.0),
            stability_recover_ms: f("stability_recover_ms", d.stability_recover_ms, 0.0, 100.0),

            accel: AccelParams {
                curve: CurveKind::from_i32(i("curve", d.accel.curve as i32)),
                start_dps,
                full_dps,
                fast_multiplier: f("fast_multiplier", d.accel.fast_multiplier, 1.0, 5.0),
                natural_half: f("natural_half", d.accel.natural_half, 1.0, 1000.0),
                power_ref: f("power_ref", d.accel.power_ref, 0.5, 1000.0),
                power_exp: f("power_exp", d.accel.power_exp, 0.1, 5.0),
                sigmoid_mid: f("sigmoid_mid", d.accel.sigmoid_mid, 1.0, 1000.0),
                sigmoid_width: f("sigmoid_width", d.accel.sigmoid_width, 0.5, 500.0),
                jump_width: f("jump_width", d.accel.jump_width, 0.0, 200.0),
                custom_points,
                bezier_points,
            },
        }
    }
}

// ── Global State, Atomic Telemetry & Persistence ──────────────────────────────

static MS_ENABLED_STATE: AtomicU8 = AtomicU8::new(0); // 0 = uninit, 1 = off, 2 = on
static ACTIVE_STORE: OnceLock<Mutex<ActiveMsState>> = OnceLock::new();
static CONFIG_GEN: AtomicU64 = AtomicU64::new(1);
static CALIB_STORE: OnceLock<Mutex<CalibState>> = OnceLock::new();
static CALIB_TICK: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
pub struct ActiveContext {
    pub vdf_label: String,
    pub has_vdf_sidecar: bool,
    pub editor_set_id: String,
    pub editor_set_title: String,
    pub has_set_override: bool,
    pub live_set_title: String,
    pub override_count: usize,
}

struct ActiveMsState {
    global_default: MsGyroConfig,
    vdf_key: Option<String>,
    vdf_label: String,
    profile: VdfMsProfile,
    editor_set_id: String,
    editor_set_title: String,
    live_runtime_set_id: String,
    set_titles: BTreeMap<String, String>,
    switch_rules: Vec<SetSwitchRule>,
}

impl ActiveMsState {
    fn load_initial() -> Self {
        let global_default = fs::read_to_string(config_path())
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(s.trim_start_matches('\u{feff}')).ok())
            .map(|j| MsGyroConfig::from_json(&j))
            .unwrap_or_default();
        let mut set_titles = BTreeMap::new();
        set_titles.insert("0".into(), "默认操作集".into());
        Self {
            profile: VdfMsProfile::from_default(global_default.clone()),
            global_default,
            vdf_key: None,
            vdf_label: "全局默认".into(),
            editor_set_id: "0".into(),
            editor_set_title: "默认操作集".into(),
            live_runtime_set_id: "0".into(),
            set_titles,
            switch_rules: Vec::new(),
        }
    }
}

const CALIB_WAVEFORM_LEN: usize = 180;
const CALIB_WAVEFORM_DT: f32 = 1.0 / 60.0;
const CALIB_SHAKE_LIMIT_DPS: f32 = 3.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CalibUiPhase {
    Idle,
    Running,
    Completed,
}

#[derive(Clone, Debug)]
pub struct CalibSnapshot {
    pub samples: Vec<[f32; 3]>,
    pub latest_dps: [f32; 3],
    pub bias_dps: [f32; 3],
    pub calibrated: bool,
    pub has_signal: bool,
    pub phase: CalibUiPhase,
    pub remaining_s: f32,
    pub progress: f32,
    pub spread_dps: f32,
    pub shake_resets: u32,
}

#[derive(Clone, Debug)]
enum CalibPhase {
    Idle,
    Running {
        elapsed_s: f32,
        duration_s: f32,
        sum: [f64; 3],
        count: u32,
        min: [f32; 3],
        max: [f32; 3],
        shake_resets: u32,
    },
    Completed {
        spread_dps: f32,
    },
}

struct CalibState {
    samples: VecDeque<[f32; 3]>,
    sample_accum_dt: f32,
    latest_raw_dps: [f32; 3],
    bias_dps: [f32; 3],
    bias_locked: bool,
    pending_bias_override: Option<([f32; 3], bool)>,
    phase: CalibPhase,
    has_signal: bool,
}

impl Default for CalibState {
    fn default() -> Self {
        Self {
            samples: VecDeque::with_capacity(CALIB_WAVEFORM_LEN + 2),
            sample_accum_dt: 0.0,
            latest_raw_dps: [0.0; 3],
            bias_dps: [0.0; 3],
            bias_locked: false,
            pending_bias_override: None,
            phase: CalibPhase::Idle,
            has_signal: false,
        }
    }
}

fn calib_store() -> &'static Mutex<CalibState> {
    CALIB_STORE.get_or_init(|| Mutex::new(CalibState::default()))
}

pub fn calib_tick() -> u64 {
    CALIB_TICK.load(Ordering::Relaxed)
}

pub fn start_manual_calibration(duration_s: f32) {
    let dur = duration_s.clamp(1.0, 10.0);
    let mut st = calib_store().lock().unwrap_or_else(|e| e.into_inner());
    st.phase = CalibPhase::Running {
        elapsed_s: 0.0,
        duration_s: dur,
        sum: [0.0; 3],
        count: 0,
        min: [f32::INFINITY; 3],
        max: [f32::NEG_INFINITY; 3],
        shake_resets: 0,
    };
    CALIB_TICK.fetch_add(1, Ordering::Relaxed);
}

pub fn cancel_manual_calibration() {
    let mut st = calib_store().lock().unwrap_or_else(|e| e.into_inner());
    if matches!(st.phase, CalibPhase::Running { .. }) {
        st.phase = CalibPhase::Idle;
        CALIB_TICK.fetch_add(1, Ordering::Relaxed);
    }
}

pub fn clear_zero_bias() {
    let mut st = calib_store().lock().unwrap_or_else(|e| e.into_inner());
    st.bias_dps = [0.0; 3];
    st.bias_locked = false;
    st.pending_bias_override = Some(([0.0; 3], false));
    st.phase = CalibPhase::Idle;
    TELEM_CALIBRATED.store(false, Ordering::Relaxed);
    CALIB_TICK.fetch_add(1, Ordering::Relaxed);
}

pub fn calib_snapshot() -> CalibSnapshot {
    let st = calib_store().lock().unwrap_or_else(|e| e.into_inner());
    let (phase, remaining_s, progress, spread_dps, shake_resets) = match st.phase {
        CalibPhase::Idle => {
            let spread = if st.samples.len() >= 2 {
                let mut lo = [f32::INFINITY; 3];
                let mut hi = [f32::NEG_INFINITY; 3];
                for s in st.samples.iter().rev().take(30) {
                    for k in 0..3 {
                        lo[k] = lo[k].min(s[k]);
                        hi[k] = hi[k].max(s[k]);
                    }
                }
                (0..3).fold(0.0f32, |m, k| m.max(hi[k] - lo[k]))
            } else {
                0.0
            };
            (CalibUiPhase::Idle, 3.0, 0.0, spread, 0)
        }
        CalibPhase::Running {
            elapsed_s,
            duration_s,
            min,
            max,
            count,
            shake_resets,
            ..
        } => {
            let spread = if count > 0 {
                (0..3).fold(0.0f32, |m, k| m.max((max[k] - min[k]).max(0.0)))
            } else {
                0.0
            };
            (
                CalibUiPhase::Running,
                (duration_s - elapsed_s).max(0.0),
                (elapsed_s / duration_s.max(0.1)).clamp(0.0, 1.0),
                spread,
                shake_resets,
            )
        }
        CalibPhase::Completed { spread_dps } => {
            (CalibUiPhase::Completed, 0.0, 1.0, spread_dps, 0)
        }
    };
    CalibSnapshot {
        samples: st.samples.iter().copied().collect(),
        latest_dps: st.latest_raw_dps,
        bias_dps: st.bias_dps,
        calibrated: st.bias_locked,
        has_signal: st.has_signal,
        phase,
        remaining_s,
        progress,
        spread_dps,
        shake_resets,
    }
}

fn observe_live_calib(raw_dps: [f32; 3], dt: f32) -> Option<([f32; 3], bool)> {
    let Ok(mut st) = calib_store().try_lock() else {
        return None;
    };
    st.has_signal = true;
    st.latest_raw_dps = raw_dps;
    st.sample_accum_dt += dt;
    if st.sample_accum_dt >= CALIB_WAVEFORM_DT || st.samples.is_empty() {
        st.sample_accum_dt = 0.0;
        if st.samples.len() >= CALIB_WAVEFORM_LEN {
            st.samples.pop_front();
        }
        st.samples.push_back(raw_dps);
        CALIB_TICK.fetch_add(1, Ordering::Relaxed);
    }

    if let CalibPhase::Running {
        elapsed_s,
        duration_s,
        sum,
        count,
        min,
        max,
        shake_resets,
    } = &mut st.phase
    {
        for k in 0..3 {
            min[k] = min[k].min(raw_dps[k]);
            max[k] = max[k].max(raw_dps[k]);
            sum[k] += f64::from(raw_dps[k]);
        }
        *count += 1;
        *elapsed_s += dt;
        let spread = (0..3).fold(0.0f32, |m, k| m.max(max[k] - min[k]));
        let mean_too_large = *count >= 4 && (0..3).any(|k| (sum[k] / f64::from(*count)).abs() > 25.0);
        if spread > CALIB_SHAKE_LIMIT_DPS || mean_too_large {
            *elapsed_s = 0.0;
            *sum = [0.0; 3];
            *count = 0;
            *min = [f32::INFINITY; 3];
            *max = [f32::NEG_INFINITY; 3];
            *shake_resets = shake_resets.saturating_add(1);
            CALIB_TICK.fetch_add(1, Ordering::Relaxed);
        } else if *elapsed_s >= *duration_s && *count >= 16 {
            let n = f64::from(*count);
            let bias = [
                (sum[0] / n) as f32,
                (sum[1] / n) as f32,
                (sum[2] / n) as f32,
            ];
            st.bias_dps = bias;
            st.bias_locked = true;
            st.pending_bias_override = Some((bias, true));
            st.phase = CalibPhase::Completed { spread_dps: spread };
            CALIB_TICK.fetch_add(1, Ordering::Relaxed);
        }
    }

    st.pending_bias_override.take()
}

fn sync_calib_bias_display(bias_dps: [f32; 3], locked: bool) {
    if let Ok(mut st) = calib_store().try_lock() {
        st.bias_dps = bias_dps;
        st.bias_locked = locked;
    }
}

static TELEM_SPEED_BITS: AtomicU32 = AtomicU32::new(0);
static TELEM_GAIN_BITS: AtomicU32 = AtomicU32::new(0);
static TELEM_OUT_BITS: AtomicU32 = AtomicU32::new(0);
static TELEM_CALIBRATED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, Default)]
pub struct Telemetry {
    pub curve_speed_dps: f32,
    pub current_gain: f32,
    pub out_speed_dps: f32,
    pub bias_calibrated: bool,
}

pub fn telemetry() -> Telemetry {
    Telemetry {
        curve_speed_dps: f32::from_bits(TELEM_SPEED_BITS.load(Ordering::Relaxed)),
        current_gain: f32::from_bits(TELEM_GAIN_BITS.load(Ordering::Relaxed)),
        out_speed_dps: f32::from_bits(TELEM_OUT_BITS.load(Ordering::Relaxed)),
        bias_calibrated: TELEM_CALIBRATED.load(Ordering::Relaxed),
    }
}

fn config_path() -> PathBuf {
    crate::root().join("Data/ms_gyro.json")
}

fn active_store() -> &'static Mutex<ActiveMsState> {
    ACTIVE_STORE.get_or_init(|| Mutex::new(ActiveMsState::load_initial()))
}

fn write_global_default_json(cfg: &MsGyroConfig) -> Result<(), String> {
    let mut json_val = cfg.to_json();
    if let Some(obj) = json_val.as_object_mut() {
        obj.insert("enabled".into(), json!(enabled()));
    }
    let dir = crate::root().join("Data");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let tmp = dir.join("ms_gyro.tmp");
    let text = serde_json::to_string_pretty(&json_val).map_err(|e| e.to_string())?;
    fs::write(&tmp, text)
        .and_then(|_| fs::rename(&tmp, dir.join("ms_gyro.json")))
        .map_err(|e| e.to_string())
}

pub fn enabled() -> bool {
    match MS_ENABLED_STATE.load(Ordering::Relaxed) {
        1 => false,
        2 => true,
        _ => {
            #[cfg(test)]
            {
                return false;
            }
            #[cfg(not(test))]
            {
                let pref_val = crate::desktop::prefs()[PREF_KEY].as_bool();
                let on = pref_val.unwrap_or_else(|| {
                    fs::read_to_string(config_path())
                        .ok()
                        .and_then(|s| serde_json::from_str::<Value>(s.trim_start_matches('\u{feff}')).ok())
                        .and_then(|j| j["enabled"].as_bool())
                        .unwrap_or(false)
                });
                MS_ENABLED_STATE.store(if on { 2 } else { 1 }, Ordering::Relaxed);
                on
            }
        }
    }
}

pub fn set_enabled_runtime(on: bool) {
    MS_ENABLED_STATE.store(if on { 2 } else { 1 }, Ordering::Relaxed);
}

pub fn persist_enabled_flag(on: bool) {
    set_enabled_runtime(on);
    let global_cfg = active_store()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .global_default
        .clone();
    let _ = write_global_default_json(&global_cfg);
}

/// Sync the active VDF layout path, parsed Action Sets, and edited set index with the MS engine.
/// Automatically switches to that VDF's sidecar (`Data/ms_profiles/<key>.json`) and rebuilds
/// the 1000Hz in-game Action-Set/Layer switch table.
pub fn sync_active_vdf(
    path: Option<&Path>,
    file_label: &str,
    vdf_profile: &crate::profile::Profile,
    set_idx: usize,
) {
    let mut st = active_store().lock().unwrap_or_else(|e| e.into_inner());
    let new_key = path.map(profiles::vdf_profile_key);
    let label = file_label
        .trim_end_matches(".vdf")
        .trim_end_matches(".VDF")
        .to_owned();
    let mut changed = false;

    if st.vdf_key != new_key {
        st.vdf_key = new_key.clone();
        st.vdf_label = if label.is_empty() {
            "全局默认".into()
        } else {
            label
        };
        st.profile = match &new_key {
            Some(key) => profiles::load_sidecar_at(&crate::root(), key)
                .unwrap_or_else(|| VdfMsProfile::from_default(st.global_default.clone())),
            None => VdfMsProfile::from_default(st.global_default.clone()),
        };
        changed = true;
    } else if !label.is_empty() && st.vdf_label != label {
        st.vdf_label = label;
    }

    let mut titles = BTreeMap::new();
    for s in &vdf_profile.sets {
        titles.insert(s.id.clone(), s.title.clone());
    }
    if titles.is_empty() {
        titles.insert("0".into(), "默认操作集".into());
    }
    st.set_titles = titles;

    let (new_set_id, new_set_title) = vdf_profile
        .sets
        .get(set_idx)
        .or_else(|| vdf_profile.sets.first())
        .map(|s| (s.id.clone(), s.title.clone()))
        .unwrap_or_else(|| ("0".into(), "默认操作集".into()));

    if st.editor_set_id != new_set_id {
        st.editor_set_id = new_set_id.clone();
        st.live_runtime_set_id = new_set_id;
        changed = true;
    }
    st.editor_set_title = new_set_title;

    let new_rules = profiles::extract_switch_rules(vdf_profile);
    if st.switch_rules != new_rules {
        st.switch_rules = new_rules;
        changed = true;
    }

    if changed {
        CONFIG_GEN.fetch_add(1, Ordering::Relaxed);
    }
}

/// Reload the current VDF's sidecar from disk (e.g. after restoring a snapshot backup).
pub fn reload_active_sidecar() {
    let mut st = active_store().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(ref key) = st.vdf_key
        && let Some(loaded) = profiles::load_sidecar_at(&crate::root(), key)
    {
        st.profile = loaded;
        CONFIG_GEN.fetch_add(1, Ordering::Relaxed);
    }
}

pub fn active_context() -> ActiveContext {
    let st = active_store().lock().unwrap_or_else(|e| e.into_inner());
    let live_title = st
        .set_titles
        .get(&st.live_runtime_set_id)
        .cloned()
        .unwrap_or_else(|| {
            if st.live_runtime_set_id == "0" {
                "默认操作集".into()
            } else {
                format!("操作集 #{}", st.live_runtime_set_id)
            }
        });
    ActiveContext {
        vdf_label: st.vdf_label.clone(),
        has_vdf_sidecar: st.vdf_key.is_some(),
        editor_set_id: st.editor_set_id.clone(),
        editor_set_title: st.editor_set_title.clone(),
        has_set_override: st.profile.has_set_override(&st.editor_set_id),
        live_set_title: live_title,
        override_count: st.profile.sets.len(),
    }
}

pub fn config() -> MsGyroConfig {
    let st = active_store().lock().unwrap_or_else(|e| e.into_inner());
    st.profile.resolve(&st.editor_set_id).clone()
}

pub fn config_generation() -> u64 {
    CONFIG_GEN.load(Ordering::Relaxed)
}

pub fn set_current_set_override(enable: bool) -> Result<(), String> {
    let (vdf_key, profile_snapshot) = {
        let mut st = active_store().lock().unwrap_or_else(|e| e.into_inner());
        if st.editor_set_id == "0" {
            return Ok(());
        }
        let id = st.editor_set_id.clone();
        if enable {
            let def = st.profile.default.clone();
            st.profile.sets.entry(id).or_insert(def);
        } else {
            st.profile.sets.remove(&id);
        }
        CONFIG_GEN.fetch_add(1, Ordering::Relaxed);
        (st.vdf_key.clone(), st.profile.clone())
    };
    if let Some(key) = vdf_key {
        profiles::save_sidecar_at(&crate::root(), &key, &profile_snapshot)?;
    }
    Ok(())
}

pub fn update_config(mutate: impl FnOnce(&mut MsGyroConfig) -> Result<(), String>) -> Result<(), String> {
    let (vdf_key, profile_snapshot, write_global) = {
        let mut st = active_store().lock().unwrap_or_else(|e| e.into_inner());
        let is_default = st.editor_set_id == "0";
        if is_default {
            mutate(&mut st.profile.default)?;
            st.global_default = st.profile.default.clone();
        } else {
            let id = st.editor_set_id.clone();
            let def = st.profile.default.clone();
            let entry = st.profile.sets.entry(id).or_insert(def);
            mutate(entry)?;
        }
        CONFIG_GEN.fetch_add(1, Ordering::Relaxed);
        (
            st.vdf_key.clone(),
            st.profile.clone(),
            is_default.then(|| st.global_default.clone()),
        )
    };
    if let Some(key) = vdf_key {
        profiles::save_sidecar_at(&crate::root(), &key, &profile_snapshot)?;
    }
    if let Some(global_cfg) = write_global {
        write_global_default_json(&global_cfg)?;
    }
    Ok(())
}

pub fn save_current_sidecar_for(dst_vdf: &Path) -> Result<(), String> {
    let prof = active_store()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .profile
        .clone();
    let key = profiles::vdf_profile_key(dst_vdf);
    profiles::save_sidecar_at(&crate::root(), &key, &prof)
}

pub fn copy_profile_sidecar(src_vdf: &Path, dst_vdf: &Path) {
    let _ = profiles::copy_sidecar_at(&crate::root(), src_vdf, dst_vdf);
}

pub fn reset_hold_angles() -> Result<(), String> {
    update_config(|c| {
        c.hold_angles = [0.0, 0.0, 0.0];
        Ok(())
    })
}

// ── Real-Time WinUSB Pre-Processor (runs inside winusb::consume) ──────────────

#[derive(Default)]
struct AimSmoothing {
    ema: Option<Vec2>,
    decay: Decay,
    one_euro: [OneEuro; 2],
}

impl AimSmoothing {
    fn reset(&mut self) {
        self.ema = None;
        self.decay.reset();
        self.one_euro[0].reset();
        self.one_euro[1].reset();
    }

    fn tick(&mut self, cfg: &MsGyroConfig, mut rate: Vec2, dt: f32) -> Vec2 {
        match cfg.smoothing {
            SmoothingKind::Ema => {
                if cfg.smoothing_ms > 0.0 {
                    let w = 1.0 - (-dt / (cfg.smoothing_ms / 1000.0)).exp();
                    rate = self.ema.unwrap_or(rate).lerp(rate, w);
                }
                self.ema = Some(rate);
                rate
            }
            SmoothingKind::Decay => {
                self.decay
                    .smooth(rate.x, rate.y, dt, cfg.smoothing_ms / 1000.0, cfg.decay_threshold)
            }
            SmoothingKind::OneEuro => Vec2::new(
                self.one_euro[0].filter(rate.x, dt, cfg.one_euro_cutoff, cfg.one_euro_beta),
                self.one_euro[1].filter(rate.y, dt, cfg.one_euro_cutoff, cfg.one_euro_beta),
            ),
        }
    }
}

#[derive(Default)]
struct StationaryBias {
    window: VecDeque<(f32, [f32; 3], f32)>,
    bias_dps: [f32; 3],
    locked: bool,
}

impl StationaryBias {
    fn observe(
        &mut self,
        raw_dps: [f32; 3],
        accel_norm_g: f32,
        dt: f32,
        auto: bool,
        manual_override: Option<([f32; 3], bool)>,
    ) -> [f32; 3] {
        if let Some((bias, locked)) = manual_override {
            self.bias_dps = bias;
            self.locked = locked;
            self.window.clear();
        } else if auto {
            self.window.push_back((dt, raw_dps, accel_norm_g));
            let mut span_s: f32 = self.window.iter().map(|(t, _, _)| *t).sum();
            while span_s > 0.70 && self.window.len() > 2 {
                if let Some((t, _, _)) = self.window.pop_front() {
                    span_s -= t;
                }
            }
            if span_s >= 0.55 && self.window.len() >= 16 {
                let mut g_min = [f32::INFINITY; 3];
                let mut g_max = [f32::NEG_INFINITY; 3];
                let mut g_sum = [0.0f32; 3];
                let mut a_min = f32::INFINITY;
                let mut a_max = f32::NEG_INFINITY;
                for &(_, g, a) in &self.window {
                    for k in 0..3 {
                        g_min[k] = g_min[k].min(g[k]);
                        g_max[k] = g_max[k].max(g[k]);
                        g_sum[k] += g[k];
                    }
                    a_min = a_min.min(a);
                    a_max = a_max.max(a);
                }
                let n = self.window.len() as f32;
                let mean = g_sum.map(|s| s / n);
                let quiet_gyro = (0..3).all(|k| (g_max[k] - g_min[k]) < 1.8 && mean[k].abs() < 12.0);
                let quiet_accel = (a_max - a_min) < 0.045 && (accel_norm_g - 1.0).abs() < 0.12;
                if quiet_gyro && quiet_accel {
                    if !self.locked {
                        self.bias_dps = mean;
                        self.locked = true;
                    } else {
                        for k in 0..3 {
                            self.bias_dps[k] += (mean[k] - self.bias_dps[k]) * 0.15;
                        }
                    }
                    sync_calib_bias_display(self.bias_dps, self.locked);
                    self.window.clear();
                }
            }
        }
        TELEM_CALIBRATED.store(self.locked, Ordering::Relaxed);
        [
            raw_dps[0] - self.bias_dps[0],
            raw_dps[1] - self.bias_dps[1],
            raw_dps[2] - self.bias_dps[2],
        ]
    }
}

/// Complementary gyro + accel gravity estimator in canonical (F, R, D) body basis.
#[derive(Default)]
struct FusedGravity {
    down_frd: Vec3,
    settled: bool,
}

impl FusedGravity {
    fn reset(&mut self) {
        *self = Self::default();
    }

    fn tick(&mut self, cg_dps: Vec3, ca_g: Vec3, dt: f32, world_mode: bool) -> Vec3 {
        // Canonical accel is (F, L, U) reading reaction UP; convert to DOWN in gyro (F, R, D): (-x, +y, +z).
        let down_meas = Vec3::new(-ca_g.x, ca_g.y, ca_g.z);
        let acc_mag = down_meas.length();

        if self.settled && dt > 0.0 {
            // Rotate current down estimate instantaneously in body frame by -omega * dt (dq^-1 * down).
            let omega_rad = cg_dps * (std::f32::consts::PI / 180.0);
            let w_len = omega_rad.length();
            if w_len > 1e-6 {
                let dq = Quat::from_axis_angle(omega_rad / w_len, w_len * dt);
                self.down_frd = (dq.conjugate() * self.down_frd).normalize_or_zero();
            }
        }

        if acc_mag > 0.05 {
            let meas_unit = down_meas / acc_mag;
            if !self.settled {
                self.down_frd = meas_unit;
                self.settled = true;
            } else {
                // Trust accelerometer strongly near 1g, suppress during translational hand shakes.
                let dev = (acc_mag - 1.0).abs();
                let steady = (1.0 - dev * 3.5).clamp(0.03, 1.0);
                let tau = if world_mode { 1.5 } else { 0.45 };
                let alpha = (1.0 - (-dt / tau).exp()) * steady;
                self.down_frd = self.down_frd.lerp(meas_unit, alpha).normalize_or_zero();
            }
        }

        if self.settled { self.down_frd } else { Vec3::Z }
    }
}

pub struct Processor {
    cached_cfg: MsGyroConfig,
    cached_profile: VdfMsProfile,
    cached_rules: Vec<SetSwitchRule>,
    set_tracker: RuntimeSetTracker,
    cached_gen: u64,
    calibrator: StationaryBias,
    gravity: FusedGravity,
    smoothing: AimSmoothing,
    brake: Brake,
    click_gate: ClickStabilityGate,
    recovery: f32,
    rem_gx: f32,
    rem_gy: f32,
    q_virt: Quat,
}

impl Default for Processor {
    fn default() -> Self {
        let (profile, rules, set_id) = {
            let st = active_store().lock().unwrap_or_else(|e| e.into_inner());
            (
                st.profile.clone(),
                st.switch_rules.clone(),
                st.editor_set_id.clone(),
            )
        };
        let mut tracker = RuntimeSetTracker::default();
        tracker.reset(&set_id);
        let cfg = profile.resolve(&set_id).clone();
        Self {
            cached_cfg: cfg,
            cached_profile: profile,
            cached_rules: rules,
            set_tracker: tracker,
            cached_gen: config_generation(),
            calibrator: StationaryBias::default(),
            gravity: FusedGravity::default(),
            smoothing: AimSmoothing::default(),
            brake: Brake::default(),
            click_gate: ClickStabilityGate::default(),
            recovery: 1.0,
            rem_gx: 0.0,
            rem_gy: 0.0,
            q_virt: Quat::IDENTITY,
        }
    }
}

impl Processor {
    pub fn reset_device(&mut self) {
        self.calibrator = StationaryBias::default();
        self.gravity.reset();
        self.smoothing.reset();
        self.brake.reset();
        self.click_gate.reset();
        self.recovery = 1.0;
        self.rem_gx = 0.0;
        self.rem_gy = 0.0;
        self.q_virt = Quat::IDENTITY;
        self.set_tracker.prev_mask = 0;
    }

    fn sync_config(&mut self) {
        let g = config_generation();
        if g != self.cached_gen {
            let (profile, rules, set_id) = {
                let st = active_store().lock().unwrap_or_else(|e| e.into_inner());
                (
                    st.profile.clone(),
                    st.switch_rules.clone(),
                    st.editor_set_id.clone(),
                )
            };
            self.cached_profile = profile;
            self.cached_rules = rules;
            self.set_tracker.reset(&set_id);
            self.cached_cfg = self
                .cached_profile
                .resolve_layered(&self.set_tracker.base_set_id, &self.set_tracker.active_layers)
                .clone();
            self.cached_gen = g;
        }
    }

    /// Process one DS4-normalized physical report (plus optional Switch 1 Pro 3× subframes).
    /// Returns the relay DS4 report to transmit to Virtual Controller A (`GIH.Mapped.exe --source-ds4`).
    pub fn process(
        &mut self,
        frame: &[u8; 64],
        ns1_subframes: Option<&[[i16; 6]; 3]>,
        dt_sec: Option<f32>,
        has_imu: bool,
    ) -> [u8; 64] {
        if !enabled() || !has_imu {
            return *frame;
        }
        self.sync_config();
        self.process_active(frame, ns1_subframes, dt_sec)
    }

    fn process_active(
        &mut self,
        frame: &[u8; 64],
        ns1_subframes: Option<&[[i16; 6]; 3]>,
        dt_sec: Option<f32>,
    ) -> [u8; 64] {
        let total_dt = dt_sec.unwrap_or(0.004).clamp(0.0002, 0.050);
        let btn_mask = physical_buttons_mask(frame);
        if !self.cached_rules.is_empty() {
            let ext_mask = profiles::extended_buttons_mask(frame);
            if self.set_tracker.update(ext_mask, &self.cached_rules) {
                self.cached_cfg = self
                    .cached_profile
                    .resolve_layered(
                        &self.set_tracker.base_set_id,
                        &self.set_tracker.active_layers,
                    )
                    .clone();
                if let Ok(mut st) = active_store().try_lock() {
                    st.live_runtime_set_id = self.set_tracker.active_set_id().to_owned();
                }
            }
        }

        let (out_yaw_right, out_pitch_up) = if let Some(subs) = ns1_subframes {
            let sub_dt = total_dt / 3.0;
            let mut sum = Vec2::ZERO;
            for sub in subs {
                sum += self.eval_subframe(*sub, sub_dt, btn_mask);
            }
            let avg = sum / 3.0;
            (avg.x, avg.y)
        } else {
            let raw6 = [
                i16::from_le_bytes([frame[13], frame[14]]),
                i16::from_le_bytes([frame[15], frame[16]]),
                i16::from_le_bytes([frame[17], frame[18]]),
                i16::from_le_bytes([frame[19], frame[20]]),
                i16::from_le_bytes([frame[21], frame[22]]),
                i16::from_le_bytes([frame[23], frame[24]]),
            ];
            let v = self.eval_subframe(raw6, total_dt, btn_mask);
            (v.x, v.y)
        };

        // Encode 1:1 physical deg/s * gain into DS4 16.0 LSB/(deg/s) with 1st-order Sigma-Delta remainder.
        // DS4 sign convention: +GyroX = pitch nose-up (+out_pitch_up), -GyroY = turn right (+out_yaw_right).
        let target_gx = out_pitch_up * 16.0 + self.rem_gx;
        let ds4_gx = if target_gx.abs() >= 32767.0 {
            self.rem_gx = 0.0;
            target_gx.signum() as i16 * 32767
        } else {
            let q = target_gx.round();
            self.rem_gx = target_gx - q;
            q as i16
        };

        let target_gy = -out_yaw_right * 16.0 + self.rem_gy;
        let ds4_gy = if target_gy.abs() >= 32767.0 {
            self.rem_gy = 0.0;
            target_gy.signum() as i16 * 32767
        } else {
            let q = target_gy.round();
            self.rem_gy = target_gy - q;
            q as i16
        };

        // Advance virtual rigid-body orientation q_virt from exact quantized DS4 angular velocity
        // so Steam Input's complementary gravity filter sees 0.000000 pitch/roll residual.
        let omega_ds4_rad = Vec3::new(
            f32::from(ds4_gx) / 16.0,
            f32::from(ds4_gy) / 16.0,
            0.0,
        ) * (std::f32::consts::PI / 180.0);
        let w_mag = omega_ds4_rad.length();
        if w_mag > 1e-6 {
            let dq = Quat::from_axis_angle(omega_ds4_rad / w_mag, w_mag * total_dt);
            self.q_virt = (self.q_virt * dq).normalize();
        }
        let virt_accel = self.q_virt.conjugate() * Vec3::new(0.0, 8192.0, 0.0);
        let ds4_ax = virt_accel.x.round().clamp(-32767.0, 32767.0) as i16;
        let ds4_ay = virt_accel.y.round().clamp(-32767.0, 32767.0) as i16;
        let ds4_az = virt_accel.z.round().clamp(-32767.0, 32767.0) as i16;

        let mut out = *frame;
        out[13..15].copy_from_slice(&ds4_gx.to_le_bytes());
        out[15..17].copy_from_slice(&ds4_gy.to_le_bytes());
        out[17..19].copy_from_slice(&0i16.to_le_bytes());
        out[19..21].copy_from_slice(&ds4_ax.to_le_bytes());
        out[21..23].copy_from_slice(&ds4_ay.to_le_bytes());
        out[23..25].copy_from_slice(&ds4_az.to_le_bytes());
        out
    }

    /// Evaluates one IMU subframe `[ds4_gx, ds4_gy, ds4_gz, ds4_ax, ds4_ay, ds4_az]`,
    /// returning `Vec2(out_yaw_right_dps, out_pitch_up_dps)`.
    fn eval_subframe(&mut self, ds4_imu: [i16; 6], dt: f32, btn_mask: u16) -> Vec2 {
        let raw_ds4_dps = [
            f32::from(ds4_imu[0]) / 16.0,
            f32::from(ds4_imu[1]) / 16.0,
            f32::from(ds4_imu[2]) / 16.0,
        ];
        let ds4_g = [
            f32::from(ds4_imu[3]) / 8192.0,
            f32::from(ds4_imu[4]) / 8192.0,
            f32::from(ds4_imu[5]) / 8192.0,
        ];
        let manual_override = observe_live_calib(raw_ds4_dps, dt);
        // Canonical frame (HidReading):
        //   cg = (roll=+right-down, pitch=+nose-up, yaw=+turn-right)
        //   ca = (fwd=+nose-up, side=+right-down, vert=+flat-up)
        let ca = Vec3::new(-ds4_g[2], -ds4_g[0], ds4_g[1]);
        let accel_norm = ca.length();
        let cal_ds4_dps = self.calibrator.observe(
            raw_ds4_dps,
            accel_norm,
            dt,
            self.cached_cfg.auto_calibrate,
            manual_override,
        );
        let cg = Vec3::new(-cal_ds4_dps[2], cal_ds4_dps[0], -cal_ds4_dps[1]);

        let world_mode = matches!(
            self.cached_cfg.space,
            SpaceKind::WorldTurn | SpaceKind::WorldLean
        );
        let down_frd = self.gravity.tick(cg, ca, dt, world_mode);
        // Apply optional manual habit grip hold rotation as a rigid-body frame transform
        // to BOTH cg and down_frd so gravity and angular velocity stay aligned across all 6 spaces.
        let [hp, hy, hr] = self.cached_cfg.hold_angles;
        let hold_q = if hp != 0.0 || hy != 0.0 || hr != 0.0 {
            Some(
                Quat::from_rotation_z(hy.to_radians())
                    * Quat::from_rotation_y(hp.to_radians())
                    * Quat::from_rotation_x(hr.to_radians()),
            )
        } else {
            None
        };

        let h_cg = match hold_q {
            Some(q) => q * cg,
            None => cg,
        };
        let h_down = match hold_q {
            Some(q) => (q * down_frd).normalize_or_zero(),
            None => down_frd,
        };

        // Project 3D angular velocity onto 2D screen axes (mx = turn right, my = screen down)
        let (mx, my) = match self.cached_cfg.space {
            SpaceKind::LocalYaw => {
                let share = self.cached_cfg.roll_contribution.clamp(-100.0, 100.0) / 100.0;
                (h_cg.z - h_cg.x * share, -h_cg.y)
            }
            SpaceKind::YawPlusRoll => {
                let share = self.cached_cfg.roll_contribution.clamp(-100.0, 100.0) / 100.0;
                (h_cg.z - h_cg.x * share, -h_cg.y)
            }
            space => {
                // JSM right-handed body frame (X=right/pitch, Y=up/yaw, Z=back/roll) matching grav = -ds4_g.
                let rx = h_cg.y;
                let ry = -h_cg.z;
                let rz = -h_cg.x;
                let grav = Vec3::new(h_down.y, -h_down.z, -h_down.x).normalize_or_zero();
                let flatness = grav.y.abs();
                let upness = grav.z.abs();
                let trust = ((flatness.max(upness) - 0.125) / 0.125).clamp(0.0, 1.0);
                let along = grav.x;
                let pitch_axis_raw = Vec3::new(
                    1.0 - grav.x * along,
                    -grav.y * along,
                    -grav.z * along,
                );
                let pitch_axis = (pitch_axis_raw.length_squared() > 1e-6)
                    .then(|| pitch_axis_raw.normalize_or_zero());
                let roll_axis = pitch_axis.and_then(|p| {
                    let r = p.cross(grav);
                    (r.length_squared() > 1e-6).then(|| r.normalize_or_zero())
                });
                let gyro_jsm = Vec3::new(rx, ry, rz);
                let off_pitch = (ry * ry + rz * rz).sqrt();

                match space {
                    SpaceKind::PlayerTurn => {
                        let yaw = grav.y * ry + grav.z * rz;
                        let x = yaw.signum() * (yaw.abs() * 2.0).min(off_pitch);
                        (x, -rx)
                    }
                    SpaceKind::PlayerLean => {
                        let x = if let Some(roll) = roll_axis {
                            let wr = roll.y * ry + roll.z * rz;
                            wr.signum() * (wr.abs() * 1.41).min(off_pitch) * trust
                        } else {
                            0.0
                        };
                        (x, -rx)
                    }
                    SpaceKind::WorldTurn => {
                        let y = pitch_axis.map_or(0.0, |p| -p.dot(gyro_jsm) * trust);
                        (grav.dot(gyro_jsm), y)
                    }
                    SpaceKind::WorldLean => {
                        let y = pitch_axis.map_or(0.0, |p| -p.dot(gyro_jsm) * trust);
                        let x = roll_axis.map_or(0.0, |r| r.dot(gyro_jsm) * trust);
                        (x, y)
                    }
                    SpaceKind::LocalYaw | SpaceKind::YawPlusRoll => unreachable!(),
                }
            }
        };

        let mut rate = Vec2::new(mx, my);

        // ButtonStability (pre-click median hold across microswitch jolt)
        let stabilized = self.click_gate.filter(
            self.cached_cfg.stability_enabled,
            self.cached_cfg.stability_buttons,
            btn_mask,
            self.cached_cfg.stability_press,
            self.cached_cfg.stability_release,
            self.cached_cfg.stability_strength,
            self.cached_cfg.stability_hold_ms,
            self.cached_cfg.stability_recover_ms,
            rate,
            dt,
        );
        rate = self.cached_cfg.stability_axis.select(rate, stabilized);

        // Idle noise subtraction
        if self.cached_cfg.noise_threshold > 0.0 {
            let sub = self.cached_cfg.idle_axis.select(Vec2::ZERO, rate);
            let mag = sub.length();
            let gated = if mag > 0.0 {
                sub * ((mag - self.cached_cfg.noise_threshold).max(0.0) / mag)
            } else {
                Vec2::ZERO
            };
            rate = self.cached_cfg.idle_axis.select(rate, gated);
        }

        // Smoothing (EMA / Decay / OneEuro)
        let smoothed = self.smoothing.tick(
            &self.cached_cfg,
            self.cached_cfg.smooth_axis.select(Vec2::ZERO, rate),
            dt,
        );
        rate = self.cached_cfg.smooth_axis.select(rate, smoothed);

        let speed_before_cutoff = self
            .cached_cfg
            .brake_axis
            .select(Vec2::ZERO, rate)
            .length();

        // Cutoff deadzone + recovery ramp
        let gated_sub = self.cached_cfg.idle_axis.select(Vec2::ZERO, rate);
        let gated_speed = gated_sub.length();
        let recovered = if self.cached_cfg.cutoff_dps > 0.0 && gated_speed <= self.cached_cfg.cutoff_dps {
            self.recovery = 0.0;
            Vec2::ZERO
        } else if self.cached_cfg.recovery_ms > 0.0 {
            self.recovery = (self.recovery + dt / (self.cached_cfg.recovery_ms / 1000.0)).min(1.0);
            gated_sub * self.recovery
        } else {
            self.recovery = 1.0;
            gated_sub
        };
        rate = self.cached_cfg.idle_axis.select(rate, recovered);

        // 8-Curve Acceleration Gain & Deceleration Brake
        let curve_speed = rate.length();
        let gain = eval_gain(&self.cached_cfg.accel, curve_speed);
        let brake_omega = self
            .cached_cfg
            .brake_axis
            .select(Vec2::ZERO, rate)
            .length();
        let brake_mult = self.brake.tick(
            self.cached_cfg.brake_strength,
            self.cached_cfg.brake_threshold,
            dt,
            speed_before_cutoff,
            brake_omega,
        );
        rate = self
            .cached_cfg
            .brake_axis
            .select(rate * gain, rate * (gain * brake_mult));

        // Base sensitivity & vertical ratio
        rate.x *= self.cached_cfg.sensitivity;
        rate.y *= self.cached_cfg.sensitivity * self.cached_cfg.vertical_ratio;

        // Axial Angle Snap
        let snapped = angle_snap(
            self.cached_cfg.angle_snap,
            self.cached_cfg.angle_snap_ease,
            rate.x,
            rate.y,
        );
        rate = self.cached_cfg.snap_axis.select(rate, snapped);

        if self.cached_cfg.invert_x {
            rate.x = -rate.x;
        }
        if self.cached_cfg.invert_y {
            rate.y = -rate.y;
        }

        TELEM_SPEED_BITS.store(curve_speed.to_bits(), Ordering::Relaxed);
        TELEM_GAIN_BITS.store((gain * brake_mult).to_bits(), Ordering::Relaxed);
        TELEM_OUT_BITS.store(rate.length().to_bits(), Ordering::Relaxed);

        // Convert screen-down Y back to +pitch_up for DS4 GyroX encoding
        Vec2::new(rate.x, -rate.y)
    }
}

// ── Lossless Steam VDF Base Enforcer ──────────────────────────────────────────

const BASE_COMMON: &[(&str, &str)] = &[
    ("gyro_to_2d_conversion_style", "0"),
    ("acceleration", "0"),
    ("gyro_speed_deadzone", "0"),
    ("gyro_precision_speed", "0"),
    ("gyro_vertical_horizontal_ratio", "400"),
    ("trackball", "0"),
    ("rotation_2", "0"),
    ("mouse_dampening_trigger", "0"),
    ("invert_x", "0"),
    ("invert_y", "0"),
];

const BASE_MOUSE_EXTRA: &[(&str, &str)] = &[("mouse_move_threshold", "0")];

const BASE_JOYSTICK_EXTRA: &[(&str, &str)] = &[
    ("gyro_to_joystick_power_curve", "100"),
    ("gyro_speed_to_joystick_min", "0"),
    ("acceleration_axis_style", "1"),
    ("gyro_to_joystick_enable_angle_catchup", "0"),
    ("gyro_lock_extents", "0"),
];

const BASE_DEFLECTION: &[(&str, &str)] = &[
    ("gyro_to_joystick_power_curve", "100"),
    ("gyro_speed_deadzone", "0"),
    ("gyro_precision_speed", "0"),
    ("gyro_vertical_horizontal_ratio", "400"),
    ("rotation_2", "0"),
    ("invert_x", "0"),
    ("invert_y", "0"),
    ("acceleration_axis_style", "1"),
    ("gyro_to_joystick_enable_angle_catchup", "0"),
    ("gyro_lock_extents", "0"),
    ("gyro_to_joystick_deflection_use_gravity_roll", "0"),
    ("gyro_to_joystick_deflection_use_gravity", "0"),
];

fn required_base_pairs(mode: &str) -> Option<&'static [(&'static str, &'static str)]> {
    match mode {
        "gyro_to_mouse" | "gyro_to_joystick" | "gyro_to_camera_angles" => Some(BASE_COMMON),
        "gyro_to_joystick_deflection" => Some(BASE_DEFLECTION),
        _ => None,
    }
}

fn extra_base_pairs(mode: &str) -> &'static [(&'static str, &'static str)] {
    match mode {
        "gyro_to_mouse" => BASE_MOUSE_EXTRA,
        "gyro_to_joystick" => BASE_JOYSTICK_EXTRA,
        _ => &[],
    }
}

/// Surgically rewrites all gyro aiming groups in `text` to the assembly-verified
/// Steam Input 1:1 linear 0-filter lossless base while preserving activation buttons,
/// base sensitivity, joystick anti-deadzone/max speed, haptics, and all other VDF content.
pub fn enforce_vdf_lossless_base(text: &str) -> Result<(String, bool), String> {
    let root = read(text)?;
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();

    for g in root.all("group") {
        let mode = g.text("mode");
        let Some(common) = required_base_pairs(mode) else {
            continue;
        };
        let pairs: Vec<(&str, &str)> = common
            .iter()
            .chain(extra_base_pairs(mode).iter())
            .copied()
            .collect();

        if let Some(settings) = g.get("settings") {
            if settings.value.is_some() {
                continue;
            }
            let mut missing = String::new();
            for (k, v) in pairs {
                let mut existing = settings.all(k);
                if let Some(first) = existing.next() {
                    if first.value.as_deref() != Some(v) {
                        edits.push((first.span.clone(), quote(v)));
                    }
                    // Deduplicate any repeated keys safely
                    for dup in existing {
                        edits.push((dup.key_start..dup.span.end, String::new()));
                    }
                } else {
                    missing.push_str(&format!("\n\t\t\t{} {}", quote(k), quote(v)));
                }
            }
            if !missing.is_empty() {
                let pos = settings.span.end - 1;
                edits.push((pos..pos, format!("{missing}\n\t\t")));
            }
        } else {
            let mut block = String::from("\n\t\t\"settings\"\n\t\t{");
            for (k, v) in pairs {
                block.push_str(&format!("\n\t\t\t{} {}", quote(k), quote(v)));
            }
            block.push_str("\n\t\t}\n\t");
            let pos = g.span.end - 1;
            edits.push((pos..pos, block));
        }
    }

    if edits.is_empty() {
        return Ok((text.to_owned(), false));
    }

    let mut out = text.to_owned();
    edits.sort_by_key(|e| e.0.start);
    let mut end = out.len();
    for (range, val) in edits.into_iter().rev() {
        if range.end > end || range.start > range.end {
            return Err("VDF 陀螺仪设置区间重叠".into());
        }
        end = range.start;
        out.replace_range(range, &val);
    }
    // Verify the resulting VDF still parses cleanly.
    read(&out)?;
    Ok((out, true))
}

/// Returns `true` when MS Gyro Curve mode is enabled and `path` contains any
/// non-lossless Steam gyro base parameters that need to be snapped back.
pub fn vdf_needs_lossless_heal(path: &std::path::Path) -> bool {
    if !enabled() || !path.is_file() {
        return false;
    }
    let Ok(raw) = fs::read_to_string(path) else {
        return false;
    };
    matches!(enforce_vdf_lossless_base(&raw), Ok((_, true)))
}

fn heal_vdf_file_unconditional(path: &std::path::Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let Ok(raw) = fs::read_to_string(path) else {
        return false;
    };
    let Ok((converted, true)) = enforce_vdf_lossless_base(&raw) else {
        return false;
    };
    crate::catalog::replace_gyro_base(path,raw,converted).is_ok()
}

/// When MS Gyro Curve mode is enabled, atomically snaps any tampered gyro base
/// parameters in `path` back to the lossless linear base. Returns `true` if healed.
pub fn heal_vdf_file_in_place(path: &std::path::Path) -> bool {
    enabled() && heal_vdf_file_unconditional(path)
}

/// Back up the exact on-disk originals before switching the Steam gyro base.
/// No editor or runtime state is changed on a failed conversion.
pub fn enforce_all_catalog_vdfs(editor: Option<&mut crate::Editor>) -> Result<usize, String> {
    let (_, files) = crate::catalog::inventory();
    convert_catalog(
        files.into_iter().map(|(_, path)| path),
        editor,
        crate::catalog::backup_checked,
    )
}

fn convert_catalog(
    files: impl IntoIterator<Item = PathBuf>,
    editor: Option<&mut crate::Editor>,
    backup: impl FnOnce(std::collections::HashMap<&Path, &str>) -> Result<String, String>,
) -> Result<usize, String> {
    // Reparse the draft before touching disk. Its bindings may be unsaved, so
    // only the disk version is ever used as the source of a published file.
    let mut draft = None;
    if let Some(ed) = &editor {
        if ed.sync_blocked {
            return Err("当前布局同步已暂停，请先解决冲突".into());
        }
        if let (converted, true) = enforce_vdf_lossless_base(&ed.profile.text)? {
            draft = Some(crate::profile::Profile::parse_selected(
                converted,
                ed.profile.layer.as_deref(),
            )?);
        }
    }
    let mut pending = Vec::new();
    let mut current = None;
    for path in files {
        if crate::catalog::is_internal_layout(&path) {
            continue;
        }
        let raw = fs::read_to_string(&path).map_err(|e| format!("{} · {e}", path.display()))?;
        let active = editor.as_ref().filter(|ed| {
            ed.path
                .as_deref()
                .is_some_and(|p| p == path || p.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
        });
        if active.is_some_and(|ed| ed.base != raw) {
            return Err("Steam 已更改当前布局，已保留磁盘文件和本地草稿，请先同步".into());
        }
        if let (converted, true) = enforce_vdf_lossless_base(&raw)? {
            if active.is_some() {
                current = Some(pending.len());
            }
            pending.push((path, raw, converted));
        }
    }

    if !pending.is_empty() {
        let originals = pending
            .iter()
            .map(|(path, raw, _)| (path.as_path(), raw.as_str()));
        backup(originals.collect()).map_err(|e| format!("布局备份失败，未转换任何文件 · {e}"))?;
        for (i, (path, raw, converted)) in pending.iter().enumerate() {
            if let Err(error) =
                crate::catalog::replace_gyro_base(path, raw.clone(), converted.clone())
            {
                // A catalog may span many game directories. Revert earlier
                // publications only if they still contain exactly our bytes.
                let mut skipped = 0;
                for (done, old, new) in pending[..i].iter().rev() {
                    if crate::catalog::replace_gyro_base(done, new.clone(), old.clone()).is_err() {
                        skipped += 1;
                    }
                }
                let warning = if skipped == 0 {
                    String::new()
                } else {
                    format!("，{skipped} 份布局未能回退，请检查备份")
                };
                return Err(format!("转换 {} 失败{warning} · {error}", path.display()));
            }
        }
    }
    if let Some(ed) = editor {
        if let Some(index) = current {
            let converted = &pending[index].2;
            if ed.saved == ed.base || ed.profile.text == ed.base {
                ed.saved = converted.clone();
            }
            ed.base = converted.clone();
        }
        if let Some(profile) = draft {
            if ed.path.is_none() && ed.profile.text == ed.base {
                ed.base = profile.text.clone();
                ed.saved = ed.base.clone();
            }
            ed.profile = profile;
            ed.version = crate::version();
        }
    }
    Ok(pending.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use curves::bezier_split;

    #[test]
    fn all_eight_ms_curves_and_bezier_subdivision_are_exact() {
        let mut a = AccelParams::default();
        a.start_dps = 20.0;
        a.full_dps = 120.0;
        a.fast_multiplier = 2.5;

        // 1. Linear
        a.curve = CurveKind::Linear;
        assert!((eval_gain(&a, 10.0) - 1.0).abs() < 1e-5);
        assert!((eval_gain(&a, 70.0) - 1.75).abs() < 1e-5);
        assert!((eval_gain(&a, 200.0) - 2.5).abs() < 1e-5);

        // 2. Natural (at start + natural_half, gain is halfway = 1.75)
        a.curve = CurveKind::Natural;
        a.natural_half = 80.0;
        assert!((eval_gain(&a, 20.0) - 1.0).abs() < 1e-5);
        assert!((eval_gain(&a, 100.0) - 1.75).abs() < 1e-4);

        // 3. Power (at start + power_ref, u = 1.0 -> t = 1 - e^-1)
        a.curve = CurveKind::Power;
        a.power_ref = 50.0;
        a.power_exp = 1.0;
        let expected_pow = 1.0 + 1.5 * (1.0 - (-1.0f32).exp());
        assert!((eval_gain(&a, 70.0) - expected_pow).abs() < 1e-4);

        // 4. Quadratic (at midpoint t=0.5 -> 1 + 1.5 * 0.25 = 1.375)
        a.curve = CurveKind::Quadratic;
        assert!((eval_gain(&a, 70.0) - 1.375).abs() < 1e-5);

        // 5. Sigmoid (at start_dps -> 1.0, monotonically increases toward 2.5)
        a.curve = CurveKind::Sigmoid;
        a.sigmoid_mid = 50.0;
        a.sigmoid_width = 12.0;
        assert!((eval_gain(&a, 20.0) - 1.0).abs() < 1e-5);
        assert!(eval_gain(&a, 70.0) > 1.6 && eval_gain(&a, 150.0) > 2.45);

        // 6. Jump
        a.curve = CurveKind::Jump;
        a.jump_width = 5.0;
        assert!((eval_gain(&a, 20.0) - 1.0).abs() < 1e-5);
        assert!((eval_gain(&a, 120.0) - 2.5).abs() < 1e-5);

        // 7. Custom piecewise
        a.curve = CurveKind::Custom;
        a.custom_points = vec![[0.0, 1.0], [50.0, 1.5], [150.0, 3.5]];
        assert!((eval_gain(&a, 25.0) - 1.25).abs() < 1e-5);
        assert!((eval_gain(&a, 100.0) - 2.5).abs() < 1e-5);

        // 8. Bezier + de Casteljau split preserves exact curve values
        a.curve = CurveKind::Bezier;
        let orig = default_bezier_points();
        let (split_pts, _) = bezier_split(orig.clone(), 95.0).unwrap();
        for dps in [0.0, 15.0, 50.0, 95.0, 130.0, 220.0, 300.0] {
            let mut a1 = a.clone();
            a1.bezier_points = orig.clone();
            let mut a2 = a.clone();
            a2.bezier_points = split_pts.clone();
            assert!((eval_gain(&a1, dps) - eval_gain(&a2, dps)).abs() < 1e-4);
        }
    }

    #[test]
    fn six_spaces_sigma_delta_and_virtual_gravity_are_consistent() {
        let mut cfg = MsGyroConfig::default();
        cfg.smoothing = SmoothingKind::Ema;
        cfg.smoothing_ms = 0.0;
        cfg.auto_calibrate = false;
        cfg.accel.curve = CurveKind::Linear;
        cfg.accel.fast_multiplier = 1.0;

        let mut proc = Processor {
            cached_cfg: cfg.clone(),
            ..Processor::default()
        };
        // Flat DS4 turning right at +20 dps (GyroY = -320) and pitching nose-up at +10 dps (GyroX = +160), AccelY = +8192
        let mut pkt = [0u8; 64];
        pkt[0] = 1;
        pkt[13..15].copy_from_slice(&160i16.to_le_bytes());
        pkt[15..17].copy_from_slice(&(-320i16).to_le_bytes());
        pkt[21..23].copy_from_slice(&8192i16.to_le_bytes());

        let out = proc.process_active(&pkt, None, Some(0.004));
        assert_eq!(i16::from_le_bytes([out[13], out[14]]), 160);
        assert_eq!(i16::from_le_bytes([out[15], out[16]]), -320);
        assert_eq!(i16::from_le_bytes([out[17], out[18]]), 0);

        // Verify virtual gravity magnitude stays ~8192 (1g) and tracks pitch nose-up (-AccelZ > 0 -> AccelZ < 0)
        for _ in 0..50 {
            let o = proc.process_active(&pkt, None, Some(0.004));
            let ax = f32::from(i16::from_le_bytes([o[19], o[20]]));
            let ay = f32::from(i16::from_le_bytes([o[21], o[22]]));
            let az = f32::from(i16::from_le_bytes([o[23], o[24]]));
            let norm = (ax * ax + ay * ay + az * az).sqrt();
            assert!((norm - 8192.0).abs() < 3.0);
            assert!(az < 0.0);
        }

        // Sub-LSB Sigma-Delta: feed 1 LSB (= 1/16 dps) scaled by sensitivity 0.4 -> 0.4 LSB/tick -> -40 LSB over 100 ticks
        cfg.sensitivity = 0.4;
        let mut sub_proc = Processor {
            cached_cfg: cfg,
            ..Processor::default()
        };
        let mut sum_gy = 0i32;
        let mut tiny = [0u8; 64];
        tiny[0] = 1;
        tiny[15..17].copy_from_slice(&(-1i16).to_le_bytes());
        tiny[21..23].copy_from_slice(&8192i16.to_le_bytes());
        for _ in 0..100 {
            let o = sub_proc.process_active(&tiny, None, Some(0.002));
            sum_gy += i32::from(i16::from_le_bytes([o[15], o[16]]));
        }
        assert_eq!(sum_gy, -40);
    }

    #[test]
    fn gravity_spaces_preserve_pitch_invariant_yaw_and_roll_signs() {
        let run_case = |space: SpaceKind, ds4_g: [f32; 3], ds4_dps: [f32; 3]| -> Vec2 {
            let mut cfg = MsGyroConfig::default();
            cfg.space = space;
            cfg.smoothing = SmoothingKind::Ema;
            cfg.smoothing_ms = 0.0;
            cfg.auto_calibrate = false;
            cfg.accel.curve = CurveKind::Linear;
            cfg.accel.fast_multiplier = 1.0;

            let mut proc = Processor {
                cached_cfg: cfg,
                ..Processor::default()
            };
            let raw6 = [
                (ds4_dps[0] * 16.0).round() as i16,
                (ds4_dps[1] * 16.0).round() as i16,
                (ds4_dps[2] * 16.0).round() as i16,
                (ds4_g[0] * 8192.0).round() as i16,
                (ds4_g[1] * 8192.0).round() as i16,
                (ds4_g[2] * 8192.0).round() as i16,
            ];
            // First tick settles gravity directly from accel
            proc.eval_subframe(raw6, 0.001, 0)
        };

        let omega = 40.0f32;
        for pitch_deg in [0.0f32, 45.0, -30.0] {
            let (s, c) = pitch_deg.to_radians().sin_cos();
            // Pitched nose-up by pitch_deg: reaction UP in DS4 (X=R, Y=U, Z=Back) is (0, cos, -sin).
            let accel = [0.0, c, -s];
            // Pure world-vertical turn RIGHT (+omega around world DOWN = -accel):
            let world_yaw_right = [0.0, -omega * c, omega * s];
            // Pure world-horizontal roll RIGHT (+omega around horizontal Forward = (0, -sin, -cos)):
            let world_roll_right = [0.0, -omega * s, -omega * c];

            for space in [SpaceKind::PlayerTurn, SpaceKind::WorldTurn] {
                let y = run_case(space, accel, world_yaw_right);
                assert!(
                    (y.x - omega).abs() < 1.0 && y.y.abs() < 0.5,
                    "{space:?} @ {pitch_deg}° world yaw right got {y:?}"
                );
                let r = run_case(space, accel, world_roll_right);
                assert!(
                    r.x.abs() < 1.0 && r.y.abs() < 0.5,
                    "{space:?} @ {pitch_deg}° world roll crosstalk got {r:?}"
                );
            }

            for space in [SpaceKind::PlayerLean, SpaceKind::WorldLean] {
                let r = run_case(space, accel, world_roll_right);
                assert!(
                    (r.x - omega).abs() < 1.0 && r.y.abs() < 0.5,
                    "{space:?} @ {pitch_deg}° world roll right got {r:?}"
                );
                let y = run_case(space, accel, world_yaw_right);
                assert!(
                    y.x.abs() < 1.0 && y.y.abs() < 0.5,
                    "{space:?} @ {pitch_deg}° world yaw crosstalk got {y:?}"
                );
            }
        }

        // World space roll compensation: rolled RIGHT 30° -> pure world pitch UP must stay vertical UP
        let (sr, cr) = 30.0f32.to_radians().sin_cos();
        let rolled_accel = [-sr, cr, 0.0];
        let world_pitch_up = [omega * cr, omega * sr, 0.0];
        for space in [SpaceKind::WorldTurn, SpaceKind::WorldLean] {
            let p = run_case(space, rolled_accel, world_pitch_up);
            assert!(
                p.x.abs() < 1.0 && (p.y - omega).abs() < 1.0,
                "{space:?} @ 30° roll world pitch up got {p:?}"
            );
        }

        // Verify manual hold_angles (e.g. 57° pitch) rotate BOTH cg and down_frd in lockstep
        // so gravity spaces never suffer a coordinate-frame mismatch.
        let run_with_hold = |space: SpaceKind,
                             hold: [f32; 3],
                             ds4_g: [f32; 3],
                             ds4_dps: [f32; 3]|
         -> Vec2 {
            let mut cfg = MsGyroConfig::default();
            cfg.space = space;
            cfg.hold_angles = hold;
            cfg.smoothing = SmoothingKind::Ema;
            cfg.smoothing_ms = 0.0;
            cfg.auto_calibrate = false;
            cfg.accel.curve = CurveKind::Linear;
            cfg.accel.fast_multiplier = 1.0;

            let mut proc = Processor {
                cached_cfg: cfg,
                ..Processor::default()
            };
            let raw6 = [
                (ds4_dps[0] * 16.0).round() as i16,
                (ds4_dps[1] * 16.0).round() as i16,
                (ds4_dps[2] * 16.0).round() as i16,
                (ds4_g[0] * 8192.0).round() as i16,
                (ds4_g[1] * 8192.0).round() as i16,
                (ds4_g[2] * 8192.0).round() as i16,
            ];
            proc.eval_subframe(raw6, 0.001, 0)
        };

        let (s57, c57) = 57.0f32.to_radians().sin_cos();
        let accel_57 = [0.0, c57, -s57];
        let yaw_right_57 = [0.0, -omega * c57, omega * s57];
        let roll_right_57 = [0.0, -omega * s57, -omega * c57];

        let hold = [57.0, 0.0, 0.0];
        for space in [SpaceKind::PlayerTurn, SpaceKind::WorldTurn] {
            let y = run_with_hold(space, hold, accel_57, yaw_right_57);
            assert!(
                (y.x - omega).abs() < 1.0 && y.y.abs() < 0.5,
                "hold_57 {space:?} world yaw right got {y:?}"
            );
            let r = run_with_hold(space, hold, accel_57, roll_right_57);
            assert!(
                r.x.abs() < 1.0 && r.y.abs() < 0.5,
                "hold_57 {space:?} world roll crosstalk got {r:?}"
            );
        }
        for space in [SpaceKind::PlayerLean, SpaceKind::WorldLean] {
            let r = run_with_hold(space, hold, accel_57, roll_right_57);
            assert!(
                (r.x - omega).abs() < 1.0 && r.y.abs() < 0.5,
                "hold_57 {space:?} world roll right got {r:?}"
            );
            let y = run_with_hold(space, hold, accel_57, yaw_right_57);
            assert!(
                y.x.abs() < 1.0 && y.y.abs() < 0.5,
                "hold_57 {space:?} world yaw crosstalk got {y:?}"
            );
        }
    }

    #[test]
    fn manual_calibration_countdown_resets_on_shake_and_locks_stationary_bias() {
        clear_zero_bias();
        // Drain the clear-bias override first
        assert_eq!(observe_live_calib([0.0, 0.0, 0.0], 0.02), Some(([0.0; 3], false)));
        start_manual_calibration(1.5);
        // Feed 0.5s stationary then a 10 dps shake -> must reset countdown & count shake
        for _ in 0..25 {
            assert!(observe_live_calib([1.5, -0.8, 0.4], 0.02).is_none());
        }
        assert!(observe_live_calib([12.0, -0.8, 0.4], 0.02).is_none());
        let mid = calib_snapshot();
        assert_eq!(mid.phase, CalibUiPhase::Running);
        assert!(mid.shake_resets >= 1);
        assert!(mid.remaining_s > 1.4);

        // Now hold stationary at [1.5, -0.8, 0.4] for 1.6s -> must complete & emit bias override
        let mut locked = None;
        for _ in 0..85 {
            if let Some(ov) = observe_live_calib([1.5, -0.8, 0.4], 0.02) {
                locked = Some(ov);
            }
        }
        let (bias, ok) = locked.expect("countdown should complete and lock bias");
        assert!(ok);
        assert!((bias[0] - 1.5).abs() < 0.05);
        assert!((bias[1] + 0.8).abs() < 0.05);
        assert!((bias[2] - 0.4).abs() < 0.05);
        let done = calib_snapshot();
        assert_eq!(done.phase, CalibUiPhase::Completed);
        assert!(!done.samples.is_empty());
        clear_zero_bias();
    }

    struct GyroFixture(PathBuf);

    impl GyroFixture {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!(
                "studio-gyro-{}-{}",
                std::process::id(),
                crate::version()
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }

        fn layout(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            let raw = include_str!("../examples/demo.vdf").replacen(
                '{',
                r#"{
                "group" { "id" "9" "mode" "gyro_to_mouse" "settings" { "acceleration" "3" } }
                // preserve comments and unrelated bindings"#,
                1,
            );
            fs::write(&path, raw).unwrap();
            path
        }
    }

    impl Drop for GyroFixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn gyro_backup_failure_leaves_editor_and_disk_untouched() {
        let f = GyroFixture::new();
        let path = f.layout("active.vdf");
        let mut ed = crate::Editor::load(&path).unwrap();
        let raw = ed.base.clone();
        let version = ed.version;
        let other = f.layout("other.vdf");
        let result = convert_catalog([path.clone(), other.clone()], Some(&mut ed), |required| {
            assert_eq!(required.len(), 2);
            assert_eq!(required[path.as_path()], raw);
            Err("backup denied".into())
        });
        assert!(result.unwrap_err().contains("backup denied"));
        assert_eq!(fs::read_to_string(path).unwrap(), raw);
        assert_eq!(fs::read_to_string(other).unwrap(), raw);
        assert_eq!(ed.profile.text, raw);
        assert_eq!(ed.base, raw);
        assert_eq!(ed.saved, raw);
        assert_eq!(ed.version, version);
    }

    #[test]
    fn gyro_concurrent_edit_survives_and_earlier_publications_roll_back() {
        let f = GyroFixture::new();
        let first = f.layout("first.vdf");
        let second = f.layout("second.vdf");
        let mut ed = crate::Editor::load(&second).unwrap();
        let raw = ed.base.clone();
        let newer = raw.replace("key_press R", "key_press Z");
        assert_ne!(raw, newer);
        let stamp = fs::metadata(&second).unwrap().modified().unwrap();
        let result = convert_catalog([first.clone(), second.clone()], Some(&mut ed), |_| {
            fs::write(&second, &newer).unwrap();
            fs::File::options()
                .write(true)
                .open(&second)
                .unwrap()
                .set_modified(stamp)
                .unwrap();
            Ok(String::new())
        });
        assert!(result.is_err());
        assert_eq!(fs::read_to_string(&first).unwrap(), raw);
        assert_eq!(fs::read_to_string(&second).unwrap(), newer);
        assert_eq!(ed.base, raw);
        assert_eq!(ed.profile.text, raw);
        // Stale clean editors must never follow the batch with a direct rewrite.
        assert!(convert_catalog([second.clone()], Some(&mut ed), |_| panic!()).is_err());
        assert_eq!(fs::read_to_string(&second).unwrap(), newer);
    }

    #[test]
    fn gyro_switch_transforms_only_disk_baseline_and_keeps_unsaved_bindings() {
        let f = GyroFixture::new();
        let path = f.layout("active.vdf");
        let foreign = path.with_extension("ms_base.tmp");
        fs::write(&foreign, "unrelated").unwrap();
        let mut ed = crate::Editor::load(&path).unwrap();
        let raw = ed.base.clone();
        let draft = raw.replace("key_press R", "key_press T");
        ed.profile = crate::profile::Profile::parse(draft.clone()).unwrap();
        let edited = Some(std::time::SystemTime::now());
        ed.edited_at = edited;
        let converted = enforce_vdf_lossless_base(&raw).unwrap().0;
        let count = convert_catalog([path.clone()], Some(&mut ed), |required| {
            assert_eq!(required[path.as_path()], raw);
            Ok(String::new())
        })
        .unwrap();
        assert_eq!(count, 1);
        assert_ne!(raw, converted);
        assert_eq!(fs::read_to_string(&path).unwrap(), converted);
        assert_eq!(ed.base, converted);
        assert_eq!(ed.saved, converted);
        assert_eq!(ed.edited_at, edited);
        assert_eq!(
            ed.profile.text,
            enforce_vdf_lossless_base(&draft).unwrap().0
        );
        assert_ne!(ed.profile.text, ed.base);
        assert_eq!(fs::read_to_string(&foreign).unwrap(), "unrelated");
        assert_eq!(
            convert_catalog([path], Some(&mut ed), |_| panic!()).unwrap(),
            0
        );
    }

    #[test]
    fn gyro_clean_editor_advances_only_after_checked_publication() {
        let f = GyroFixture::new();
        let path = f.layout("active.vdf");
        let mut ed = crate::Editor::load(&path).unwrap();
        let raw = ed.base.clone();
        let original_version = ed.version;
        let alias = f.0.join("other.vdf");
        fs::hard_link(&path, &alias).unwrap();
        assert!(convert_catalog([path.clone()], Some(&mut ed), |_| Ok(String::new())).is_err());
        assert_eq!(fs::read_to_string(&alias).unwrap(), raw);
        assert_eq!(ed.profile.text, raw);
        assert_eq!(ed.version, original_version);
        fs::remove_file(alias).unwrap();
        assert_eq!(
            convert_catalog([path.clone()], Some(&mut ed), |_| Ok(String::new())).unwrap(),
            1
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), ed.base);
        assert_eq!(ed.saved, ed.base);
        assert_eq!(ed.profile.text, ed.base);
        assert_ne!(ed.version, original_version);
        assert_ne!(ed.base, raw);
    }

    #[test]
    fn gyro_empty_catalog_and_internal_layout_need_no_backup_or_publication() {
        let f = GyroFixture::new();
        let path = f.layout("_studio_physical.vdf");
        let raw = fs::read_to_string(&path).unwrap();
        assert_eq!(convert_catalog([], None, |_| panic!()).unwrap(), 0);
        assert_eq!(
            convert_catalog([path.clone()], None, |_| panic!()).unwrap(),
            0
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), raw);
    }

    #[test]
    fn vdf_lossless_base_preserves_activation_and_sensitivity_while_zeroing_filters() {
        let vdf = r#""controller_mappings"
{
	"controller_type" "controller_ps4"
	"group"
	{
		"id" "9"
		"mode" "gyro_to_mouse"
		"settings"
		{
			"gyro_ratchet_button_mask" "33554432"
			"gyro_natural_sensitivity" "350"
			"gyro_to_2d_conversion_style" "4"
			"acceleration" "3"
			"gyro_speed_deadzone" "55"
			"trackball" "1"
			"invert_y" "1"
		}
		"inputs" {}
	}
	"group"
	{
		"id" "12"
		"mode" "gyro_to_joystick"
		"settings"
		{
			"output_joystick" "1"
			"gyro_to_joystick_out_min" "160"
			"gyro_speed_to_joystick_max" "2400"
			"gyro_to_joystick_power_curve" "220"
			"gyro_speed_to_joystick_min" "30"
			"acceleration" "2"
		}
	}
}"#;
        let (converted, changed) = enforce_vdf_lossless_base(vdf).unwrap();
        assert!(changed);
        // Idempotent second pass
        let (again, changed_again) = enforce_vdf_lossless_base(&converted).unwrap();
        assert!(!changed_again);
        assert_eq!(converted, again);

        let root = read(&converted).unwrap();
        let g9 = root.all("group").find(|g| g.text("id") == "9").unwrap().get("settings").unwrap();
        assert_eq!(g9.text("gyro_ratchet_button_mask"), "33554432");
        assert_eq!(g9.text("gyro_natural_sensitivity"), "350");
        assert_eq!(g9.text("gyro_to_2d_conversion_style"), "0");
        assert_eq!(g9.text("acceleration"), "0");
        assert_eq!(g9.text("gyro_speed_deadzone"), "0");
        assert_eq!(g9.text("gyro_precision_speed"), "0");
        assert_eq!(g9.text("gyro_vertical_horizontal_ratio"), "400");
        assert_eq!(g9.text("trackball"), "0");
        assert_eq!(g9.text("mouse_move_threshold"), "0");
        assert_eq!(g9.text("invert_x"), "0");
        assert_eq!(g9.text("invert_y"), "0");

        let g12 = root.all("group").find(|g| g.text("id") == "12").unwrap().get("settings").unwrap();
        assert_eq!(g12.text("output_joystick"), "1");
        assert_eq!(g12.text("gyro_to_joystick_out_min"), "160");
        assert_eq!(g12.text("gyro_speed_to_joystick_max"), "2400");
        assert_eq!(g12.text("gyro_to_joystick_power_curve"), "100");
        assert_eq!(g12.text("gyro_speed_to_joystick_min"), "0");
        assert_eq!(g12.text("acceleration_axis_style"), "1");
        assert_eq!(g12.text("gyro_to_joystick_enable_angle_catchup"), "0");
        assert_eq!(g12.text("gyro_lock_extents"), "0");
        assert_eq!(g12.text("acceleration"), "0");
        assert_eq!(g12.text("gyro_to_2d_conversion_style"), "0");

        // Verify disk self-healing helper snaps tampered autosave/VDF files back cleanly
        let tmp = std::env::temp_dir().join(format!("ms_heal_test_{}.vdf", std::process::id()));
        fs::write(&tmp, vdf).unwrap();
        assert!(heal_vdf_file_unconditional(&tmp));
        assert!(!heal_vdf_file_unconditional(&tmp));
        let healed = fs::read_to_string(&tmp).unwrap();
        assert_eq!(healed, converted);
        let _ = fs::remove_file(&tmp);
    }
}

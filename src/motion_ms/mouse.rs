//! Steam supplies 2D movement. Physical reports only gate the filter and track buttons.
//! Steam retains activation and mapping. Injected moves carry no source ID:
//! stay neutral without recent motion or while another mouse binding is used.
use super::Processor;
use std::{
    cell::RefCell,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::*},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{LPARAM, LRESULT, POINT, WPARAM},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const GYRO: u8 = 1;
const LEFT: u8 = 2;
const RIGHT: u8 = 4;
const PAD: u8 = 8;
const TAG: usize = 0x53495352;
static ROUTE: AtomicU8 = AtomicU8::new(0);
static LIVE: AtomicBool = AtomicBool::new(false);
static WORKER: AtomicBool = AtomicBool::new(false);
static EPOCH: AtomicU64 = AtomicU64::new(1);
static SAMPLE: Mutex<Option<Output>> = Mutex::new(None);
static PIXELS_PER_DEGREE: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(45f32.to_bits());
struct Output {
    proc: Processor,
    epoch: u64,
    sample: Instant,
    last_event: Option<Instant>,
    mix: f32,
    buttons: u16,
}
impl Output {
    fn response(&mut self, now: Instant, d: [i32; 2]) -> [f32; 2] {
        if self.mix == 0. || self.proc.cached_cfg.mouse_passthrough() {
            self.last_event = None;
            return [1.; 2];
        }
        let elapsed = self
            .last_event
            .replace(now)
            .map(|last| now.saturating_duration_since(last).as_secs_f32());
        if elapsed.is_none_or(|dt| dt > 0.05) {
            self.proc.reset_transform();
        }
        let dt = elapsed.unwrap_or(0.004).clamp(0.001, 0.016);
        // Approximate angular speed solely from the Steam mouse output. Roll
        // discarded by Steam must never contribute to acceleration.
        let units = dt * f32::from_bits(PIXELS_PER_DEGREE.load(Relaxed));
        let raw = super::Vec2::new(d[0] as f32 / units, d[1] as f32 / units);
        let (out, base) = self.proc.filter_rate(raw, self.buttons, dt, true);
        gain([raw.x, raw.y], [out.x, out.y], [base; 2]).map(|g| 1. + self.mix * (g - 1.))
    }
}
pub(crate) fn configured() -> bool {
    ROUTE.load(Acquire) & GYRO != 0
}
pub(crate) fn layout(p: &crate::profile::Profile, i: usize) {
    let mut flags = 0;
    if i < p.sets.len() && p.gyro(i) == 1 {
        flags = GYRO;
        let setting = |key: &str, default: f32| {
            p.read_setting(i, 0, "gyro", key)
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|x| x.is_finite() && *x > 0.)
                .unwrap_or(default)
        };
        let px = setting("flickstick_rotation_sensitivity", 6545.)
            * setting("gyro_natural_sensitivity", 250.)
            / 36000.;
        PIXELS_PER_DEGREE.store(px.clamp(0.01, 3000.).to_bits(), Relaxed);
        for (name, bit) in [
            ("joystick", LEFT),
            ("right_joystick", RIGHT),
            ("left_trackpad", PAD),
            ("right_trackpad", PAD),
            ("center_trackpad", PAD),
        ] {
            if matches!(
                p.quick_mode(i, name).as_deref(),
                Some("joystick_mouse" | "mouse_region" | "flickstick" | "absolute_mouse")
            ) {
                flags |= bit;
            }
        }
    }
    if ROUTE.swap(flags, AcqRel) != flags {
        EPOCH.fetch_add(1, AcqRel);
    }
}
pub(crate) fn running(on: bool) {
    let active = on && configured() && super::enabled();
    if LIVE.swap(active, AcqRel) != active {
        EPOCH.fetch_add(1, AcqRel);
    }
    if active && !WORKER.swap(true, AcqRel) {
        if std::thread::Builder::new()
            .name("MS mouse output".into())
            .spawn(worker)
            .is_err()
        {
            WORKER.store(false, Release);
        }
    }
}
// The residual from a smoother may point in the previous direction at
// reversal. Never divide it by near-zero speed or reverse Steam's vector.
pub(super) fn gain(raw: [f32; 2], out: [f32; 2], base: [f32; 2]) -> [f32; 2] {
    std::array::from_fn(|i| {
        let limit = base[i].abs().min(8.);
        if !raw[i].is_finite() || !out[i].is_finite() || !base[i].is_finite() {
            return 1.;
        }
        let sign = base[i].signum();
        if raw[i].abs() < 0.12 {
            return sign * limit;
        }
        sign * (sign * out[i] / raw[i]).clamp(0., limit)
    })
}
#[derive(Default)]
struct Gate {
    blocked: bool,
    released: Option<Instant>,
}
impl Gate {
    fn mix(&mut self, now: Instant, flags: u8, f: &[u8; 64]) -> f32 {
        let radius = if self.blocked { 12 } else { 19 };
        let pushed = |i: usize| {
            (i32::from(f[i]) - 128).pow(2) + (i32::from(f[i + 1]) - 128).pow(2) > radius * radius
        };
        let pad = f[33] > 0 && (f[35] & 128 == 0 || f[39] & 128 == 0);
        if flags & LEFT != 0 && pushed(1)
            || flags & RIGHT != 0 && pushed(3)
            || flags & PAD != 0 && pad
        {
            self.blocked = true;
            self.released = None;
            return 0.;
        }
        if self.blocked {
            self.released = Some(now);
            self.blocked = false;
        }
        self.released.map_or(1., |t| {
            ((now.duration_since(t).as_secs_f32() - 0.025) / 0.09).clamp(0., 1.)
        })
    }
}
#[derive(Default)]
pub(crate) struct Reference {
    gate: Gate,
    last: Option<Instant>,
    epoch: u64,
}
impl Reference {
    pub(crate) fn observe(
        &mut self,
        frame: &[u8; 64],
        _subs: Option<&[[i16; 6]; 3]>,
        dt: Option<f32>,
        imu: bool,
        extra: u32,
    ) {
        if !LIVE.load(Acquire) || !imu {
            return;
        }
        let now = Instant::now();
        let epoch = EPOCH.load(Acquire);
        let elapsed = self
            .last
            .replace(now)
            .map(|t| now.duration_since(t).as_secs_f32());
        if self.epoch != epoch || elapsed.is_some_and(|d| d > 0.1) {
            if let Ok(mut slot) = SAMPLE.lock() {
                *slot = None;
            }
            self.gate = Gate::default();
            self.epoch = epoch;
        }
        let mix = self.gate.mix(now, ROUTE.load(Acquire), frame);
        let moving = [13, 15, 17]
            .into_iter()
            .any(|i| i16::from_le_bytes([frame[i], frame[i + 1]]).unsigned_abs() > 8);
        let Ok(mut slot) = SAMPLE.lock() else {
            return;
        };
        let output = slot.get_or_insert_with(|| Output {
            proc: Processor::default(),
            epoch,
            sample: now,
            last_event: None,
            mix: 0.,
            buttons: 0,
        });
        let proc = &mut output.proc;
        proc.sync_config();
        proc.track_set(frame);
        // Continue to supply the existing calibration monitor without
        // projecting, correcting or re-encoding the original six axes.
        let policy = super::IDLE_POLICY.load(Acquire);
        if policy & 1 != 0 {
            proc.observe_idle(now, policy, frame, _subs, extra);
        }
        if super::CALIB_STORE
            .get()
            .is_some_and(|store| store.open.load(Acquire))
        {
            proc.process_direct(frame, dt.or(elapsed));
        }
        output.buttons = super::physical_buttons_mask(frame);
        output.sample = now;
        output.mix = if moving { mix } else { 0. };
        if mix == 0. {
            output.last_event = None;
        }
    }
}
thread_local! {static FRACTION:RefCell<(u64,[f32;2])>=const{RefCell::new((0,[0.;2]))};}
fn scale(delta: [i32; 2], gain: [f32; 2], frac: &mut [f32; 2]) -> [i32; 2] {
    std::array::from_fn(|i| {
        let v = delta[i] as f32 * gain[i] + frac[i];
        frac[i] = v - v.round();
        v.round() as i32
    })
}
unsafe extern "system" fn mouse(n: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if n == HC_ACTION as i32 && w == WM_MOUSEMOVE as usize && LIVE.load(Acquire) {
            let m = &*(l as *const MSLLHOOKSTRUCT);
            if m.flags == 1 && m.dwExtraInfo == 0 && intercept(m) {
                return 1;
            }
        }
        CallNextHookEx(std::ptr::null_mut(), n, w, l)
    }
}
// WH_MOUSE_LL reports desktop pixels, already scaled by Windows. Replaying
// these as device counts would apply the user's pointer speed a second time.
fn absolute_axis(pixel: i32, origin: i32, extent: i32) -> Option<i32> {
    if !(1..=65536).contains(&extent) {
        return None;
    }
    let p = i64::from(pixel.saturating_sub(origin).clamp(0, extent - 1));
    Some(((p * 65536 + 32768) / i64::from(extent)) as i32)
}
fn output_move(pos: POINT, out: [i32; 2]) -> Option<(i32, i32, u32)> {
    unsafe {
        let mut info = CURSORINFO {
            cbSize: std::mem::size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        if GetCursorInfo(&mut info) == 0 {
            return None;
        }
        if info.flags & CURSOR_SHOWING == 0 {
            // Retain relative input for games that hide and recenter the cursor.
            return Some((out[0], out[1], MOUSEEVENTF_MOVE));
        }
        let x = absolute_axis(
            pos.x.saturating_add(out[0]),
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
        )?;
        let y = absolute_axis(
            pos.y.saturating_add(out[1]),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )?;
        Some((
            x,
            y,
            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        ))
    }
}
fn intercept(m: &MSLLHOOKSTRUCT) -> bool {
    let e = EPOCH.load(Acquire);
    let mut pos = POINT::default();
    if unsafe { GetCursorPos(&mut pos) } == 0 {
        return false;
    }
    let d = [m.pt.x.saturating_sub(pos.x), m.pt.y.saturating_sub(pos.y)];
    if d.iter().any(|a| a.unsigned_abs() > 128) || d == [0, 0] {
        return false;
    }
    let g = {
        let Ok(mut slot) = SAMPLE.try_lock() else {
            return false;
        };
        let Some(output) = slot.as_mut() else {
            return false;
        };
        if output.epoch != e || output.sample.elapsed() > Duration::from_millis(18) {
            return false;
        }
        output.response(Instant::now(), d)
    };
    if g == [1.; 2] {
        FRACTION.with(|f| *f.borrow_mut() = (0, [0.; 2]));
        return false;
    }
    let out = FRACTION.with(|f| {
        let mut data = f.borrow_mut();
        if data.0 != e {
            *data = (e, [0.; 2]);
        }
        scale(d, g, &mut data.1)
    });
    if out == d {
        return false;
    }
    if out != [0, 0] {
        let Some((dx, dy, flags)) = output_move(pos, out) else {
            return false;
        };
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx,
                    dy,
                    mouseData: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: TAG,
                },
            },
        };
        if unsafe { SendInput(1, &input, std::mem::size_of::<INPUT>() as i32) } != 1 {
            return false;
        }
    }
    true
}
fn worker() {
    unsafe {
        let h = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), std::ptr::null_mut(), 0);
        if !h.is_null() {
            let mut msg = MSG::default();
            while LIVE.load(Acquire) {
                MsgWaitForMultipleObjects(0, std::ptr::null(), 0, 100, QS_ALLINPUT);
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            UnhookWindowsHookEx(h);
        } else {
            std::thread::sleep(Duration::from_secs(2));
        }
        WORKER.store(false, Release);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bypass_only_mouse_sticks_and_fade_in() {
        let mut gate = Gate::default();
        let t = Instant::now();
        let mut f = [0; 64];
        f[1..5].fill(128);
        f[3] = 240;
        assert_eq!(gate.mix(t, LEFT, &f), 1.);
        assert_eq!(gate.mix(t, RIGHT, &f), 0.);
        f[3] = 143;
        assert_eq!(gate.mix(t, RIGHT, &f), 0.);
        f[3] = 128;
        assert_eq!(gate.mix(t, RIGHT, &f), 0.);
        assert!((gate.mix(t + Duration::from_millis(70), RIGHT, &f) - 0.5).abs() < 0.001);
        assert_eq!(gate.mix(t + Duration::from_millis(120), RIGHT, &f), 1.);
    }
    #[test]
    fn reversal_cannot_amplify_or_invert_without_explicit_inversion() {
        assert_eq!(gain([0.2, -0.2], [8., 9.], [0.5, 1.]), [0.5, 0.]);
        assert_eq!(gain([0., 1.], [3., -1.], [0.5, -1.]), [0.5, -1.]);
    }
    #[test]
    fn desktop_pixels_round_trip_with_negative_origin() {
        for extent in [1920, 2560, 3840, 5760] {
            for x in 0..extent {
                let normalized = absolute_axis(x - 1920, -1920, extent).unwrap();
                assert_eq!(normalized * extent / 65536, x);
            }
        }
        assert!(absolute_axis(1, 0, 0).is_none());
    }
    #[test]
    fn legacy_space_settings_cannot_rotate_or_invert_steam_mouse_input() {
        let now = Instant::now();
        let mut o = Output {
            proc: Processor::default(),
            epoch: 1,
            sample: now,
            last_event: None,
            mix: 1.,
            buttons: 0,
        };
        let cfg = &mut o.proc.cached_cfg;
        *cfg = super::super::MsGyroConfig::default();
        cfg.space = super::super::SpaceKind::WorldLean;
        cfg.invert_x = true;
        cfg.invert_y = true;
        cfg.roll_contribution = 100.;
        cfg.angle_snap = 25.;
        cfg.vertical_ratio = 2.;
        cfg.hold_angles = [20.; 3];
        assert!(cfg.mouse_passthrough());
        assert_eq!(o.response(now, [7, -4]), [1.; 2]);
        o.proc.cached_cfg.sensitivity = 0.5;
        assert_eq!(o.response(now, [7, -4]), [0.5; 2]);
        o.mix = 0.;
        assert_eq!(o.response(now, [7, -4]), [1.; 2]);
    }
    #[test]
    fn preserves_fractional_motion() {
        let mut f = [0.; 2];
        let mut total = 0;
        for _ in 0..100 {
            total += scale([1, 0], [0.25, 1.], &mut f)[0];
        }
        assert_eq!(total, 25);
    }
}

#[cfg(test)]
mod replay;

use crate::{
    hid::{Origin, Sony, Touch},
    stick,
    ui::Studio,
};
use slint::ModelRc;
use std::ffi::{CStr, c_char, c_void};
use std::time::{Duration, Instant};
mod events;
pub(crate) use events::verify_event_queue;
mod preview;
pub(crate) use preview::{Readback,clear_source};
type Pad = *mut c_void;
type HasSensor = unsafe extern "C" fn(Pad, i32) -> bool;
type ReadFinger =
    unsafe extern "C" fn(Pad, i32, i32, *mut bool, *mut f32, *mut f32, *mut f32) -> bool;
const TOUCH_BUTTON: i32 = 20;

struct OpenPad {
    id: u32,
    handle: Pad,
    physical: bool,
    verified_slot: bool,
    opened:Instant,
    waiting_scan:bool,
    physical_gyro: bool,
    // None for unverified devices. A simple Bluetooth report can still
    // carry the physical click even when SDL exposes no touch contacts.
    physical_fingers: Option<i32>,
}

// An SDL fallback destination is an open connection, never a player index,
// name, VID/PID or merged preview. Steam can hide physical devices from SDL.
struct RumbleTarget {
    id: u32,
    path: String,
    hid: bool,
}

impl RumbleTarget {
    fn sdl_only_path(path: &str, verified_slot: bool, no_usbip: impl FnOnce() -> bool) -> Option<String> {
        let valid = if preview::anonymous_slot(path) {
            verified_slot
        } else {
            // A non-HID Xbox/GameInput device may have a native Windows
            // interface path. Do not guess its origin while USB/IP is live.
            crate::hid::interface_id(path).is_none()
                && crate::hid::verified_source(path)
                && no_usbip()
        };
        valid.then(|| path.to_owned())
    }

    fn discover(
        devices: &[OpenPad],
        inventory: &[(String, String)],
        sdl_only: impl FnOnce(&OpenPad) -> Option<String>,
    ) -> Option<Self> {
        let mut physical = devices.iter().filter(|d| d.physical);
        let dev = physical.next()?;
        if dev.id == 0 || physical.next().is_some() {
            return None;
        }
        let (path, hid) = match inventory {
            [(_, path)] if !path.is_empty() => (path.clone(), true),
            [] => (sdl_only(dev)?, false),
            // Steam can expose a single SDL handle while multiple physical
            // controllers are present. Never fall through to that handle.
            _ => return None,
        };
        Some(Self { id: dev.id, path, hid })
    }

    fn matches(&self, id: u32, path: &str, serial: &str, verified_slot: bool) -> bool {
        self.id == id
            && studio_mode(serial).is_none()
            && if preview::anonymous_slot(path) {
                verified_slot && (self.hid || self.path.eq_ignore_ascii_case(path))
            } else {
                self.path.eq_ignore_ascii_case(path)
            }
    }
}

struct DirectRetry {
    pulse: u64,
    epoch: u64,
    sdl_id: u32,
}

impl DirectRetry {
    fn allowed(&self, pulse: u64, epoch: Option<u64>, receipt: Option<bool>, mapped: bool) -> bool {
        !mapped && pulse >> 63 == 1 && self.pulse == pulse
            && epoch == Some(self.epoch) && receipt == Some(false)
    }
}

fn rumble_pulse(left: u16, right: u16, ms: u32) -> (u16, u16, u32) {
    // SDL interprets nonzero motors with a zero duration as unbounded.
    if ms == 0 || (left == 0 && right == 0) {
        (0, 0, 0)
    } else {
        (left, right, ms.min(250))
    }
}

fn unshielded_rumble_session(
    direct_epoch: Option<u64>,
    sdl_id: impl FnOnce() -> Option<u32>,
) -> Option<(u32, bool, u64)> {
    // The verified HID attachment outlives Steam/SDL slot changes. Only look
    // up a fallback handle if there is no supported direct attachment.
    direct_epoch
        .map(|epoch| (0, false, epoch))
        .or_else(|| sdl_id().filter(|&id| id != 0).map(|id| (id, false, 0)))
}

// Raw Sony reports may describe the same pad SDL has already opened. The HID
// preview combines all fresh reports, so it is one fallback input, not an
// additional SDL device. The separate virtual output monitor never counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PreviewSource {
    Waiting,
    RawPs4,
    RawPs5,
    Sdl { first: u32, count: usize },
}

pub(crate) fn model_name(id: i32) -> &'static str {
    match id {
        1 => "Xbox 360",
        2 => "DualShock 4",
        3 => "Switch 2 Pro",
        4 => "DualSense",
        5 => "DualSense Edge",
        6 => "Switch Pro",
        7 => crate::hid::gordon::NAME,
        _ => "",
    }
}

pub(crate) fn physical_mode_from_name(name: &str) -> Option<i32> {
    crate::controller::Controller::from_name(name).map(|pad| pad.family())
}

pub(crate) fn detected_controller(w: &Studio) -> Option<crate::controller::Controller> {
    use crate::controller::Controller;
    if crate::hid::winusb::physical_connected() {
        return Controller::from_reader(crate::hid::winusb::physical_kind());
    }
    if w.get_physical_count() == 1 {
        return Controller::from_name(w.get_physical_model().as_str());
    }
    None
}

pub(crate) fn detected_physical_mode(w: &Studio) -> Option<i32> {
    detected_controller(w).map(|pad| pad.family())
}

#[test]
fn physical_mode_from_name_maps_all_controller_families() {
    assert_eq!(physical_mode_from_name("Xbox 360"), Some(0));
    assert_eq!(physical_mode_from_name("Xbox One Controller"), Some(0));
    assert_eq!(physical_mode_from_name("DualShock 4"), Some(1));
    assert_eq!(physical_mode_from_name("DualSense Wireless Controller"), Some(1));
    assert_eq!(physical_mode_from_name("PS5 Controller (HID)"), Some(1));
    assert_eq!(physical_mode_from_name("Switch Pro"), Some(2));
    assert_eq!(physical_mode_from_name("Nintendo Switch 2 Pro"), Some(2));
    assert_eq!(physical_mode_from_name("2 个实体手柄"), None);
    assert_eq!(physical_mode_from_name(""), None);
}

// XInput-only slots can lack a serial. In that case use the relay's actual
// open device, never the mode button, to identify the connected output.
#[derive(Default)]
struct RelayModel {
    query: Option<std::thread::JoinHandle<i32>>,
    started: Option<Instant>,
    session: Option<i32>,
    model: i32,
}

impl RelayModel {
    fn poll(&mut self, active: Option<i32>, observed: Option<i32>) -> i32 {
        if observed.is_some() || active.is_none() || self.session != active {
            // Discard stale completions on stop, mode change or direct readback.
            *self = Self::default();
            if let Some(model) = observed {
                return model;
            }
            if active.is_none() {
                return 0;
            }
            self.session = active;
        }
        if self.query.as_ref().is_some_and(|job| job.is_finished()) {
            self.model = self.query.take().and_then(|j| j.join().ok()).unwrap_or(0);
        }
        if self.query.is_none()
            && self.started.is_none_or(|last| last.elapsed() >= Duration::from_millis(750))
        {
            self.started = Some(Instant::now());
            self.query = std::thread::Builder::new()
                .name("controller-status".into())
                .spawn(crate::engine::connected_virtual).ok();
        }
        self.model
    }
}

#[test]
fn stop_or_verified_readback_discards_cached_relay_model() {
    let mut relay = RelayModel { session: Some(1), model: 4, ..Default::default() };
    assert_eq!(relay.poll(None, None), 0);
    assert_eq!(relay.poll(Some(1), Some(5)), 5);
    assert_eq!(relay.poll(None, None), 0);
}

impl PreviewSource {
    fn current(devices: &[OpenPad], raw_fresh: bool) -> Self {
        let mut physical = devices.iter().filter(|d| d.physical);
        match physical.next() {
            Some(dev) => Self::Sdl {
                first: dev.id,
                count: 1 + physical.count(),
            },
            None if raw_fresh => Self::RawPs4,
            None => Self::Waiting,
        }
    }

    fn label(self, sdl_name: Option<&str>) -> String {
        match self {
            Self::Waiting => "0  ·  等待手柄连接".into(),
            Self::RawPs4 => "1  ·  PS4 Controller (HID)".into(),
            Self::RawPs5 => "1  ·  PS5 Controller (HID)".into(),
            Self::Sdl { count, .. } => {
                let name = sdl_name
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("游戏手柄");
                format!("{count}  ·  {name}")
            }
        }
    }
}

// HID and SDL often describe the same device. A verified HID collection may
// exist even when Steam prevents another program receiving reports from it.
fn physical_details(
    inventory: &[(String, String)],
    source: PreviewSource,
    sdl_name: Option<&str>,
) -> (usize, String) {
    let reported = match source {
        PreviewSource::Waiting => 0,
        PreviewSource::Sdl { count, .. } => count,
        _ => 1,
    };
    let count = inventory.len().max(reported);
    if count == 0 {
        return (0, String::new());
    }
    if count > 1 {
        // Identical models and mixed controllers are both possible. Never
        // present whichever device enumerated first as the active source.
        return (count, format!("{count} 个实体手柄"));
    }
    if let Some((id, path)) = inventory.first() {
        return (count, crate::hid::physical_name(id, path));
    }
    let name = match source {
        PreviewSource::RawPs4 => "DualShock 4",
        PreviewSource::RawPs5 => "PS5 手柄",
        _ => sdl_name.map(str::trim)
            .filter(|name| !name.is_empty() && !name.contains(['\\', '#', '\n', '\r']))
            .unwrap_or("游戏手柄"),
    };
    (count, name.chars().take(64).collect())
}

#[test]
fn reported_model_counts_a_verified_device_once_without_condensing_multiple_sources() {
    let edge = (r"HID\VID_054C&PID_0DF2\PAD".to_owned(), String::new());
    let ds4 = (r"HID\VID_054C&PID_09CC\PAD".to_owned(), String::new());
    let sdl = PreviewSource::Sdl { first: 4, count: 1 };
    assert_eq!(physical_details(std::slice::from_ref(&edge), sdl, Some("Wireless Controller")),
        (1, "DualSense Edge".into()));
    assert_eq!(physical_details(&[edge, ds4], sdl, None), (2, "2 个实体手柄".into()));
    assert_eq!(physical_details(&[], PreviewSource::Waiting, Some("DualSense")),
        (0, String::new()));
}

// SDL_sensor.h: GYRO and the independent left/right Joy-Con gyros.
// Do not query Windows for a path unless SDL actually reports a gyroscope.
fn supports_gyro(has: impl FnMut(i32) -> bool, verified: impl FnOnce() -> bool) -> bool {
    const GYROS: [i32; 3] = [2, 4, 6];
    GYROS.into_iter().any(has) && verified()
}

/// Display raw stick travel independently of button changes or active bindings.
pub(crate) fn display_axes(w: &Studio, axes: stick::Axes) {
    let [lx, ly, rx, ry] = stick::positions(axes);
    w.set_left_x(lx);
    w.set_left_y(ly);
    w.set_right_x(rx);
    w.set_right_y(ry);
}

pub(crate) fn display_touch(w: &Studio, touch: Touch) {
    let [first, second] = touch.fingers;
    let (x, y) = first.unwrap_or_default();
    let (x2, y2) = second.unwrap_or_default();
    let [left, right] = touch.halves();
    w.set_touch_x(x);
    w.set_touch_y(y);
    w.set_touch_x2(x2);
    w.set_touch_y2(y2);
    w.set_touch_down(first.is_some());
    w.set_touch_down2(second.is_some());
    w.set_touch_left(left);
    w.set_touch_right(right);
    w.set_touch_click(touch.click);
    w.set_touch_left_click(left && touch.click);
    w.set_touch_right_click(right && touch.click);
}

fn sdl_touch(p: Pad, count: i32, read: ReadFinger, click: bool) -> Touch {
    let mut touch = Touch {
        click,
        ..Touch::default()
    };
    for i in 0..count.clamp(0, 2) {
        let (mut down, mut x, mut y, mut pressure) = (false, 0., 0., 0.);
        if unsafe { read(p, 0, i, &mut down, &mut x, &mut y, &mut pressure) } && down {
            touch.add(x, y);
        }
    }
    touch
}

pub struct Pads {
    get: unsafe extern "C" fn(*mut i32) -> *mut u32,
    open: unsafe extern "C" fn(u32) -> Pad,
    close: unsafe extern "C" fn(Pad),
    update: unsafe extern "C" fn(),
    peep:events::Peep,
    flush:events::Flush,
    events:events::Events,
    raw_present:bool,
    connected: unsafe extern "C" fn(Pad) -> bool,
    instance: unsafe extern "C" fn(Pad) -> u32,
    is_virtual: unsafe extern "C" fn(u32) -> bool,
    steam_handle: unsafe extern "C" fn(Pad) -> u64,
    real_type: unsafe extern "C" fn(Pad) -> i32,
    pump: slint::Timer,
    vendor: unsafe extern "C" fn(Pad) -> u16,
    product: unsafe extern "C" fn(Pad) -> u16,
    pub(crate) physical_reports:Vec<crate::hid::RawSample>,
    pub(crate) extra_buttons:u32,
    direct: crate::hid::DirectMotors,
    direct_retry: Option<DirectRetry>,
    rumble: unsafe extern "C" fn(Pad, u16, u16, u32) -> bool,
    effect: unsafe extern "C" fn(Pad, *const c_void, i32) -> bool,
    sent: Option<(u32, [u8; 32])>,
    rumble_target: Option<RumbleTarget>,
    has_sensor: Option<HasSensor>,
    has_button: unsafe extern "C" fn(Pad, i32) -> bool,
    num_touchpads: unsafe extern "C" fn(Pad) -> i32,
    num_fingers: unsafe extern "C" fn(Pad, i32) -> i32,
    finger: ReadFinger,
    button: unsafe extern "C" fn(Pad, i32) -> bool,
    axis: unsafe extern "C" fn(Pad, i32) -> i16,
    serial: unsafe extern "C" fn(Pad) -> *const c_char,
    path: unsafe extern "C" fn(Pad) -> *const c_char,
    path_for_id: Option<unsafe extern "C" fn(u32) -> *const c_char>,
    name: unsafe extern "C" fn(Pad) -> *const c_char,
    free: unsafe extern "C" fn(Pad),
    quit: unsafe extern "C" fn(u32),
    devices: Vec<OpenPad>,
    display_only: Option<(u32, Pad, i32)>,
    display_model: Option<i32>,
    relay_model: RelayModel,
    raw: crate::hid::Preview,
    gordon_count: usize,
    physical_revision: u64,
    output: crate::hid::OutputPreview,
    preview_source: Option<PreviewSource>,
    pub source_epoch: u64,
    pub(crate) resume_scan: bool,
    xinput: Option<crate::hid::XInputTopology>,
    ticks: u32,
    old: stick::State,
    touch: Touch,
}
impl Pads {
    pub fn new() -> Result<Self, String> {
        let l = crate::engine::library("Engine/StudioPads.dll")?;
        // SDL3 uses C bool and caller-owned arrays. Keep all calls on the UI thread.
        unsafe {
            macro_rules! sym {
                ($s:literal) => {
                    *l.get(concat!("SDL_", $s).as_bytes())
                        .map_err(|e| e.to_string())?
                };
            }
            let init: unsafe extern "C" fn(u32) -> bool = sym!("InitSubSystem");
            let hint: unsafe extern "C" fn(*const c_char, *const c_char) -> bool = sym!("SetHint");
            hint(
                c"SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS".as_ptr(),
                c"1".as_ptr(),
            );
            let this = Self {
                get: sym!("GetGamepads"),
                open: sym!("OpenGamepad"),
                close: sym!("CloseGamepad"),
                update: sym!("UpdateGamepads"),
                peep:sym!("PeepEvents"),
                flush:sym!("FlushEvents"),
                events:Default::default(),
                raw_present:false,
                connected: sym!("GamepadConnected"),
                instance: sym!("GetGamepadID"),
                is_virtual: sym!("IsJoystickVirtual"),
                steam_handle:sym!("GetGamepadSteamHandle"),
                real_type:sym!("GetRealGamepadType"),
                pump:Default::default(),
                vendor:sym!("GetGamepadVendor"),
                product:sym!("GetGamepadProduct"),
                physical_reports:Vec::new(),
                extra_buttons:0,
                direct: Default::default(),
                direct_retry: None,
                rumble: sym!("RumbleGamepad"),
                effect: sym!("SendGamepadEffect"),
                sent: None,
                rumble_target: None,
                has_sensor: l
                    .get::<HasSensor>(b"SDL_GamepadHasSensor\0")
                    .ok()
                    .map(|s| *s),
                button: sym!("GetGamepadButton"),
                has_button: sym!("GamepadHasButton"),
                num_touchpads: sym!("GetNumGamepadTouchpads"),
                num_fingers: sym!("GetNumGamepadTouchpadFingers"),
                finger: sym!("GetGamepadTouchpadFinger"),
                axis: sym!("GetGamepadAxis"),
                name: sym!("GetGamepadName"),
                serial: sym!("GetGamepadSerial"),
                path: sym!("GetGamepadPath"),
                path_for_id: l
                    .get::<unsafe extern "C" fn(u32) -> *const c_char>(b"SDL_GetJoystickPathForID\0")
                    .ok()
                    .map(|s| *s),
                free: sym!("free"),
                quit: sym!("QuitSubSystem"),
                devices: vec![],
                display_only: None,
                display_model: None,
                relay_model: RelayModel::default(),
                raw: Default::default(),
                gordon_count: 0,
                physical_revision: 0,
                output: Default::default(),
                preview_source: None,
                source_epoch:0,
                resume_scan:false,
                xinput:None,
                ticks: 0,
                old: [false; stick::COUNT],
                touch: Touch::default(),
            };
            if !init(0x2000) {
                return Err("SDL 手柄初始化失败".into());
            }
            Ok(this)
        }
    }
    // Revalidate the live handle on both lookup and send. A disconnect drops
    // the session, even if its replacement uses the same USB path or serial.
    fn rumble_pad(&self) -> Option<&OpenPad> {
        let target = self.rumble_target.as_ref()?;
        let mut physical = self.devices.iter().filter(|d| d.physical);
        let dev = physical.next()?;
        if dev.id == 0 || physical.next().is_some() {
            return None;
        }
        let p = dev.handle;
        unsafe {
            if !(self.connected)(p) || (self.instance)(p) != dev.id
                || (self.is_virtual)(dev.id) || (self.steam_handle)(p) != 0
            {
                return None;
            }
            let serial = (self.serial)(p);
            let serial = if serial.is_null() {
                ""
            } else {
                CStr::from_ptr(serial).to_str().ok()?
            };
            let path = (self.path)(p);
            let path_str = if path.is_null() {
                ""
            } else {
                CStr::from_ptr(path).to_str().ok()?
            };
            if is_virtual_bus_path(path_str) || is_gih_source(path_str, serial)
                || preview::steam_slot(path_str, 0, (self.vendor)(p), (self.product)(p))
            {
                return None;
            }
            // SDL may report a slot or GameInput ID instead of the HID path.
            // Such a connection must have passed the physical topology check.
            target.matches(dev.id, path_str, serial, dev.verified_slot).then_some(dev)
        }
    }

    pub fn triggers(&mut self, frame: [u8; 32]) -> bool {
        let Some(dev) = self.rumble_pad() else {
            return true;
        };
        if !self
            .rumble_target
            .as_ref()
            .is_some_and(|t| t.hid && crate::hid::ps5_path(&t.path))
        {
            return true;
        }
        let id = dev.id;
        let (next, body) = match crate::ps::trigger_body(&frame) {
            Some(body) => (Some((id, frame)), body),
            None if self.sent.is_some_and(|s| s.0 == id) => (None, crate::ps::release()),
            None => return true,
        };
        if self.sent == next {
            return true;
        }
        if !unsafe { (self.effect)(dev.handle, body.as_ptr().cast(), body.len() as i32) } {
            return false;
        }
        self.sent = next;
        true
    }
    pub(crate) fn rumble_session(&self) -> Option<(u32, bool, u64)> {
        if crate::hid::mapped::motor_route() {
            if !crate::hid::winusb::physical_connected() || crate::hid::switcher::restoring() {
                return None;
            }
            let epoch = crate::hid::winusb::source_epoch();
            return (epoch != 0).then_some((0, true, epoch));
        }
        unshielded_rumble_session(self.direct.session(), || self.rumble_pad().map(|dev| dev.id))
    }

    pub fn rumble_id(&self) -> Option<u32> {
        self.rumble_session().map(|(id, _, _)| id)
    }

    pub(crate) fn stop_motor_test(&mut self, pulse: u64) -> Option<u64> {
        // SDL effects already carry a duration. Never redirect an asynchronous
        // stop to an SDL slot that may now belong to a different game or pad.
        if crate::hid::mapped::motor_route() {
            crate::hid::mapped::stop_test(pulse)
        } else {
            self.direct.stop_test(pulse)
        }
    }

    pub fn rumble_physical(&mut self, left: u16, right: u16, ms: u32) -> Result<Option<u64>, String> {
        self.direct_retry = None;
        let (left, right, ms) = rumble_pulse(left, right, ms);
        if crate::hid::mapped::motor_route() {
            if !matches!(self.rumble_session(), Some((0, true, _))) {
                return Err("实体手柄已断开".into());
            }
            return Ok(Some(crate::hid::mapped::push_rumble((left >> 8) as u8, (right >> 8) as u8)));
        }
        if let Some(seq) = self.direct.send((left >> 8) as u8, (right >> 8) as u8) {
            if ms > 0 && let Some(epoch) = self.direct.session()
                && let Some(target) = self.rumble_target.as_ref().filter(|t| t.hid)
            {
                self.direct_retry = Some(DirectRetry { pulse: seq, epoch, sdl_id: target.id });
            }
            return Ok(Some(seq));
        }
        if self.rumble_pad().is_some_and(|dev| unsafe {
            (self.rumble)(dev.handle, left, right, ms)
        }) {
            Ok(None)
        } else {
            Err("没有可用的实体手柄振动通道".into())
        }
    }

    // Only the initial, explicitly rejected native test may switch to SDL.
    // The caller must treat a successful SDL pulse as self-terminating.
    pub(crate) fn retry_motor_test(&mut self, pulse: u64, left: u16, right: u16, ms: u32) -> bool {
        let Some(retry) = self.direct_retry.take() else { return false };
        let (left, right, ms) = rumble_pulse(left, right, ms);
        ms > 0 && retry.allowed(
            pulse,
            self.direct.session(),
            crate::hid::mapped::written(pulse),
            crate::hid::mapped::motor_route() || crate::hid::switcher::restoring(),
        ) && self.rumble_pad().is_some_and(|dev| {
            dev.id == retry.sdl_id && unsafe { (self.rumble)(dev.handle, left, right, ms) }
        })
    }

    pub fn direct_motors(&self) -> bool {
        !crate::hid::mapped::motor_route() && self.direct.available()
    }

    /// Read-only diagnostics for the entire input-to-preview path. Store
    /// only aggregate stick travel, never a recording of button presses.
    pub fn check_motion(&mut self, w: &Studio) -> String {
        use std::time::{Duration, Instant};
        let start = Instant::now();
        let mut sectors = [0u8; 2];
        let mut peak = [0f32; 2];
        let mut returned = [false; 2];
        let mut samples = 0;
        let mut physical = 0;
        while start.elapsed() < Duration::from_secs(45) {
            self.poll(w);
            samples += 1;
            physical += i32::from(self.raw.state().is_some());
            for (j, (x, y)) in [
                (w.get_left_x(), w.get_left_y()),
                (w.get_right_x(), w.get_right_y()),
            ]
            .into_iter()
            .enumerate()
            {
                let radius = x.hypot(y);
                peak[j] = peak[j].max(radius);
                if radius > 0.4 {
                    let angle = y.atan2(x).rem_euclid(std::f32::consts::TAU);
                    sectors[j] |= 1 << ((angle / std::f32::consts::FRAC_PI_4).round() as u8 % 8);
                    returned[j] = false;
                } else if radius == 0. && sectors[j] != 0 {
                    returned[j] = true;
                }
            }
            if sectors == [255; 2] && returned == [true; 2] {
                break;
            }
            std::thread::sleep(Duration::from_millis(12));
        }
        let counts = sectors.map(u8::count_ones);
        format!(
            "samples={samples} fresh PS4={physical} sectors/8={counts:?} peak={peak:?} returned={returned:?}"
        )
    }

    pub fn sample(&mut self, w: &Studio) -> String {
        let mut raw = 0;
        let mut active = [false; 8];
        for _ in 0..50 {
            self.poll(w);
            raw += usize::from(self.raw.state().is_some());
            for j in 0..8 {
                active[j] |= self.old[stick::FIRST + j];
            }
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
        // Exercise the production verifier in read-only diagnostics without starting output.
        let verified = self
            .devices
            .iter()
            .filter(|dev| unsafe {
                (self.connected)(dev.handle)
                    && crate::engine::verify_controller((self.path)(dev.handle)) == 1
            })
            .count();
        format!(
            "SDL devices={} verified physical={verified} raw Sony fresh={raw}/50 directions seen={active:?} gyro_available={} gyro_sensor_api={} output_monitor={:?} rumble_target={} physical_count={} physical_model={:?} virtual_connected={} virtual_model={:?} virtual_readback={}",
            self.devices.iter().filter(|d| d.physical).count(),
            w.get_gyro_available(),
            self.has_sensor.is_some(),
            (1..=6)
                .find(|&model| self.output_preview(model).is_some())
                .map(model_name),
            self.rumble_id().is_some(),
            w.get_physical_count(),
            w.get_physical_model(),
            w.get_virtual_model() != 0,
            model_name(w.get_virtual_model()),
            w.get_virtual_readback()
        )
    }
    pub fn poll(&mut self, w:&Studio) {
        self.poll_with_output(w,None);
    }

    pub fn poll_with_output(&mut self,w:&Studio,sent:Option<i32>){
        self.physical_reports.clear();
        self.extra_buttons=0;
        unsafe {
            crate::ui_watch::mark(crate::ui_watch::Phase::SdlUpdate);
            (self.update)();
            self.events.collect(self.peep,self.flush,crate::signal_row::visible(w));
            let revision = crate::physical::revision();
            if revision != self.physical_revision {
                self.physical_revision = revision;
                self.resume_scan = true;
                self.raw.scan();
                self.rumble_target = None;
            }
            let raw_period = if crate::hid::switcher::taking() && !crate::hid::winusb::output_ready() {
                12
            } else {
                96
            };
            if self.ticks % raw_period == 0 {
                self.raw.scan()
            }
            let epoch=crate::hid::winusb::source_epoch();
            let evidence=crate::hid::xinput_topology();
            let xinput=evidence.map(|(_,info)|info);
            let rescan = std::mem::take(&mut self.resume_scan) || self.ticks % 45 == 0 || epoch!=self.source_epoch || self.xinput!=xinput || self.events.rescan;
            self.xinput=xinput;
            self.source_epoch=epoch;
            let mut enumerated = false;
            self.output.poll(
                (crate::hid::mapped::started() && !crate::hid::mapped::source_bridge())
                    || (w.get_output_active() && w.get_mode() == 1),
                rescan,
            );
            if rescan {
                let mut n = 0;
                crate::ui_watch::mark(crate::ui_watch::Phase::SdlEnumerate);
                let ptr = (self.get)(&mut n);
                if !ptr.is_null() {
                    enumerated = true;
                    let ids = std::slice::from_raw_parts(ptr, n.max(0) as usize);
                    crate::ui_watch::mark(crate::ui_watch::Phase::SdlClose);
                    self.devices.retain(|dev| {
                        if ids.contains(&dev.id) {
                            true
                        } else {
                            (self.close)(dev.handle);
                            false
                        }
                    });
                    if let Some((id, p, _)) = self.display_only
                        && (!ids.contains(&id) || !(self.connected)(p))
                    {
                        (self.close)(p);
                        self.display_only = None;
                    }
                    for &id in ids {
                        if self.display_only.is_some_and(|v| v.0 == id) {
                            continue;
                        }
                        if !self.devices.iter().any(|dev| dev.id == id) {
                            // While GIH shielding is active, never open newly plugged
                            // physical controllers on the UI thread (SDL_OpenGamepad
                            // performs synchronous HID feature-report I/O and races
                            // with GIH.Switch.exe flipping the device to WinUSB).
                            if crate::hid::mapped::source_bridge()
                                || crate::hid::switcher::taking()
                            {
                                let allowed = self.path_for_id.is_some_and(|get_path| {
                                    let raw_p = get_path(id);
                                    if raw_p.is_null() {
                                        return false;
                                    }
                                    let p_str = CStr::from_ptr(raw_p).to_str().unwrap_or_default();
                                    if p_str.is_empty() {
                                        return false;
                                    }
                                    let up = p_str.to_ascii_uppercase();
                                    is_gih_source(p_str, "")
                                        || up.contains("USBIP")
                                        || up.contains("VIIPER")
                                        || matches!(
                                            crate::hid::preview_origin(p_str),
                                            Origin::UsbIp(_)
                                        )
                                });
                                if !allowed {
                                    continue;
                                }
                            }
                            crate::ui_watch::mark(crate::ui_watch::Phase::SdlOpen);
                            let p = (self.open)(id);
                            if !p.is_null() {
                                crate::ui_watch::mark(crate::ui_watch::Phase::PadState);
                                self.devices.push(OpenPad {
                                    id,
                                    handle: p,
                                    physical: false,
                                    verified_slot:false,opened:Instant::now(),waiting_scan:false,
                                    physical_gyro: false,
                                    physical_fingers: None,
                                });
                            }
                        }
                    }
                    (self.free)(ptr.cast());
                }
            }
            crate::ui_watch::mark(crate::ui_watch::Phase::PadState);
            self.ticks = self.ticks.wrapping_add(1);
            let mut down = [false; stick::COUNT];
            let mut travel = [0; 4];
            let mut triggers = [0u8;2];
            let mut gyro_available = false;
            let mut touch = Touch::default();
            let source_bridge=crate::hid::mapped::source_bridge();
            let mut others=([false;stick::COUNT],[0;4]);
            let xbox_live=sent==Some(1) || (w.get_running() && !w.get_game_mode() && w.get_mode()==0)
                || (crate::hid::mapped::started() && !source_bridge && crate::hid::mapped::model()==0);
            let anonymous_count=self.devices.iter().filter(|d|{
                let p=d.handle;
                if !(self.connected)(p) || (self.is_virtual)(d.id) || (self.steam_handle)(p)!=0{return false;}
                let path=(self.path)(p);
                path.is_null() || preview::anonymous_slot(CStr::from_ptr(path).to_str().unwrap_or_default())
            }).count();
            // Do not keep a disconnected handle in the label or preview while
            // waiting for the next SDL enumeration (which can itself fail).
            self.devices.retain_mut(|dev| {
                let p = dev.handle;
                if !(self.connected)(p) {
                    (self.close)(p);
                    return false;
                }
                let live_steam=(self.steam_handle)(p);
                let virtual_slot=(self.is_virtual)(dev.id);
                // The serial can arrive after SDL_OpenGamepad. Recheck existing
                // handles before reading any input on every enumeration.
                let fresh_scan=evidence.is_some_and(|(at,_)|at>=dev.opened);
                if rescan || dev.verified_slot || (dev.waiting_scan && fresh_scan) {
                    dev.waiting_scan=false;
                    let path = (self.path)(p);
                    let path_str = if path.is_null() {
                        ""
                    } else {
                        CStr::from_ptr(path).to_str().unwrap_or_default()
                    };
                    let origin = if path_str.is_empty() {
                        Origin::Unknown
                    } else {
                        crate::hid::preview_origin(path_str)
                    };
                    let serial = (self.serial)(p);
                    let serial = if serial.is_null() {
                        ""
                    } else {
                        CStr::from_ptr(serial).to_str().unwrap_or_default()
                    };
                    if is_gih_source(path_str, serial) {
                        dev.physical = source_bridge;
                    } else {
                        dev.physical = !source_bridge && origin == Origin::Physical;
                        if route_output(
                            &mut self.display_only,
                            dev,
                            origin,
                            serial,
                            w.get_mode(),
                            |p| (self.close)(p),
                        ) {
                            return false;
                        }
                        if preview::steam_slot(path_str,live_steam,(self.vendor)(p),(self.product)(p))
                            || virtual_slot || is_virtual_bus_path(path_str)
                        {
                            dev.physical=false;
                            dev.verified_slot=false;
                        } else if !source_bridge && origin==Origin::Unknown {
                            if preview::anonymous_slot(path_str) {
                                dev.waiting_scan=!fresh_scan;
                                (dev.physical,dev.verified_slot)=preview::xinput_source(
                                    xinput,!fresh_scan,dev.verified_slot,anonymous_count);
                            } else {
                                dev.physical=preview::physical_candidate(path_str,live_steam,virtual_slot,xbox_live);
                                dev.verified_slot=false;
                            }
                        }
                    }
                }
                if rescan && dev.physical && !source_bridge {
                    let path = (self.path)(p);
                    let name = if path.is_null() { "" } else { CStr::from_ptr(path).to_str().unwrap_or_default() };
                    if !crate::physical::sdl_allowed(name,(self.vendor)(p),(self.product)(p)) {
                        dev.physical=false;
                        dev.verified_slot=false;
                    }
                }
                // The Steam handle may change between two hardware scans.
                if !source_bridge && (live_steam!=0 || virtual_slot) {
                    dev.physical=false;
                    dev.verified_slot=false;
                }
                // Keep unresolved handles available for a later scan but never
                // merge Steam XInput slots or unknown virtual devices into raw input.
                if !dev.physical {
                    return true;
                }
                // Sensor discovery is read-only. Never enable a sensor here.
                // Cache capabilities until the next existing device scan, but
                // do not wait for another scan to drop a disconnected handle.
                if rescan {
                    dev.physical_gyro = self
                        .has_sensor
                        .is_some_and(|has| supports_gyro(|kind| has(p, kind), || dev.physical));
                    let count = if (self.num_touchpads)(p) > 0 {
                        (self.num_fingers)(p, 0).clamp(0, 2)
                    } else {
                        0
                    };
                    dev.physical_fingers =
                        (count > 0 || (self.has_button)(p, TOUCH_BUTTON)).then_some(count);
                }
                // Source A remains available for existing feedback routing,
                // but is never substituted for a native report in the UI.
                if source_bridge {return true;}
                gyro_available |= dev.physical_gyro;
                let mut keys=[false;stick::COUNT];
                for (i,k) in keys[..15].iter_mut().enumerate() {
                    *k=(self.button)(p,i as i32);
                }
                let axes = std::array::from_fn(|axis| (self.axis)(p, axis as i32));
                stick::strongest(&mut travel, axes);
                stick::preview(axes, &self.old, &mut keys);
                for i in 0..2 {
                    let v=(self.axis)(p,4+i as i32);
                    keys[15+i]=v>8000;
                    triggers[i]=triggers[i].max((v.max(0) >> 7) as u8);
                }
                let vendor=(self.vendor)(p);
                // Display Capture and C independently, never as a touch action.
                if vendor==0x057e {
                    if (self.button)(p,15) {self.extra_buttons|=1<<11;}
                    if (self.button)(p,21) {self.extra_buttons|=1<<10;}
                }
                for (dst,k) in down.iter_mut().zip(keys){*dst|=k;}
                if vendor!=0x054c {
                    for (dst,k) in others.0.iter_mut().zip(keys){*dst|=k;}
                    stick::strongest(&mut others.1,axes);
                }
                for (bit,btn) in [(5,17),(6,16),(7,19),(8,18)] {
                    if (self.button)(p,btn){self.extra_buttons|=1<<bit;}
                }
                if vendor==0x054c && (self.button)(p,15){self.extra_buttons|=1<<9;}
                if (vendor==0x045e || matches!((self.real_type)(p),2|3)) && (self.button)(p,15){
                    self.extra_buttons|=1<<12;
                }
                if let Some(count) = dev.physical_fingers {
                    touch.consider(sdl_touch(
                        p,
                        count,
                        self.finger,
                        (self.button)(p, TOUCH_BUTTON),
                    ));
                }
                true
            });
            // A stale SDL slot must not make the next requested model look
            // connected. Check live handles even when enumeration failed.
            if let Some((_, p, _)) = self.display_only
                && !(self.connected)(p)
            {
                (self.close)(p);
                self.display_only = None;
            }
            if self.display_only.is_none() || rescan {
                self.display_model = self.display_only.and_then(|(_, p, _)| {
                    let serial = (self.serial)(p);
                    let text=if serial.is_null(){""}else{CStr::from_ptr(serial).to_str().ok()?};
                    preview::endpoint_model(self.display_only?.2,text,(self.product)(p))
                });
            }
            let active = (!w.get_game_mode() && w.get_running()
                && !w.get_stopping() && !w.get_paused())
                .then(|| crate::ps::active(w.get_mode()));
            let valid = |m:&i32|active.is_none_or(|id| *m==id+1);
            let observed = self.output.model().filter(valid).or(self.display_model.filter(valid));
            let virtual_model = self.relay_model.poll(active, sent.or(observed));
            if w.get_virtual_readback() != observed.is_some() {
                w.set_virtual_readback(observed.is_some());
            }
            if w.get_virtual_model() != virtual_model {
                w.set_virtual_model(virtual_model);
            }
            crate::ui_watch::mark(crate::ui_watch::Phase::Inventory);
            let inventory = rescan.then(crate::physical::filtered);
            if let Some(inventory) = inventory.as_ref() {
                crate::ps::observe(inventory);
                self.direct.scan(inventory);
                self.rumble_target = if enumerated && !crate::hid::mapped::motor_route() {
                    RumbleTarget::discover(&self.devices, inventory, |dev| {
                        let path = (self.path)(dev.handle);
                        let path = if path.is_null() { "" } else { CStr::from_ptr(path).to_str().ok()? };
                        RumbleTarget::sdl_only_path(path, dev.verified_slot, || {
                            crate::hid::windows_release_candidates(0x3f).is_some_and(|v| v.is_empty())
                        })
                    })
                } else {
                    None
                };
            }
            let sample = self.raw.read(Some(&mut self.physical_reports));
            self.raw_present=sample.is_some();
            // GameInput can expose only the latest reading. Pump the local
            // StudioPads event queue between paints, on the same UI thread.
            // No extra polling for raw-only sessions or a hidden editor.
            let fast=crate::signal_row::visible(w) && !w.get_stopping() && !w.get_paused() &&
                ((!source_bridge && !self.raw_present && self.devices.iter().any(|d|d.physical))
                 || (w.get_game_mode() && !self.devices.is_empty())
                 || (sent.is_none() && self.display_only.is_some()));
            if fast!=self.pump.running(){
                if fast {
                    let update=self.update;
                    self.pump.start(slint::TimerMode::Repeated,Duration::from_millis(4),move || update());
                }else {self.pump.stop();}
            }
            if let Some(raw) = sample {
                if source_bridge {self.extra_buttons=raw.preview_buttons;}
                else {self.extra_buttons |= raw.preview_buttons;}
                down = raw.buttons;
                travel = raw.sticks;
                if !source_bridge {
                    for (dst,k) in down.iter_mut().zip(others.0){*dst|=k;}
                    stick::strongest(&mut travel,others.1);
                    if others.0.iter().any(|b|*b) || others.1!=[0;4] {
                        self.physical_reports.clear();
                    }
                }
                gyro_available |= raw.gyro;
                // Do not double-count the same fingers via both SDL and HID.
                // A full HID report also authoritatively clears a stale SDL touch.
                if let Some(frame) = raw.touch {
                    touch = frame;
                } else if raw.buttons[17] && !touch.click {
                    touch = Touch {
                        click: true,
                        ..Touch::default()
                    };
                }
            }
            let (gordon_count, gordon) = if source_bridge {
                (0, None)
            } else {
                crate::hid::gordon::snapshot(true)
            };
            let gordon_changed = self.gordon_count != gordon_count;
            self.gordon_count = gordon_count;
            if let Some(sc) = gordon {
                gyro_available |= sc.gyro;
                for (dst, key) in down.iter_mut().zip(sc.keys) { *dst |= key; }
                stick::strongest(&mut travel, sc.axes);
                self.extra_buttons |= sc.extra;
                touch.consider(sc.touch);
            }
            down[17] = touch.click;
            let mut held = shift_buttons(&down, touch.halves(), self.extra_buttons);
            if let Some(sc) = gordon {
                // Two independent mechanical clicks, even with both pads touched.
                held = (held & !(3 << 20)) | (i32::from(sc.clicks[0]) << 20)
                    | (i32::from(sc.clicks[1]) << 21);
            }
            if w.get_shift_held() != held {
                w.set_shift_held(held);
            }
            if touch != self.touch || self.ticks == 1 {
                display_touch(w, touch);
                self.touch = touch;
            }
            let mut source = PreviewSource::current(&self.devices, sample.is_some());
            if source == PreviewSource::RawPs4 && sample.is_some_and(|s| s.model == Sony::Ps5) {
                source = PreviewSource::RawPs5;
            }
            if rescan || gordon_changed || self.preview_source != Some(source) {
                let name = self.devices.iter().find(|d| d.physical).and_then(|dev| {
                    let s = (self.name)(dev.handle);
                    (!s.is_null()).then(|| CStr::from_ptr(s).to_string_lossy())
                });
                let inventory = inventory.unwrap_or_else(crate::physical::filtered);
                let prearmed_standby = crate::hid::mapped::source_bridge()
                    && !crate::hid::winusb::physical_connected();
                let (count, model, label) = if prearmed_standby {
                    (0usize, String::new(), "预备屏蔽 · 等待手柄插入".to_string())
                } else if crate::hid::mapped::source_bridge()
                    && crate::hid::winusb::physical_connected()
                {
                    let hw = crate::hid::winusb::physical_label().unwrap_or("实体手柄");
                    let tag = if crate::hid::switcher::is_hidhide_only() {
                        "HidHide"
                    } else {
                        "WinUSB"
                    };
                    (1usize, hw.to_string(), format!("1  ·  {hw} ({tag})"))
                } else {
                    let (mut count, mut model) = physical_details(&inventory, source, name.as_deref());
                    if gordon_count > 0 {
                        count = (inventory.len() + gordon_count).max(count);
                        model = if count == 1 { crate::hid::gordon::NAME.to_owned() }
                            else { format!("{count} 个实体手柄") };
                    }
                    let label = if source == PreviewSource::RawPs4 && crate::hid::winusb::live() {
                        "1  ·  DualShock 4 (WinUSB)".to_string()
                    } else if count == 0 {
                        source.label(None)
                    } else {
                        format!("{count}  ·  {model}")
                    };
                    (count, model, label)
                };
                if w.get_device().as_str() != label {
                    w.set_device(label.into());
                }
                if w.get_physical_count() != count as i32 {
                    w.set_physical_count(count as i32);
                }
                if w.get_physical_model().as_str() != model {
                    w.set_physical_model(model.into());
                }
                self.preview_source = Some(source);
            }
            if w.get_paused_input() >= 0 && (w.get_game_mode() ||
                (!crate::hid::winusb::input_stopped() && w.get_running() && detected_controller(w).is_some())) {
                w.set_paused_input(-1);
            }
            if w.get_gyro_available() != gyro_available {
                w.set_gyro_available(gyro_available);
            }
            display_axes(w, travel);
            crate::detection::preview(travel,triggers);
            if self.old != down || self.ticks == 1 {
                if self.ticks > 1 && w.get_page() == 0 && !w.get_timeline() && !w.get_modal() {
                    for i in 0..stick::COUNT {
                        if down[i] != self.old[i] {
                            w.invoke_follow(NAMES[i].into(), down[i]);
                        }
                    }
                }
                self.old = down;
                crate::ui::update_rows(w.get_pressed(), &down, |rows| w.set_pressed(rows));
            }
        }
    }
}
impl Drop for Pads {
    fn drop(&mut self) {
        self.pump.stop();
        self.triggers([0; 32]);
        unsafe {
            if let Some((_, p, _)) = self.display_only.take() {
                (self.close)(p)
            }
            for dev in self.devices.drain(..) {
                (self.close)(dev.handle)
            }
            (self.quit)(0x2000)
        }
    }
}
// Bits 0..16 match the physical button indices. Keep touch and click separate.
pub(crate) fn shift_bit(name: &str) -> i32 {
    let bit = match name {
        "左触控板触摸" => 17,
        "右触控板触摸" => 18,
        "中触控板触摸" => 19,
        "左触控板" => 20,
        "触控板" | "右触控板" => 21,
        "中触控板" => 22,
        "左背键" => 23,
        "右背键" => 24,
        "左扳机软拉" => 15,
        "右扳机软拉" => 16,
        _ => match NAMES[..17].iter().position(|&n| n == name) {
            Some(i) => i,
            None => return 0,
        },
    };
    1 << bit
}

fn shift_buttons(keys: &[bool], [left, right]: [bool; 2], extra: u32) -> i32 {
    let mut mask = 0;
    for (i, &down) in keys[..17].iter().enumerate() {
        if down { mask |= 1 << i; }
    }
    let click = keys[17];
    for (i, down) in [left, right, left || right, left && click, right && click, click,
        extra & 0xa0 != 0, extra & 0x140 != 0].into_iter().enumerate() {
        if down { mask |= 1 << (17 + i); }
    }
    mask
}

#[test]
fn shift_preview_separates_touch_from_click_and_release() {
    let mut keys = [false; stick::COUNT];
    keys[8] = true;
    let mask = shift_bit("右触控板触摸");
    assert_eq!(mask & shift_buttons(&keys, [false, false], 0), 0);
    let held = shift_buttons(&keys, [false, true], 0);
    assert_ne!(mask & held, 0);
    assert_eq!((shift_bit("触控板") | shift_bit("左触控板触摸")) & held, 0);
    keys[17] = true;
    assert_ne!(shift_bit("触控板") & shift_buttons(&keys, [false, true], 0), 0);
    assert_eq!(mask & shift_buttons(&keys, [false, false], 0), 0);
}

pub const NAMES: [&str; stick::COUNT] = [
    "下方键",
    "右方键",
    "左方键",
    "上方键",
    "返回",
    "主键",
    "菜单",
    "左摇杆按下",
    "右摇杆按下",
    "左肩键",
    "右肩键",
    "方向上",
    "方向下",
    "方向左",
    "方向右",
    "左扳机",
    "右扳机",
    "触控板",
    stick::DIRECTIONS[0],
    stick::DIRECTIONS[1],
    stick::DIRECTIONS[2],
    stick::DIRECTIONS[3],
    stick::DIRECTIONS[4],
    stick::DIRECTIONS[5],
    stick::DIRECTIONS[6],
    stick::DIRECTIONS[7],
];
fn is_gih_source(path: &str, serial: &str) -> bool {
    let matches = |s: &str| {
        let norm = s.to_ascii_lowercase().replace([':', '-'], "");
        norm.contains("c1ea054cd4a1")
            || norm.contains("a1d44c05eac1")
            || norm.contains("gihsrcds4")
    };
    matches(path) || matches(serial)
}

fn is_virtual_bus_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    preview::steam_pipe(path)
        || lower.contains("usbip")
        || lower.contains("viiper")
        || lower.contains("root\\system")
        || lower.contains("root#system")
        || lower.contains("steamxbox")
}

fn studio_model(serial: &str) -> Option<i32> {
    if let Some(ps_id) = crate::ps::model_from_serial(serial) {
        return Some(ps_id);
    }
    let clean = serial.trim().to_ascii_lowercase().replace([':', '-'], "");
    if clean
        .strip_prefix("1111020bf619a50")
        .or_else(|| clean.strip_prefix("020bf619a50"))
        .is_some_and(|v| v.len() == 1 && v.as_bytes()[0].is_ascii_hexdigit())
    {
        return Some(2);
    }
    match serial.trim().to_ascii_lowercase().as_str() {
        "viiperns2pro" => Some(3),
        // VIIPER may assign 01..0F while an older NS device is detaching.
        s if s
            .strip_prefix("viiper-ns2pro-0")
            .is_some_and(|v| v.len() == 1 && v.as_bytes()[0].is_ascii_hexdigit()) =>
        {
            Some(3)
        }
        "viiperns1pro01" | "viiperns1pro" => Some(6),
        s if s
            .strip_prefix("viiper-ns1pro-0")
            .is_some_and(|v| v.len() == 1 && v.as_bytes()[0].is_ascii_hexdigit()) =>
        {
            Some(6)
        }
        "296013f" | "45e-28e-9e782ab" => Some(1),
        _ => None,
    }
}

fn studio_mode(serial: &str) -> Option<i32> {
    studio_model(serial).map(|v| match v {
        1 => 0,
        3 | 6 => 2,
        _ => 1,
    })
}

#[test]
fn controller_serial_selects_actual_ps_model_independent_of_layout() {
    for (serial, id) in [
        ("1111020bf619a500", 2),
        ("1111020bf619a501", 2),
        ("1111020BF619A50F", 2),
        ("A5:FA:9C:CF:92:00", 4),
        ("A5:FA:9C:CF:92:01", 4),
        ("E55701GTD1190A500", 4),
        ("00-92-CF-9C-FE-A5", 5),
        ("01-92-CF-9C-FE-A5", 5),
        ("E55E01GTD1190A500", 5),
        ("E55E01GTD1190A50F", 5),
    ] {
        assert_eq!(studio_mode(serial), Some(1));
        assert_eq!(studio_model(serial), Some(id));
    }
    assert_eq!(studio_model("Wireless Controller"), None);
}

// True transfers the handle out of physical input. During a rapid change the
// previous controller may still be connected; prefer the requested output.
fn route_output(
    slot: &mut Option<(u32, Pad, i32)>,
    device: &OpenPad,
    origin: Origin,
    serial: &str,
    mode: i32,
    close: impl FnOnce(Pad),
) -> bool {
    let kind = match studio_mode(serial) {
        Some(kind) => kind,
        None => match origin {
            Origin::UsbIp(0) if serial.trim().is_empty() => 0,
            Origin::UsbIp(2) if preview::switch_descriptor(serial) => 2,
            _ => return false,
        },
    };
    if origin == Origin::Physical || matches!(origin, Origin::UsbIp(model) if model != kind) {
        return false;
    }
    if let Some((_, old, previous)) = *slot {
        if kind != mode || previous == mode {
            close(device.handle);
            return true;
        }
        close(old);
    }
    *slot = Some((device.id, device.handle, kind));
    true
}

#[test]
fn sdl_touch_ignores_failed_or_released_contacts_and_does_not_infer_clicks() {
    unsafe extern "C" fn read(
        _: Pad,
        _: i32,
        index: i32,
        down: *mut bool,
        x: *mut f32,
        y: *mut f32,
        _: *mut f32,
    ) -> bool {
        unsafe {
            *down = true;
            *x = if index == 0 { 0.125 } else { 0.875 };
            *y = 0.75;
        }
        index == 1
    }
    let p = std::ptr::null_mut();
    let tap = sdl_touch(p, 2, read, false);
    assert_eq!(tap.fingers, [Some((0.875, 0.75)), None]);
    assert!(!tap.click);
    let click = sdl_touch(p, 0, read, true);
    assert_eq!(click.halves(), [false, false]);
    assert!(click.click);
    let released = sdl_touch(p, 1, read, false);
    assert_eq!(released, Touch::default());
}

#[test]
fn fresh_hid_is_online_without_sdl_until_the_last_sample_expires() {
    let statuses = [false, true, true, false, true].map(|fresh| PreviewSource::current(&[], fresh));
    assert_eq!(
        statuses,
        [
            PreviewSource::Waiting,
            PreviewSource::RawPs4,
            PreviewSource::RawPs4,
            PreviewSource::Waiting,
            PreviewSource::RawPs4,
        ]
    );
    assert_eq!(statuses[0].label(None), "0  ·  等待手柄连接");
    assert_eq!(statuses[1].label(None), "1  ·  PS4 Controller (HID)");
}

#[test]
fn sdl_preview_does_not_double_count_hid_or_lose_an_unnamed_pad() {
    let mut pads = [10, 11].map(|id| OpenPad {
        id,
        handle: std::ptr::null_mut(),
        physical: true,
        verified_slot:false,opened:Instant::now(),waiting_scan:false,
        physical_gyro: false,
        physical_fingers: None,
    });
    let one = PreviewSource::current(&pads[..1], true);
    assert_eq!(one, PreviewSource::current(&pads[..1], false));
    assert_eq!(one.label(Some("PS4 Controller")), "1  ·  PS4 Controller");
    assert_eq!(one.label(None), "1  ·  游戏手柄");
    assert_eq!(one.label(Some("  ")), "1  ·  游戏手柄");
    assert_eq!(
        PreviewSource::current(&pads, true).label(Some("PS4 Controller")),
        "2  ·  PS4 Controller"
    );
    assert_ne!(one, PreviewSource::current(&pads[1..], true));
    assert_ne!(one, PreviewSource::current(&[], true));
    assert_ne!(one, PreviewSource::current(&[], false));
    pads[1].physical = false;
    assert_eq!(one, PreviewSource::current(&pads, false));
    pads[0].physical = false;
    assert_eq!(PreviewSource::current(&pads, false), PreviewSource::Waiting);
    assert_eq!(PreviewSource::current(&pads, true), PreviewSource::RawPs4);
}

#[test]
fn rumble_requires_one_sdl_pad_and_one_matching_physical_hid_interface() {
    let dev = |id, physical| OpenPad {
        id,
        physical,
        handle: std::ptr::null_mut(),
        verified_slot:false,opened:Instant::now(),waiting_scan:false,
        physical_gyro: false,
        physical_fingers: None,
    };
    let one = vec![("HID-A".to_owned(), "path-a".to_owned())];
    let pads = [dev(8, false), dev(9, true)];
    let no_sdl = |_: &OpenPad| None;
    assert!(RumbleTarget::discover(&[], &one, no_sdl).is_none());
    assert!(RumbleTarget::discover(&pads[..1], &one, no_sdl).is_none());
    assert!(RumbleTarget::discover(&[dev(0, true)], &one, no_sdl).is_none());
    assert!(RumbleTarget::discover(&[dev(1, true), dev(2, true)], &one, no_sdl).is_none());
    assert!(RumbleTarget::discover(&pads, &[], no_sdl).is_none());
    let mut two = one.clone();
    two.push(("HID-B".to_owned(), "path-b".to_owned()));
    assert!(RumbleTarget::discover(&pads, &two, |_| panic!("ambiguous inventory")).is_none());

    let target = RumbleTarget::discover(&pads, &one, no_sdl).unwrap();
    assert!(target.matches(9, "PATH-A", "physical", false));
    assert!(!target.matches(9, "path-b", "physical", true));
    assert!(!target.matches(10, "path-a", "physical", false)); // unplug/reconnect at same path
    assert!(!target.matches(8, "path-a", "", false));
    for path in ["", "XInput#1", &"A".repeat(64)] {
        assert!(target.matches(9, path, "", true));
        assert!(!target.matches(9, path, "", false));
        assert!(!target.matches(10, path, "", true));
        assert!(!target.matches(9, path, "296013F", true));
    }
    for serial in ["VIIPER-NS2PRO-00", "02-0B-F6-19-A5-00", "296013F"] {
        assert!(!target.matches(9, "path-a", serial, false));
    }

    // An anonymous SDL-only connection needs independent topology evidence.
    // It loses authorization as soon as the slot or SDL instance changes.
    let anonymous = |verified| RumbleTarget::discover(&pads, &[], |_| {
        RumbleTarget::sdl_only_path("XInput#1", verified, || panic!())
    });
    assert!(anonymous(false).is_none());
    let slot = anonymous(true).unwrap();
    assert!(!slot.hid);
    assert!(slot.matches(9, "XInput#1", "", true));
    assert!(!slot.matches(9, "XInput#1", "", false));
    assert!(!slot.matches(9, "XInput#2", "", true));
    assert!(!slot.matches(10, "XInput#1", "", true));
    assert!(!slot.matches(9, "XInput#1", "296013F", true));
    assert!(RumbleTarget::sdl_only_path(r"\\?\HID#VID_045E&PID_028E#PAD#{GUID}", true, || true).is_none());
    assert!(RumbleTarget::sdl_only_path(r"\\?\XBOXGIP#PAD#{GUID}", false, || false).is_none());
}

#[test]
fn only_a_rejected_direct_pulse_on_the_same_attachment_can_retry_via_sdl() {
    let pulse = (1u64 << 63) | 8;
    let retry = DirectRetry { pulse, epoch: 56, sdl_id: 9 };
    assert!(retry.allowed(pulse, Some(56), Some(false), false));
    assert!(!retry.allowed(pulse + 1, Some(56), Some(false), false));
    assert!(!retry.allowed(pulse, Some(57), Some(false), false));
    assert!(!retry.allowed(pulse, None, Some(false), false));
    assert!(!retry.allowed(pulse, Some(56), Some(false), true));
    assert!(!retry.allowed(pulse, Some(56), Some(true), false));
    assert!(!retry.allowed(pulse, Some(56), None, false));
    let mapped = DirectRetry { pulse: 8, ..retry };
    assert!(!mapped.allowed(8, Some(56), Some(false), false));
}

#[test]
fn direct_rumble_session_ignores_sdl_renumbering_and_disappearance() {
    for id in [Some(7), None, Some(11)] {
        assert_eq!(unshielded_rumble_session(Some(32), || id), Some((0, false, 32)));
        assert_eq!(unshielded_rumble_session(None, || id), id.map(|n| (n, false, 0)));
    }
    assert_eq!(unshielded_rumble_session(None, || Some(0)), None);
}

#[test]
fn rumble_preserves_motor_order_and_cannot_request_an_indefinite_effect() {
    assert_eq!(rumble_pulse(16, 42, 75), (16, 42, 75));
    assert_eq!(rumble_pulse(u16::MAX, 0, u32::MAX), (u16::MAX, 0, 250));
    assert_eq!(rumble_pulse(0, 45, 0), (0, 0, 0));
    assert_eq!(rumble_pulse(0, 0, 250), (0, 0, 0));
}

#[test]
fn studio_serial() {
    let studio_device = |id: &str| studio_mode(id).is_some();
    assert_eq!(studio_mode("45E-28E-9E782AB"), Some(0));
    assert_eq!(studio_mode("VIIPERNS2PRO"), Some(2));
    assert_eq!(studio_mode("VIIPER-NS2PRO-00"), Some(2));
    assert_eq!(studio_mode("VIIPER-NS2PRO-0F"), Some(2));
    assert_eq!(studio_mode("VIIPER-NS2PRO-10"), None);
    assert_eq!(studio_mode("VIIPER-NS2PRO-"), None);
    assert_eq!(studio_mode("02-0B-F6-19-A5-00"), Some(1));
    assert_eq!(studio_mode("02-0B-F6-19-A5-01"), Some(1));
    assert_eq!(studio_mode("02-0B-F6-19-A5-0F"), Some(1));
    assert_eq!(studio_mode("02-0B-F6-19-A5-10"), None);
    assert_eq!(studio_mode("020BF619A500"), Some(1));
    assert_eq!(studio_mode("020BF619A501"), Some(1));
    assert!(studio_device("VIIPERNS2PRO"));
    assert!(studio_device("1111020BF619A500"));
    assert!(studio_device("1111020BF619A501"));
    assert!(!studio_device("1111020BF619A510"));
    assert!(studio_device("296013F"));
    assert!(!studio_device(""));
    assert!(!studio_device("02abcdef0000"))
}

#[test]
fn delayed_serial_moves_open_handle_to_output_and_switches_without_waiting_for_unplug() {
    let pad = |id| OpenPad {
        id,
        handle: std::ptr::without_provenance_mut(id as usize),
        physical: false,
        verified_slot:false,opened:Instant::now(),waiting_scan:false,
        physical_gyro: false,
        physical_fingers: None,
    };
    let mut slot = None;
    let mut closed = vec![];
    let mut close = |p: Pad| closed.push(p.addr());
    assert!(!route_output(
        &mut slot,
        &pad(1),
        Origin::Unknown,
        "",
        1,
        &mut close
    ));
    assert!(!route_output(
        &mut slot,
        &pad(1),
        Origin::Physical,
        "020bf619a500",
        1,
        &mut close
    ));
    assert!(!route_output(
        &mut slot,
        &pad(1),
        Origin::UsbIp(0),
        "020bf619a500",
        1,
        &mut close
    ));
    assert!(slot.is_none());
    assert!(route_output(
        &mut slot,
        &pad(1),
        Origin::UsbIp(1),
        "02-0B-F6-19-A5-00",
        1,
        &mut close
    ));
    assert_eq!(slot, Some((1, pad(1).handle, 1)));
    assert!(!route_output(
        &mut slot,
        &pad(2),
        Origin::Physical,
        "normal",
        2,
        &mut close
    ));
    assert!(route_output(
        &mut slot,
        &pad(3),
        Origin::UsbIp(2),
        "VIIPER-NS2PRO-00",
        2,
        &mut close
    ));
    assert!(route_output(
        &mut slot,
        &pad(4),
        Origin::Unknown,
        "296013F",
        2,
        &mut close
    ));
    assert_eq!(slot, Some((3, pad(3).handle, 2)));
    assert_eq!(closed, vec![1, 4]);
    // USB/IP XInput Xbox 360 interfaces without a serial string still route to mode 0.
    assert!(route_output(
        &mut slot,
        &pad(5),
        Origin::UsbIp(0),
        "",
        0,
        |p: Pad| closed.push(p.addr()),
    ));
    assert_eq!(slot, Some((5, pad(5).handle, 0)));
    assert_eq!(closed, vec![1, 4, 3]);
}

#[test]
fn gyro_requires_sensor_and_verified_device() {
    for sensor in [2, 4, 6] {
        assert!(supports_gyro(|kind| kind == sensor, || true));
        assert!(!supports_gyro(|kind| kind == sensor, || false));
    }
    assert!(!supports_gyro(
        |kind| matches!(kind, 1 | 3 | 5),
        || { panic!("accelerometer alone must not prompt physical device I/O") }
    ));
}

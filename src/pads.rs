use crate::{
    hid::{Origin, Sony, Touch},
    stick,
    ui::Studio,
};
use slint::ModelRc;
use std::ffi::{CStr, c_char, c_void};
type Pad = *mut c_void;
type HasSensor = unsafe extern "C" fn(Pad, i32) -> bool;
type ReadFinger =
    unsafe extern "C" fn(Pad, i32, i32, *mut bool, *mut f32, *mut f32, *mut f32) -> bool;
const TOUCH_BUTTON: i32 = 20;

struct OpenPad {
    id: u32,
    handle: Pad,
    physical: bool,
    physical_gyro: bool,
    // None for unverified devices. A simple Bluetooth report can still
    // carry the physical click even when SDL exposes no touch contacts.
    physical_fingers: Option<i32>,
}

// A feedback destination is an SDL connection, never a player index, name,
// VID/PID or merged preview. The OS inventory also counts HID-only controllers
// which may not be visible in SDL when Steam is running.
struct RumbleTarget {
    id: u32,
    path: String,
}

impl RumbleTarget {
    fn discover(
        devices: &[OpenPad],
        inventory: impl FnOnce() -> Vec<(String, String)>,
    ) -> Option<Self> {
        let mut physical = devices.iter().filter(|d| d.physical);
        let dev = physical.next()?;
        if dev.id == 0 || physical.next().is_some() {
            return None;
        }
        let mut pads = inventory().into_iter();
        let (_, path) = pads.next()?;
        (pads.next().is_none() && !path.is_empty()).then_some(Self { id: dev.id, path })
    }

    fn matches(&self, id: u32, path: &str, serial: &str) -> bool {
        self.id == id && self.path.eq_ignore_ascii_case(path) && studio_mode(serial).is_none()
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
    connected: unsafe extern "C" fn(Pad) -> bool,
    instance: unsafe extern "C" fn(Pad) -> u32,
    is_virtual: unsafe extern "C" fn(u32) -> bool,
    wired: Option<String>,
    pulse: Option<std::sync::mpsc::Sender<()>>,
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
    name: unsafe extern "C" fn(Pad) -> *const c_char,
    free: unsafe extern "C" fn(Pad),
    quit: unsafe extern "C" fn(u32),
    devices: Vec<OpenPad>,
    display_only: Option<(u32, Pad, i32)>,
    raw: crate::hid::Preview,
    output: crate::hid::OutputPreview,
    preview_source: Option<PreviewSource>,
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
                connected: sym!("GamepadConnected"),
                instance: sym!("GetGamepadID"),
                is_virtual: sym!("IsJoystickVirtual"),
                wired: None,
                pulse: None,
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
                free: sym!("free"),
                quit: sym!("QuitSubSystem"),
                devices: vec![],
                display_only: None,
                raw: Default::default(),
                output: Default::default(),
                preview_source: None,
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
        let dev = self
            .devices
            .iter()
            .find(|d| d.physical && d.id == target.id)?;
        let p = dev.handle;
        unsafe {
            if !(self.connected)(p) || (self.is_virtual)(dev.id) {
                return None;
            }
            let serial = (self.serial)(p);
            let serial = if serial.is_null() {
                ""
            } else {
                CStr::from_ptr(serial).to_str().ok()?
            };
            let path = (self.path)(p);
            if path.is_null() {
                return None;
            }
            target
                .matches(
                    (self.instance)(p),
                    CStr::from_ptr(path).to_str().ok()?,
                    serial,
                )
                .then_some(dev)
        }
    }

    // Steam can expose the physical DS4 through HID but only virtual slots through SDL.
    // Only touch the two motor bytes of a verified Sony USB device. Never use a Bluetooth report here.
    pub(crate) fn wired_pulse(&mut self, left: u16, right: u16, ms: u32) -> Result<(), String> {
        use std::{io::Write, os::windows::fs::OpenOptionsExt};
        let path = self.wired.as_deref().ok_or("没有可用的实体手柄振动通道")?;
        let (l, r, ms) = rumble_pulse(left, right, ms);
        if ms == 0 {
            self.pulse.take();
            return Ok(());
        }
        if !crate::hid::wired_ds4(path) {
            return Err("实体手柄连接已变化".into());
        }
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .share_mode(3)
            .open(path)
            .map_err(|e| format!("无法打开实体 PS4 振动通道 · {e}"))?;
        let mut report = [0u8; 32];
        report[..6].copy_from_slice(&[5, 1, 0, 0, (r >> 8) as u8, (l >> 8) as u8]);
        let (tx, rx) = std::sync::mpsc::channel();
        file.write_all(&report)
            .map_err(|e| format!("实体 PS4 振动写入失败 · {e}"))?;
        if let Some(old) = self.pulse.take() {
            let _ = old.send(());
        }
        self.pulse = Some(tx);
        std::thread::spawn(move || {
            if rx
                .recv_timeout(std::time::Duration::from_millis(ms as u64))
                .is_err()
            {
                report[4..6].fill(0);
                let _ = file.write_all(&report);
            }
        });
        Ok(())
    }

    pub fn triggers(&mut self, frame: [u8; 32]) -> bool {
        let Some(dev) = self.rumble_pad() else {
            return true;
        };
        if !self
            .rumble_target
            .as_ref()
            .is_some_and(|t| crate::hid::ps5_path(&t.path))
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
    pub fn rumble_id(&self) -> Option<u32> {
        self.rumble_pad()
            .map(|dev| dev.id)
            .or_else(|| self.wired.as_ref().map(|_| 0))
    }

    pub fn rumble_physical(&mut self, left: u16, right: u16, ms: u32) -> Result<(), String> {
        let Some(dev) = self.rumble_pad() else {
            return self.wired_pulse(left, right, ms);
        };
        let (left, right, ms) = rumble_pulse(left, right, ms);
        // The normal 16 ms poll calls SDL_UpdateGamepads, including expiration
        // of a pulse if the relay goes silent. Never retry on another handle.
        if unsafe { (self.rumble)(dev.handle, left, right, ms) } {
            Ok(())
        } else {
            self.wired_pulse(left, right, ms)
        }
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
            "SDL devices={} verified physical={verified} raw PS4 fresh={raw}/50 directions seen={active:?} gyro_available={} gyro_sensor_api={} output_monitor={:?} rumble_target={}",
            self.devices.iter().filter(|d| d.physical).count(),
            w.get_gyro_available(),
            self.has_sensor.is_some(),
            (0..3)
                .find(|&mode| self.output_preview(mode).is_some())
                .map(|mode| ["Xbox", "PS", "NS"][mode as usize]),
            self.rumble_id().is_some()
        )
    }
    // Virtual output is never passed to the physical preview or action-set tracking.
    pub fn output_preview(&self, mode: i32) -> Option<(u32, [bool; 18], [f32; 4])> {
        if mode == 1
            && let Some(frame) = self.output.state()
        {
            return Some(frame);
        }
        let (id, p, kind) = self.display_only?;
        if kind != mode {
            return None;
        }
        unsafe {
            if !(self.connected)(p) {
                return None;
            }
            let mut keys = [false; 18];
            for (i, k) in keys[..15].iter_mut().enumerate() {
                *k = (self.button)(p, i as i32);
            }
            keys[15] = (self.axis)(p, 4) > 8000;
            keys[16] = (self.axis)(p, 5) > 8000;
            keys[17] = (self.button)(p, TOUCH_BUTTON);
            Some((
                id,
                keys,
                stick::positions(std::array::from_fn(|i| (self.axis)(p, i as i32))),
            ))
        }
    }
    pub fn poll(&mut self, w: &Studio) {
        unsafe {
            (self.update)();
            if self.ticks % 96 == 0 {
                self.raw.scan()
            }
            let rescan = self.ticks % 45 == 0;
            let mut enumerated = false;
            self.output
                .poll(w.get_output_active() && w.get_mode() == 1, rescan);
            if rescan {
                let mut n = 0;
                let ptr = (self.get)(&mut n);
                if !ptr.is_null() {
                    enumerated = true;
                    let ids = std::slice::from_raw_parts(ptr, n.max(0) as usize);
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
                            let p = (self.open)(id);
                            if !p.is_null() {
                                self.devices.push(OpenPad {
                                    id,
                                    handle: p,
                                    physical: false,
                                    physical_gyro: false,
                                    physical_fingers: None,
                                });
                            }
                        }
                    }
                    (self.free)(ptr.cast());
                }
            }
            self.ticks = self.ticks.wrapping_add(1);
            let mut down = [false; stick::COUNT];
            let mut travel = [0; 4];
            let mut gyro_available = false;
            let mut touch = Touch::default();
            // Do not keep a disconnected handle in the label or preview while
            // waiting for the next SDL enumeration (which can itself fail).
            self.devices.retain_mut(|dev| {
                let p = dev.handle;
                if !(self.connected)(p) {
                    (self.close)(p);
                    return false;
                }
                // The serial can arrive after SDL_OpenGamepad. Recheck existing
                // handles before reading any input on every enumeration.
                if rescan {
                    let path = (self.path)(p);
                    let origin = if path.is_null() {
                        Origin::Unknown
                    } else {
                        CStr::from_ptr(path)
                            .to_str()
                            .map_or(Origin::Unknown, crate::hid::preview_origin)
                    };
                    dev.physical = origin == Origin::Physical;
                    let serial = (self.serial)(p);
                    let serial = if serial.is_null() {
                        ""
                    } else {
                        CStr::from_ptr(serial).to_str().unwrap_or_default()
                    };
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
                gyro_available |= dev.physical_gyro;
                for i in 0..15 {
                    down[i] |= (self.button)(p, i as i32)
                }
                let axes = std::array::from_fn(|axis| (self.axis)(p, axis as i32));
                stick::strongest(&mut travel, axes);
                stick::preview(axes, &self.old, &mut down);
                down[15] |= (self.axis)(p, 4) > 8000;
                down[16] |= (self.axis)(p, 5) > 8000;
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
            if rescan {
                let inventory = crate::hid::pads();
                crate::ps::observe(&inventory);
                let wired = match inventory.as_slice() {
                    [(_, path)] if crate::hid::wired_ds4(path) => Some(path.clone()),
                    _ => None,
                };
                if wired != self.wired {
                    self.pulse.take();
                    self.wired = wired;
                }
                self.rumble_target = if enumerated {
                    RumbleTarget::discover(&self.devices, || inventory)
                } else {
                    None
                };
            }
            let sample = self.raw.state();
            if let Some(raw) = sample {
                down = raw.buttons;
                travel = raw.sticks;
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
            down[17] = touch.click;
            if touch != self.touch || self.ticks == 1 {
                display_touch(w, touch);
                self.touch = touch;
            }
            let mut source = PreviewSource::current(&self.devices, sample.is_some());
            if source == PreviewSource::RawPs4 && sample.is_some_and(|s| s.model == Sony::Ps5) {
                source = PreviewSource::RawPs5;
            }
            if rescan || self.preview_source != Some(source) {
                let name = self.devices.iter().find(|d| d.physical).and_then(|dev| {
                    let s = (self.name)(dev.handle);
                    (!s.is_null()).then(|| CStr::from_ptr(s).to_string_lossy())
                });
                let label = source.label(name.as_deref());
                if w.get_device().as_str() != label {
                    w.set_device(label.into());
                }
                self.preview_source = Some(source);
            }
            if w.get_gyro_available() != gyro_available {
                w.set_gyro_available(gyro_available);
            }
            display_axes(w, travel);
            if self.old != down || self.ticks == 1 {
                if self.ticks > 1 && w.get_page() == 0 && !w.get_timeline() && !w.get_modal() {
                    for i in 0..stick::COUNT {
                        if down[i] != self.old[i] {
                            w.invoke_follow(NAMES[i].into(), down[i]);
                        }
                    }
                }
                self.old = down;
                w.set_pressed(ModelRc::from(down.as_slice()));
            }
        }
    }
}
impl Drop for Pads {
    fn drop(&mut self) {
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
fn studio_mode(serial: &str) -> Option<i32> {
    if crate::ps::serial(serial) {
        return Some(1);
    }
    match serial.trim().to_ascii_lowercase().as_str() {
        // SDL's wired DS4 feature report uses hyphen-separated bytes.
        "020bf619a500" | "02-0b-f6-19-a5-00" | "1111020bf619a500" => Some(1),
        "viiperns2pro" => Some(2),
        // VIIPER may assign 01..0F while an older NS device is detaching.
        s if s
            .strip_prefix("viiper-ns2pro-0")
            .is_some_and(|v| v.len() == 1 && v.as_bytes()[0].is_ascii_hexdigit()) =>
        {
            Some(2)
        }
        "296013f" | "45e-28e-9e782ab" => Some(0),
        _ => None,
    }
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
    let Some(kind) = studio_mode(serial) else {
        return false;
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
        physical_gyro: false,
        physical_fingers: None,
    };
    let one = || vec![("HID-A".to_owned(), "path-a".to_owned())];
    let pads = [dev(8, false), dev(9, true)];
    assert!(RumbleTarget::discover(&[], one).is_none());
    assert!(RumbleTarget::discover(&pads[..1], one).is_none());
    assert!(RumbleTarget::discover(&[dev(0, true)], one).is_none());
    assert!(RumbleTarget::discover(&[dev(1, true), dev(2, true)], one).is_none());
    assert!(RumbleTarget::discover(&pads, Vec::new).is_none());
    let mut two = one();
    two.push(("HID-B".to_owned(), "path-b".to_owned()));
    assert!(RumbleTarget::discover(&pads, || two).is_none());

    let target = RumbleTarget::discover(&pads, one).unwrap();
    assert!(target.matches(9, "PATH-A", "physical"));
    assert!(!target.matches(9, "path-b", "physical"));
    assert!(!target.matches(10, "path-a", "physical")); // unplug/reconnect at same path
    assert!(!target.matches(8, "path-a", ""));
    for serial in ["VIIPER-NS2PRO-00", "02-0B-F6-19-A5-00", "296013F"] {
        assert!(!target.matches(9, "path-a", serial));
    }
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
    assert_eq!(studio_mode("02-0B-F6-19-A5-01"), None);
    assert_eq!(studio_mode("020BF619A500"), Some(1));
    assert!(studio_device("VIIPERNS2PRO"));
    assert!(studio_device("1111020BF619A500"));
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

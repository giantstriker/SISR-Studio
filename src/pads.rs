use crate::{stick, ui::Studio};
use slint::ModelRc;
use std::ffi::{CStr, c_char, c_void};
type Pad = *mut c_void;
pub struct Pads {
    get: unsafe extern "C" fn(*mut i32) -> *mut u32,
    open: unsafe extern "C" fn(u32) -> Pad,
    close: unsafe extern "C" fn(Pad),
    update: unsafe extern "C" fn(),
    button: unsafe extern "C" fn(Pad, i32) -> bool,
    axis: unsafe extern "C" fn(Pad, i32) -> i16,
    serial: unsafe extern "C" fn(Pad) -> *const c_char,
    path: unsafe extern "C" fn(Pad) -> *const c_char,
    name: unsafe extern "C" fn(Pad) -> *const c_char,
    free: unsafe extern "C" fn(Pad),
    quit: unsafe extern "C" fn(u32),
    devices: Vec<(u32, Pad)>,
    raw: crate::hid::Preview,
    ticks: u32,
    old: stick::State,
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
                button: sym!("GetGamepadButton"),
                axis: sym!("GetGamepadAxis"),
                name: sym!("GetGamepadName"),
                serial: sym!("GetGamepadSerial"),
                path: sym!("GetGamepadPath"),
                free: sym!("free"),
                quit: sym!("QuitSubSystem"),
                devices: vec![],
                raw: Default::default(),
                ticks: 0,
                old: [false; stick::COUNT],
            };
            if !init(0x2000) {
                return Err("SDL 手柄初始化失败".into());
            }
            Ok(this)
        }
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
            .filter(|(_, p)| unsafe { crate::engine::verify_controller((self.path)(*p)) == 1 })
            .count();
        format!(
            "SDL devices={} verified physical={verified} raw PS4 fresh={raw}/50 directions seen={active:?}",
            self.devices.len()
        )
    }
    pub fn poll(&mut self, w: &Studio) {
        unsafe {
            (self.update)();
            if self.ticks % 96 == 0 {
                self.raw.scan()
            }
            if self.ticks % 45 == 0 {
                let mut n = 0;
                let ptr = (self.get)(&mut n);
                if !ptr.is_null() {
                    let ids = std::slice::from_raw_parts(ptr, n.max(0) as usize);
                    self.devices.retain(|(id, p)| {
                        if ids.contains(id) {
                            true
                        } else {
                            (self.close)(*p);
                            false
                        }
                    });
                    for &id in ids {
                        if !self.devices.iter().any(|(k, _)| *k == id) {
                            let p = (self.open)(id);
                            if !p.is_null() {
                                let serial = (self.serial)(p);
                                if !serial.is_null()
                                    && studio_device(&CStr::from_ptr(serial).to_string_lossy())
                                {
                                    (self.close)(p);
                                } else {
                                    self.devices.push((id, p))
                                }
                            }
                        }
                    }
                    (self.free)(ptr.cast());
                }
                let label = self
                    .devices
                    .first()
                    .and_then(|(_, p)| {
                        let s = (self.name)(*p);
                        (!s.is_null()).then(|| CStr::from_ptr(s).to_string_lossy().into_owned())
                    })
                    .unwrap_or("等待手柄连接".into());
                w.set_device(format!("{}  ·  {}", self.devices.len(), label).into());
            }
            self.ticks = self.ticks.wrapping_add(1);
            let mut down = [false; stick::COUNT];
            for (_, p) in &self.devices {
                for i in 0..15 {
                    down[i] |= (self.button)(*p, i as i32)
                }
                let axes = std::array::from_fn(|axis| (self.axis)(*p, axis as i32));
                stick::preview(axes, &self.old, &mut down);
                down[15] |= (self.axis)(*p, 4) > 8000;
                down[16] |= (self.axis)(*p, 5) > 8000;
                down[17] |= (self.button)(*p, 20);
            }
            if let Some(raw) = self.raw.state() {
                down = raw;
            }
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
        unsafe {
            for (_, p) in self.devices.drain(..) {
                (self.close)(p)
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
fn studio_device(serial: &str) -> bool {
    matches!(
        serial.trim().to_ascii_lowercase().as_str(),
        "020bf619a500" | "1111020bf619a500" | "viiperns2pro" | "296013f"
    )
}
#[test]
fn studio_serial() {
    assert!(studio_device("VIIPERNS2PRO"));
    assert!(studio_device("1111020BF619A500"));
    assert!(studio_device("296013F"));
    assert!(!studio_device(""));
    assert!(!studio_device("02abcdef0000"))
}

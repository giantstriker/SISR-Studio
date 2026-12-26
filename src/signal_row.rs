//! Two independent live signal histories:
//! 1. `实体手柄 · 预览` (top row): physical controller buttons & sticks (`preview = true`, sky-cyan).
//! 2. `虚拟手柄 · 输出` (bottom row): real outputs emitted by Steam Input & Virtual Controller B:
//!    - Virtual Controller B gamepad state (`preview = false`, target-brand Xbox/PS/NS labels, amber-gold).
//!    - Steam Input live keyboard outputs (`SendInput` / VIIPER USB/IP keyboard, teal-mint).
//!    - Steam Input live mouse outputs (`SendInput` / VIIPER USB/IP mouse buttons, wheel & motion, violet).
use crate::{
    pads::Pads,
    stick,
    ui::{Mapping, SignalChip, Studio},
};
use slint::{Model, ModelRc};
use std::{
    collections::VecDeque,
    ffi::c_void,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, AtomicIsize, Ordering},
    },
    time::{Duration, Instant},
};

const START: i32 = 124;
const MAX_CHIPS: usize = 32;
const CHIP_TTL: Duration = Duration::from_secs(7);
const MOUSE_MOVE_IDLE: Duration = Duration::from_millis(120);
const WHEEL_COALESCE: Duration = Duration::from_millis(45);

// NAMES[17] is the historical right click in the editor. SDL's touchpad
// button by itself only implies a whole-pad click, never a particular side.
const CONTACTS: [&str; 5] = [
    "左触控板",
    "中触控板",
    "左触控板触摸",
    "中触控板触摸",
    "右触控板触摸",
];
pub(crate) const COUNT: usize = stick::COUNT + CONTACTS.len();
pub(crate) type Buttons = [bool; COUNT];

pub(crate) fn source(i: usize) -> &'static str {
    if i < stick::COUNT {
        crate::pads::NAMES[i]
    } else {
        CONTACTS[i - stick::COUNT]
    }
}

pub(crate) fn physical_buttons(
    pressed: stick::State,
    [left_click, right_click, left, whole, right]: [bool; 5],
) -> Buttons {
    let mut buttons = [false; COUNT];
    buttons[..stick::COUNT].copy_from_slice(&pressed);
    buttons[17] = right_click;
    buttons[stick::COUNT..].copy_from_slice(&[left_click, pressed[17], left, whole, right]);
    buttons
}

fn direction(x: f32, y: f32) -> usize {
    if x.hypot(y) < 0.14 {
        return 0;
    }
    1 + ((y.atan2(x) / std::f32::consts::FRAC_PI_4).round() as i32).rem_euclid(8) as usize
}

fn mouse_direction(dx: f32, dy: f32) -> usize {
    if dx.hypot(dy) < 2.2 {
        return 0;
    }
    1 + ((dy.atan2(dx) / std::f32::consts::FRAC_PI_4).round() as i32).rem_euclid(8) as usize
}

const ARROW: [&str; 9] = ["", "→", "↘", "↓", "↙", "←", "↖", "↑", "↗"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChipKind {
    PhysicalPad,
    VirtualPad,
    Keyboard,
    Mouse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MouseButton {
    Left = 0,
    Right = 1,
    Middle = 2,
    Side1 = 3,
    Side2 = 4,
}

impl MouseButton {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Left => "鼠标左键",
            Self::Right => "鼠标右键",
            Self::Middle => "鼠标中键",
            Self::Side1 => "鼠标侧键1",
            Self::Side2 => "鼠标侧键2",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WheelDir {
    Up = 0,
    Down = 1,
    Left = 2,
    Right = 3,
}

impl WheelDir {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Up => "滚轮↑",
            Self::Down => "滚轮↓",
            Self::Left => "滚轮←",
            Self::Right => "滚轮→",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KbmEvent {
    Key { vk: u16, down: bool },
    MouseBtn { button: MouseButton, down: bool },
    Wheel(WheelDir),
}

pub(crate) fn physical_mode(model: &str) -> i32 {
    let lower = model.to_ascii_lowercase();
    if lower.contains("xbox") {
        0
    } else if lower.contains("switch") {
        2
    } else {
        1
    }
}

pub(crate) fn virtual_mode(virtual_model: i32, fallback_mode: i32) -> i32 {
    match virtual_model {
        1 => 0,
        2 | 4 | 5 => 1,
        3 | 6 => 2,
        _ => fallback_mode.clamp(0, 2),
    }
}

pub(crate) fn pad_button_name(mode: i32, index: usize) -> &'static str {
    const XBOX: [&str; 18] = [
        "A", "B", "X", "Y", "Back", "Guide", "Start", "L3", "R3", "LB", "RB", "十字↑", "十字↓",
        "十字←", "十字→", "LT", "RT", "触控板",
    ];
    const PS: [&str; 18] = [
        "✕", "○", "□", "△", "Share", "PS", "Options", "L3", "R3", "L1", "R1", "十字↑", "十字↓",
        "十字←", "十字→", "L2", "R2", "触控板",
    ];
    const NS: [&str; 18] = [
        "B", "A", "Y", "X", "-", "Home", "+", "L3", "R3", "L", "R", "十字↑", "十字↓", "十字←",
        "十字→", "ZL", "ZR", "触控板",
    ];
    let table = match mode {
        0 => &XBOX,
        2 => &NS,
        _ => &PS,
    };
    table.get(index).copied().unwrap_or("按键")
}

pub(crate) fn virtual_brand_prefix(mode: i32) -> &'static str {
    match mode {
        0 => "Xbox",
        2 => "NS",
        _ => "PS",
    }
}

pub(crate) fn virtual_pad_button_label(mode: i32, index: usize) -> String {
    let brand = virtual_brand_prefix(mode);
    let btn = pad_button_name(mode, index);
    if mode == 1 && index == 5 {
        "PS 主键".to_owned()
    } else {
        format!("{brand} {btn}")
    }
}

pub(crate) fn virtual_pad_stick_label(mode: i32, stick_idx: usize, dir: usize) -> String {
    let brand = virtual_brand_prefix(mode);
    let part = ["左摇杆", "右摇杆"][stick_idx];
    format!("{brand} {part}{}", ARROW[dir])
}

/// Format a Windows Virtual-Key code into a clear, user-friendly Chinese label.
pub(crate) fn vk_label(vk: u16) -> Option<String> {
    match vk {
        0x00 | 0xE7 | 0xFF => None, // Ignore unassigned & IME VK_PACKET
        0x08 => Some("退格".into()),
        0x09 => Some("Tab".into()),
        0x0C => Some("Clear".into()),
        0x0D => Some("回车".into()),
        0x10 => Some("Shift".into()),
        0x11 => Some("Ctrl".into()),
        0x12 => Some("Alt".into()),
        0x13 => Some("Pause".into()),
        0x14 => Some("大写锁定".into()),
        0x1B => Some("Esc".into()),
        0x20 => Some("空格".into()),
        0x21 => Some("PageUp".into()),
        0x22 => Some("PageDown".into()),
        0x23 => Some("End".into()),
        0x24 => Some("Home".into()),
        0x25 => Some("方向键←".into()),
        0x26 => Some("方向键↑".into()),
        0x27 => Some("方向键→".into()),
        0x28 => Some("方向键↓".into()),
        0x2C => Some("截屏".into()),
        0x2D => Some("Insert".into()),
        0x2E => Some("Delete".into()),
        0x30..=0x39 => Some(format!("键盘 {}", char::from(vk as u8))),
        0x41..=0x5A => Some(format!("键盘 {}", char::from(vk as u8))),
        0x5B | 0x5C => Some("Win".into()),
        0x5D => Some("菜单键".into()),
        0x60..=0x69 => Some(format!("小键盘 {}", vk - 0x60)),
        0x6A => Some("小键盘 *".into()),
        0x6B => Some("小键盘 +".into()),
        0x6D => Some("小键盘 -".into()),
        0x6E => Some("小键盘 .".into()),
        0x6F => Some("小键盘 /".into()),
        0x70..=0x87 => Some(format!("F{}", vk - 0x6F)),
        0x90 => Some("小键盘锁".into()),
        0x91 => Some("ScrollLock".into()),
        0xA0 => Some("左 Shift".into()),
        0xA1 => Some("右 Shift".into()),
        0xA2 => Some("左 Ctrl".into()),
        0xA3 => Some("右 Ctrl".into()),
        0xA4 => Some("左 Alt".into()),
        0xA5 => Some("右 Alt".into()),
        0xAD => Some("静音".into()),
        0xAE => Some("音量-".into()),
        0xAF => Some("音量+".into()),
        0xB0 => Some("下一曲".into()),
        0xB1 => Some("上一曲".into()),
        0xB2 => Some("停止播放".into()),
        0xB3 => Some("播放/暂停".into()),
        0xBA => Some("键盘 ;".into()),
        0xBB => Some("键盘 =".into()),
        0xBC => Some("键盘 ,".into()),
        0xBD => Some("键盘 -".into()),
        0xBE => Some("键盘 .".into()),
        0xBF => Some("键盘 /".into()),
        0xC0 => Some("键盘 ~".into()),
        0xDB => Some("键盘 [".into()),
        0xDC => Some("键盘 \\".into()),
        0xDD => Some("键盘 ]".into()),
        0xDE => Some("键盘 '".into()),
        _ => None,
    }
}

struct Item {
    key: usize,
    chip: SignalChip,
    at: Instant,
}

#[derive(Default)]
struct History {
    items: Vec<Item>,
    pad_keys: [bool; 18],
    pad_device: Option<(u32, i32)>,
    pad_dirs: [usize; 2],
    kbd_held: [u64; 4],
    mouse_btn_held: [bool; 5],
    mouse_dir: usize,
    mouse_smooth: [f32; 2],
    last_mouse_move: Option<Instant>,
    last_wheel: [Option<Instant>; 4],
    width: i32,
    changed: bool,
}

impl History {
    fn push(&mut self, key: usize, kind: ChipKind, label: String, held: bool, now: Instant) {
        let size = 38
            + label
                .chars()
                .map(|c| if c.is_ascii() { 8 } else { 14 })
                .sum::<i32>();
        self.items.push(Item {
            key,
            chip: SignalChip {
                label: label.into(),
                held,
                preview: kind == ChipKind::PhysicalPad,
                keyboard: kind == ChipKind::Keyboard,
                mouse: kind == ChipKind::Mouse,
                size,
                offset: 0,
            },
            at: now,
        });
        if self.items.len() > MAX_CHIPS {
            let old = self.items.iter().position(|i| !i.chip.held).unwrap_or(0);
            self.items.remove(old);
        }
        self.changed = true;
    }

    fn release(&mut self, key: usize, now: Instant) {
        if let Some(i) = self
            .items
            .iter_mut()
            .rev()
            .find(|i| i.key == key && i.chip.held)
        {
            i.chip.held = false;
            i.at = now;
            self.changed = true;
        }
    }

    fn expire(&mut self, width: i32, now: Instant) {
        let count = self.items.len();
        self.items
            .retain(|e| e.chip.held || now.duration_since(e.at) < CHIP_TTL);
        self.changed |= self.width != width || count != self.items.len();
        self.width = width;
    }

    fn update_physical(&mut self, mode: i32, keys: [bool; 18], xy: [f32; 4], width: i32) {
        let now = Instant::now();
        if self.pad_device != Some((0, mode)) {
            *self = Self {
                pad_device: Some((0, mode)),
                width,
                changed: true,
                ..Default::default()
            };
        }
        self.expire(width, now);
        for (i, &down) in keys.iter().enumerate() {
            if self.pad_keys[i] == down {
                continue;
            }
            if down {
                self.push(
                    100 + i,
                    ChipKind::PhysicalPad,
                    pad_button_name(mode, i).to_owned(),
                    true,
                    now,
                );
            } else {
                self.release(100 + i, now);
            }
        }
        self.pad_keys = keys;
        for (i, (x, y)) in [(xy[0], xy[1]), (xy[2], xy[3])].into_iter().enumerate() {
            let dir = direction(x, y);
            if self.pad_dirs[i] == dir {
                continue;
            }
            self.pad_dirs[i] = dir;
            let k = 180 + i;
            self.release(k, now);
            if dir != 0 {
                let part = ["左摇杆", "右摇杆"][i];
                self.push(
                    k,
                    ChipKind::PhysicalPad,
                    format!("{part}{}", ARROW[dir]),
                    true,
                    now,
                );
            }
        }
    }

    fn clear_virtual_pad(&mut self) {
        if self.pad_device.take().is_some() {
            self.pad_keys = [false; 18];
            self.pad_dirs = [0; 2];
            let before = self.items.len();
            self.items.retain(|item| !(200..300).contains(&item.key));
            self.changed |= self.items.len() != before;
        }
    }

    fn update_virtual_pad(
        &mut self,
        id: u32,
        mode: i32,
        keys: [bool; 18],
        xy: [f32; 4],
        width: i32,
        now: Instant,
    ) {
        if self.pad_device != Some((id, mode)) {
            self.clear_virtual_pad();
            self.pad_device = Some((id, mode));
            self.changed = true;
        }
        self.expire(width, now);
        for (i, &down) in keys.iter().enumerate() {
            if self.pad_keys[i] == down {
                continue;
            }
            if down {
                self.push(
                    200 + i,
                    ChipKind::VirtualPad,
                    virtual_pad_button_label(mode, i),
                    true,
                    now,
                );
            } else {
                self.release(200 + i, now);
            }
        }
        self.pad_keys = keys;
        for (i, (x, y)) in [(xy[0], xy[1]), (xy[2], xy[3])].into_iter().enumerate() {
            let dir = direction(x, y);
            if self.pad_dirs[i] == dir {
                continue;
            }
            self.pad_dirs[i] = dir;
            let k = 280 + i;
            self.release(k, now);
            if dir != 0 {
                self.push(
                    k,
                    ChipKind::VirtualPad,
                    virtual_pad_stick_label(mode, i, dir),
                    true,
                    now,
                );
            }
        }
    }

    fn is_vk_held(&self, idx: usize) -> bool {
        let word = (idx >> 6) & 3;
        (self.kbd_held[word] & (1u64 << (idx & 63))) != 0
    }

    fn set_vk_held(&mut self, idx: usize, held: bool) {
        let word = (idx >> 6) & 3;
        let bit = 1u64 << (idx & 63);
        if held {
            self.kbd_held[word] |= bit;
        } else {
            self.kbd_held[word] &= !bit;
        }
    }

    fn apply_kbm_event(&mut self, event: KbmEvent, now: Instant) {
        match event {
            KbmEvent::Key { vk, down } => {
                let idx = (vk as usize) & 0xFF;
                if down {
                    if self.is_vk_held(idx) {
                        return;
                    }
                    let Some(label) = vk_label(vk) else {
                        return;
                    };
                    self.set_vk_held(idx, true);
                    self.push(1000 + idx, ChipKind::Keyboard, label, true, now);
                } else {
                    self.release_vk(idx, now);
                    // Pair generic and left/right modifier VK codes so neither stays stuck.
                    match vk {
                        0x10 => {
                            self.release_vk(0xA0, now);
                            self.release_vk(0xA1, now);
                        }
                        0xA0 | 0xA1 if !self.is_vk_held(0xA0) && !self.is_vk_held(0xA1) => {
                            self.release_vk(0x10, now);
                        }
                        0x11 => {
                            self.release_vk(0xA2, now);
                            self.release_vk(0xA3, now);
                        }
                        0xA2 | 0xA3 if !self.is_vk_held(0xA2) && !self.is_vk_held(0xA3) => {
                            self.release_vk(0x11, now);
                        }
                        0x12 => {
                            self.release_vk(0xA4, now);
                            self.release_vk(0xA5, now);
                        }
                        0xA4 | 0xA5 if !self.is_vk_held(0xA4) && !self.is_vk_held(0xA5) => {
                            self.release_vk(0x12, now);
                        }
                        _ => {}
                    }
                }
            }
            KbmEvent::MouseBtn { button, down } => {
                let idx = button as usize;
                if self.mouse_btn_held[idx] == down {
                    return;
                }
                self.mouse_btn_held[idx] = down;
                let key = 2000 + idx;
                if down {
                    self.push(key, ChipKind::Mouse, button.label().to_owned(), true, now);
                } else {
                    self.release(key, now);
                }
            }
            KbmEvent::Wheel(dir) => {
                let idx = dir as usize;
                let key = 2100 + idx;
                if let Some(prev) = self.last_wheel[idx]
                    && now.duration_since(prev) < WHEEL_COALESCE
                    && let Some(item) = self.items.iter_mut().rev().find(|i| i.key == key)
                {
                    item.at = now;
                    self.last_wheel[idx] = Some(now);
                    return;
                }
                self.last_wheel[idx] = Some(now);
                self.push(key, ChipKind::Mouse, dir.label().to_owned(), false, now);
            }
        }
    }

    fn release_vk(&mut self, idx: usize, now: Instant) {
        if self.is_vk_held(idx) {
            self.set_vk_held(idx, false);
            self.release(1000 + idx, now);
        }
    }

    fn apply_mouse_delta(&mut self, dx: i32, dy: i32, now: Instant) {
        if dx != 0 || dy != 0 {
            self.mouse_smooth[0] = self.mouse_smooth[0] * 0.45 + dx as f32;
            self.mouse_smooth[1] = self.mouse_smooth[1] * 0.45 + dy as f32;
            let dir = mouse_direction(self.mouse_smooth[0], self.mouse_smooth[1]);
            if dir != 0 {
                self.last_mouse_move = Some(now);
                if self.mouse_dir != dir {
                    self.mouse_dir = dir;
                    self.release(2200, now);
                    self.push(
                        2200,
                        ChipKind::Mouse,
                        format!("鼠标移动 {}", ARROW[dir]),
                        true,
                        now,
                    );
                } else if let Some(item) = self
                    .items
                    .iter_mut()
                    .rev()
                    .find(|i| i.key == 2200 && i.chip.held)
                {
                    item.at = now;
                }
            }
            return;
        }
        if self.mouse_dir != 0
            && self
                .last_mouse_move
                .is_none_or(|last| now.duration_since(last) >= MOUSE_MOVE_IDLE)
        {
            self.mouse_dir = 0;
            self.mouse_smooth = [0.0, 0.0];
            self.last_mouse_move = None;
            self.release(2200, now);
        } else {
            self.mouse_smooth[0] *= 0.6;
            self.mouse_smooth[1] *= 0.6;
        }
    }

    fn render(&mut self) -> ModelRc<SignalChip> {
        let mut x = START;
        let mut chips = vec![];
        for i in self.items.iter().rev() {
            if x + i.chip.size > self.width - 200 {
                break;
            }
            x += i.chip.size + 6;
            chips.push(i.chip.clone());
        }
        chips.reverse();
        x = START;
        for c in &mut chips {
            c.offset = x;
            x += c.size + 6;
        }
        self.changed = false;
        ModelRc::from(chips.as_slice())
    }
}

/// Live observer for Steam Input `SendInput` (`LLKHF_INJECTED` / `LLMHF_INJECTED`)
/// and VIIPER USB/IP virtual Keyboard & Mouse (`WM_INPUT` on `ROOT\USBIP_WIN2\UDE`).
/// Physical keyboard typing and physical mouse clicks/movement are strictly ignored.
mod kbm {
    use super::{
        AtomicBool, AtomicIsize, Duration, Instant, KbmEvent, MouseButton, Mutex, OnceLock,
        Ordering, VecDeque, WheelDir, c_void,
    };
    use windows_sys::Win32::{
        Foundation::{LPARAM, LRESULT, WPARAM},
        UI::WindowsAndMessaging::{
            CallNextHookEx, CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, HHOOK,
            KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, PostMessageW, RegisterClassW, SetWindowsHookExW,
            TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_APP, WM_INPUT,
            WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP,
            WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP,
            WM_SYSKEYDOWN, WM_SYSKEYUP, WM_XBUTTONDOWN, WM_XBUTTONUP, WNDCLASSW,
        },
    };

    const LLKHF_INJECTED: u32 = 0x0000_0010;
    const LLKHF_LOWER_IL_INJECTED: u32 = 0x0000_0002;
    const LLMHF_INJECTED: u32 = 0x0000_0001;
    const LLMHF_LOWER_IL_INJECTED: u32 = 0x0000_0002;
    const WM_SYNC_HOOKS: u32 = WM_APP + 1;

    const RIDEV_INPUTSINK: u32 = 0x0000_0100;
    const RID_INPUT: u32 = 0x1000_0003;
    const RIDI_DEVICENAME: u32 = 0x2000_0007;
    const RIM_TYPEMOUSE: u32 = 0;
    const RIM_TYPEKEYBOARD: u32 = 1;
    const MOUSE_MOVE_ABSOLUTE: u16 = 0x0001;
    const RI_KEY_BREAK: u16 = 0x0001;

    #[repr(C)]
    pub(super) struct RawInputDevice {
        pub us_usage_page: u16,
        pub us_usage: u16,
        pub dw_flags: u32,
        pub hwnd_target: *mut c_void,
    }

    #[repr(C)]
    pub(super) struct RawInputHeader {
        pub dw_type: u32,
        pub dw_size: u32,
        pub h_device: *mut c_void,
        pub w_param: usize,
    }

    #[repr(C)]
    pub(super) struct RawMouse {
        pub us_flags: u16,
        pub _pad: u16,
        pub us_button_flags: u16,
        pub us_button_data: u16,
        pub ul_raw_buttons: u32,
        pub l_last_x: i32,
        pub l_last_y: i32,
        pub ul_extra_information: u32,
    }

    #[repr(C)]
    pub(super) struct RawKeyboard {
        pub make_code: u16,
        pub flags: u16,
        pub reserved: u16,
        pub vkey: u16,
        pub message: u32,
        pub extra_information: u32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn RegisterRawInputDevices(
            devices: *const RawInputDevice,
            num_devices: u32,
            cb_size: u32,
        ) -> i32;
        fn GetRawInputData(
            h_raw_input: *mut c_void,
            ui_command: u32,
            p_data: *mut c_void,
            pcb_size: *mut u32,
            cb_size_header: u32,
        ) -> u32;
        fn GetRawInputDeviceInfoW(
            handle: usize,
            command: u32,
            data: *mut u32,
            size: *mut u32,
        ) -> u32;
    }

    #[derive(Default)]
    struct Buffer {
        events: VecDeque<KbmEvent>,
        dx: i32,
        dy: i32,
        last_raw_move: Option<Instant>,
        last_abs: Option<(Instant, i32, i32)>,
        last_ll_pt: Option<(Instant, i32, i32)>,
        usbip_cache: Vec<(usize, bool)>,
    }

    impl Buffer {
        fn push_event(&mut self, ev: KbmEvent) {
            if self.events.len() >= 192 {
                self.events.pop_front();
            }
            self.events.push_back(ev);
        }

        fn add_delta(&mut self, dx: i32, dy: i32) {
            self.dx = self.dx.saturating_add(dx);
            self.dy = self.dy.saturating_add(dy);
        }

        fn clear(&mut self) {
            self.events.clear();
            self.dx = 0;
            self.dy = 0;
            self.last_raw_move = None;
            self.last_abs = None;
            self.last_ll_pt = None;
        }
    }

    static CAPTURING: AtomicBool = AtomicBool::new(false);
    static HWND_ADDR: AtomicIsize = AtomicIsize::new(0);
    static WORKER: OnceLock<()> = OnceLock::new();
    static BUF: Mutex<Buffer> = Mutex::new(Buffer {
        events: VecDeque::new(),
        dx: 0,
        dy: 0,
        last_raw_move: None,
        last_abs: None,
        last_ll_pt: None,
        usbip_cache: Vec::new(),
    });

    fn is_usbip_device(buf: &mut Buffer, h_device: *mut c_void) -> bool {
        let key = h_device as usize;
        if let Some(&(_, cached)) = buf.usbip_cache.iter().find(|&&(k, _)| k == key) {
            return cached;
        }
        let mut chars = 512u32;
        let mut wide = [0u16; 512];
        let is_usbip = unsafe {
            GetRawInputDeviceInfoW(
                key,
                RIDI_DEVICENAME,
                wide.as_mut_ptr().cast(),
                &mut chars,
            ) != u32::MAX
        } && {
            let end = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
            let path = String::from_utf16_lossy(&wide[..end]);
            crate::hid::is_usbip_hid_path(&path)
        };
        if buf.usbip_cache.len() >= 32 {
            buf.usbip_cache.clear();
        }
        buf.usbip_cache.push((key, is_usbip));
        is_usbip
    }

    unsafe extern "system" fn kb_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 && CAPTURING.load(Ordering::Relaxed) {
            let info = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
            if (info.flags & (LLKHF_INJECTED | LLKHF_LOWER_IL_INJECTED)) != 0 {
                let msg = wparam as u32;
                let down = match msg {
                    WM_KEYDOWN | WM_SYSKEYDOWN => Some(true),
                    WM_KEYUP | WM_SYSKEYUP => Some(false),
                    _ => None,
                };
                if let Some(down) = down
                    && info.vkCode <= 0xFE
                    && let Ok(mut b) = BUF.try_lock()
                {
                    b.push_event(KbmEvent::Key {
                        vk: info.vkCode as u16,
                        down,
                    });
                }
            }
        }
        unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
    }

    unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 && CAPTURING.load(Ordering::Relaxed) {
            let info = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
            if (info.flags & (LLMHF_INJECTED | LLMHF_LOWER_IL_INJECTED)) != 0
                && let Ok(mut b) = BUF.try_lock()
            {
                let now = Instant::now();
                match wparam as u32 {
                    WM_LBUTTONDOWN => b.push_event(KbmEvent::MouseBtn {
                        button: MouseButton::Left,
                        down: true,
                    }),
                    WM_LBUTTONUP => b.push_event(KbmEvent::MouseBtn {
                        button: MouseButton::Left,
                        down: false,
                    }),
                    WM_RBUTTONDOWN => b.push_event(KbmEvent::MouseBtn {
                        button: MouseButton::Right,
                        down: true,
                    }),
                    WM_RBUTTONUP => b.push_event(KbmEvent::MouseBtn {
                        button: MouseButton::Right,
                        down: false,
                    }),
                    WM_MBUTTONDOWN => b.push_event(KbmEvent::MouseBtn {
                        button: MouseButton::Middle,
                        down: true,
                    }),
                    WM_MBUTTONUP => b.push_event(KbmEvent::MouseBtn {
                        button: MouseButton::Middle,
                        down: false,
                    }),
                    WM_XBUTTONDOWN | WM_XBUTTONUP => {
                        let down = (wparam as u32) == WM_XBUTTONDOWN;
                        let which = (info.mouseData >> 16) as u16;
                        let button = if which == 2 {
                            MouseButton::Side2
                        } else {
                            MouseButton::Side1
                        };
                        b.push_event(KbmEvent::MouseBtn { button, down });
                    }
                    WM_MOUSEWHEEL => {
                        let delta = (info.mouseData >> 16) as i16;
                        if delta > 0 {
                            b.push_event(KbmEvent::Wheel(WheelDir::Up));
                        } else if delta < 0 {
                            b.push_event(KbmEvent::Wheel(WheelDir::Down));
                        }
                    }
                    WM_MOUSEHWHEEL => {
                        let delta = (info.mouseData >> 16) as i16;
                        if delta > 0 {
                            b.push_event(KbmEvent::Wheel(WheelDir::Right));
                        } else if delta < 0 {
                            b.push_event(KbmEvent::Wheel(WheelDir::Left));
                        }
                    }
                    WM_MOUSEMOVE => {
                        // Fallback when WM_INPUT has not supplied raw relative deltas recently.
                        let raw_fresh = b
                            .last_raw_move
                            .is_some_and(|t| now.duration_since(t) < Duration::from_millis(50));
                        if !raw_fresh
                            && let Some((prev_t, px, py)) = b.last_ll_pt
                            && now.duration_since(prev_t) < Duration::from_millis(120)
                        {
                            b.add_delta(info.pt.x - px, info.pt.y - py);
                        }
                        b.last_ll_pt = Some((now, info.pt.x, info.pt.y));
                    }
                    _ => {}
                }
            }
        }
        unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: *mut c_void,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_INPUT && CAPTURING.load(Ordering::Relaxed) {
            let mut bytes = [0u8; 64];
            let mut size = bytes.len() as u32;
            let header_size = std::mem::size_of::<RawInputHeader>() as u32;
            let copied = unsafe {
                GetRawInputData(
                    lparam as *mut c_void,
                    RID_INPUT,
                    bytes.as_mut_ptr().cast(),
                    &mut size,
                    header_size,
                )
            };
            if copied != u32::MAX && (copied as usize) >= std::mem::size_of::<RawInputHeader>() {
                let header = unsafe { &*(bytes.as_ptr() as *const RawInputHeader) };
                let payload = &bytes[std::mem::size_of::<RawInputHeader>()..];
                if let Ok(mut b) = BUF.lock() {
                    let injected = header.h_device.is_null();
                    let usbip = !injected && is_usbip_device(&mut b, header.h_device);
                    let now = Instant::now();
                    if header.dw_type == RIM_TYPEMOUSE
                        && (injected || usbip)
                        && payload.len() >= std::mem::size_of::<RawMouse>()
                    {
                        let mouse = unsafe { &*(payload.as_ptr() as *const RawMouse) };
                        if (mouse.us_flags & MOUSE_MOVE_ABSOLUTE) == 0 {
                            if mouse.l_last_x != 0 || mouse.l_last_y != 0 {
                                b.add_delta(mouse.l_last_x, mouse.l_last_y);
                                b.last_raw_move = Some(now);
                            }
                        } else {
                            if let Some((prev_t, px, py)) = b.last_abs
                                && now.duration_since(prev_t) < Duration::from_millis(150)
                            {
                                let dx = (mouse.l_last_x - px) / 24;
                                let dy = (mouse.l_last_y - py) / 24;
                                if dx != 0 || dy != 0 {
                                    b.add_delta(dx, dy);
                                    b.last_raw_move = Some(now);
                                }
                            }
                            b.last_abs = Some((now, mouse.l_last_x, mouse.l_last_y));
                        }
                        // For USB/IP virtual mouse hardware, LL hooks have INJECTED == 0,
                        // so decode buttons and wheel directly from RAWMOUSE here.
                        if usbip {
                            let f = mouse.us_button_flags;
                            for (bit, btn, down) in [
                                (0x0001, MouseButton::Left, true),
                                (0x0002, MouseButton::Left, false),
                                (0x0004, MouseButton::Right, true),
                                (0x0008, MouseButton::Right, false),
                                (0x0010, MouseButton::Middle, true),
                                (0x0020, MouseButton::Middle, false),
                                (0x0040, MouseButton::Side1, true),
                                (0x0080, MouseButton::Side1, false),
                                (0x0100, MouseButton::Side2, true),
                                (0x0200, MouseButton::Side2, false),
                            ] {
                                if (f & bit) != 0 {
                                    b.push_event(KbmEvent::MouseBtn { button: btn, down });
                                }
                            }
                            if (f & 0x0400) != 0 {
                                let d = mouse.us_button_data as i16;
                                if d > 0 {
                                    b.push_event(KbmEvent::Wheel(WheelDir::Up));
                                } else if d < 0 {
                                    b.push_event(KbmEvent::Wheel(WheelDir::Down));
                                }
                            }
                            if (f & 0x0800) != 0 {
                                let d = mouse.us_button_data as i16;
                                if d > 0 {
                                    b.push_event(KbmEvent::Wheel(WheelDir::Right));
                                } else if d < 0 {
                                    b.push_event(KbmEvent::Wheel(WheelDir::Left));
                                }
                            }
                        }
                    } else if header.dw_type == RIM_TYPEKEYBOARD
                        && usbip
                        && payload.len() >= std::mem::size_of::<RawKeyboard>()
                    {
                        let kb = unsafe { &*(payload.as_ptr() as *const RawKeyboard) };
                        if kb.vkey <= 0xFE {
                            let down = (kb.flags & RI_KEY_BREAK) == 0;
                            b.push_event(KbmEvent::Key {
                                vk: kb.vkey,
                                down,
                            });
                        }
                    }
                }
            }
            return 0;
        }
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    fn sync_hooks(kb: &mut HHOOK, ms: &mut HHOOK) {
        let want = CAPTURING.load(Ordering::Acquire);
        unsafe {
            if want {
                if kb.is_null() {
                    *kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_proc), std::ptr::null_mut(), 0);
                }
                if ms.is_null() {
                    *ms = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), std::ptr::null_mut(), 0);
                }
            } else {
                if !kb.is_null() {
                    UnhookWindowsHookEx(*kb);
                    *kb = std::ptr::null_mut();
                }
                if !ms.is_null() {
                    UnhookWindowsHookEx(*ms);
                    *ms = std::ptr::null_mut();
                }
            }
        }
    }

    fn ensure_worker() {
        WORKER.get_or_init(|| {
            let _ = std::thread::Builder::new()
                .name("kbm-output-monitor".into())
                .spawn(|| unsafe {
                    let class_name: Vec<u16> =
                        "SISRStudioKbmSignalSink\0".encode_utf16().collect();
                    let mut wc: WNDCLASSW = std::mem::zeroed();
                    wc.lpfnWndProc = Some(wnd_proc);
                    wc.lpszClassName = class_name.as_ptr();
                    let _ = RegisterClassW(&wc);
                    let hwnd_message = (-3isize) as *mut c_void;
                    let hwnd = CreateWindowExW(
                        0,
                        class_name.as_ptr(),
                        class_name.as_ptr(),
                        0,
                        0,
                        0,
                        0,
                        0,
                        hwnd_message,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null(),
                    );
                    if hwnd.is_null() {
                        return;
                    }
                    let devices = [
                        RawInputDevice {
                            us_usage_page: 0x01,
                            us_usage: 0x02,
                            dw_flags: RIDEV_INPUTSINK,
                            hwnd_target: hwnd,
                        },
                        RawInputDevice {
                            us_usage_page: 0x01,
                            us_usage: 0x06,
                            dw_flags: RIDEV_INPUTSINK,
                            hwnd_target: hwnd,
                        },
                    ];
                    let _ = RegisterRawInputDevices(
                        devices.as_ptr(),
                        devices.len() as u32,
                        std::mem::size_of::<RawInputDevice>() as u32,
                    );
                    let mut kb_hook: HHOOK = std::ptr::null_mut();
                    let mut ms_hook: HHOOK = std::ptr::null_mut();
                    HWND_ADDR.store(hwnd as isize, Ordering::Release);
                    sync_hooks(&mut kb_hook, &mut ms_hook);

                    let mut msg: MSG = std::mem::zeroed();
                    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                        if msg.message == WM_SYNC_HOOKS {
                            sync_hooks(&mut kb_hook, &mut ms_hook);
                            continue;
                        }
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    if !kb_hook.is_null() {
                        UnhookWindowsHookEx(kb_hook);
                    }
                    if !ms_hook.is_null() {
                        UnhookWindowsHookEx(ms_hook);
                    }
                });
        });
    }

    pub(super) fn set_active(active: bool) {
        if active {
            ensure_worker();
        }
        let prev = CAPTURING.swap(active, Ordering::AcqRel);
        if prev != active {
            if !active && let Ok(mut b) = BUF.lock() {
                b.clear();
            }
            let h = HWND_ADDR.load(Ordering::Acquire);
            if h != 0 {
                unsafe {
                    let _ = PostMessageW(h as *mut c_void, WM_SYNC_HOOKS, 0, 0);
                }
            }
        }
    }

    pub(super) fn clear() {
        if let Ok(mut b) = BUF.lock() {
            b.clear();
        }
    }

    pub(super) fn drain(out: &mut Vec<KbmEvent>) -> (i32, i32) {
        let Ok(mut b) = BUF.lock() else {
            return (0, 0);
        };
        out.extend(b.events.drain(..));
        let delta = (b.dx, b.dy);
        b.dx = 0;
        b.dy = 0;
        delta
    }
}

#[derive(PartialEq)]
struct Layout {
    rows: ModelRc<Mapping>,
    game: bool,
    mode: i32,
    set: i32,
    file: slint::SharedString,
}

#[derive(Default)]
pub struct Monitor {
    physical: History,
    output: History,
    layout: Option<Layout>,
    source_device: slint::SharedString,
    scratch: Vec<KbmEvent>,
}

fn width(w: &Studio) -> i32 {
    w.get_frame_w()
        - if w.get_input_name().is_empty() {
            0
        } else {
            435
        }
}

impl Monitor {
    fn reset_context(&mut self, layout: Layout, source_device: slint::SharedString) {
        // Editor::draw replaces the rows model on every layout edit, including
        // changes to a file with the same name and set index.
        if self.layout.as_ref() != Some(&layout) {
            self.layout = Some(layout);
            self.output = History::default();
            self.physical = History::default();
            kbm::clear();
        }
        if self.source_device != source_device {
            self.source_device = source_device;
            self.physical = History::default();
        }
    }

    pub fn tick(&mut self, w: &Studio, pads: Option<&Pads>) {
        if !w.get_monitor() {
            kbm::set_active(false);
            if self.layout.is_some() {
                *self = Self::default();
            }
            if w.get_physical_signals().row_count() != 0 {
                w.set_physical_signals(ModelRc::default());
            }
            if w.get_signals().row_count() != 0 {
                w.set_signals(ModelRc::default());
            }
            if w.get_output_seen() {
                w.set_output_seen(false);
            }
            return;
        }
        let rows = w.get_rows();
        let game = w.get_game_mode();
        let mode = w.get_mode();
        self.reset_context(
            Layout {
                rows,
                game,
                mode,
                set: w.get_set_index(),
                file: w.get_file(),
            },
            w.get_device(),
        );
        let width = width(w);
        let pressed = w.get_pressed();
        let mut phys_keys: [bool; 18] =
            std::array::from_fn(|i| pressed.row_data(i).unwrap_or(false));
        phys_keys[17] |= w.get_touch_click() || w.get_touch_left_click() || w.get_touch_right_click();
        let phys_xy = [
            w.get_left_x(),
            w.get_left_y(),
            w.get_right_x(),
            w.get_right_y(),
        ];
        let phys_mode = physical_mode(w.get_physical_model().as_str());
        // Physical row shows ONLY physical controller inputs (sky-cyan preview theme).
        self.physical
            .update_physical(phys_mode, phys_keys, phys_xy, width);
        if self.physical.changed {
            w.set_physical_signals(self.physical.render());
        }

        let relay_live = !game && w.get_running() && !w.get_stopping() && !w.get_paused();
        kbm::set_active(relay_live && w.get_output_active());

        if !relay_live {
            self.output = History::default();
            if w.get_output_seen() {
                w.set_output_seen(false);
            }
            if w.get_signals().row_count() != 0 {
                w.set_signals(ModelRc::default());
            }
            return;
        }

        let now = Instant::now();
        let vmode = virtual_mode(w.get_virtual_model(), mode);
        let out = pads.and_then(|p| p.output_preview(vmode).or_else(|| p.output_preview(mode)));
        if let Some((id, keys, xy)) = out {
            self.output
                .update_virtual_pad(id, vmode, keys, xy, width, now);
        } else {
            self.output.clear_virtual_pad();
            self.output.expire(width, now);
        }

        self.scratch.clear();
        let (dx, dy) = kbm::drain(&mut self.scratch);
        for ev in self.scratch.drain(..) {
            self.output.apply_kbm_event(ev, now);
        }
        self.output.apply_mouse_delta(dx, dy, now);

        let seen = out.is_some() || !self.output.items.is_empty();
        if w.get_output_seen() != seen {
            w.set_output_seen(seen);
        }
        if self.output.changed {
            w.set_signals(self.output.render());
        } else if self.output.items.is_empty() && w.get_signals().row_count() != 0 {
            w.set_signals(ModelRc::default());
        }
    }

    pub fn demo(w: &Studio) {
        let width = width(w);
        let now = Instant::now();

        let mut phys = History::default();
        for k in [0, 2, 9, 15] {
            let mut keys = [false; 18];
            keys[k] = true;
            phys.update_physical(1, keys, [0.; 4], width);
        }
        phys.update_physical(1, phys.pad_keys, [0., 0., 0.7, -0.7], width);
        w.set_physical_signals(phys.render());

        let mut out = History::default();
        let mut vkeys = [false; 18];
        vkeys[0] = true;
        out.update_virtual_pad(1, 1, vkeys, [0.; 4], width, now);
        out.apply_kbm_event(KbmEvent::Key { vk: b'R' as u16, down: true }, now);
        out.apply_kbm_event(KbmEvent::Key { vk: 0x20, down: true }, now);
        out.apply_kbm_event(
            KbmEvent::MouseBtn {
                button: MouseButton::Left,
                down: true,
            },
            now,
        );
        out.apply_mouse_delta(14, -14, now);
        w.set_signals(out.render());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_input_abi_layouts_match_win64_user32() {
        assert_eq!(std::mem::size_of::<kbm::RawInputDevice>(), 16);
        assert_eq!(std::mem::size_of::<kbm::RawInputHeader>(), 24);
        assert_eq!(std::mem::size_of::<kbm::RawMouse>(), 24);
        assert_eq!(std::mem::size_of::<kbm::RawKeyboard>(), 16);
        assert_eq!(std::mem::offset_of!(kbm::RawMouse, us_button_flags), 4);
        assert_eq!(std::mem::offset_of!(kbm::RawMouse, us_button_data), 6);
        assert_eq!(std::mem::offset_of!(kbm::RawMouse, l_last_x), 12);
        assert_eq!(std::mem::offset_of!(kbm::RawMouse, l_last_y), 16);
    }

    #[test]
    fn virtual_output_uses_target_brand_labels_and_distinct_styling_from_physical_preview() {
        let now = Instant::now();
        let mut phys = History::default();
        let mut keys = [false; 18];
        keys[0] = true; // Cross / A / B
        keys[9] = true; // L1 / LB / L
        keys[15] = true; // L2 / LT / ZL
        phys.update_physical(1, keys, [0., -0.9, 0., 0.], 1120);
        let phys_chips: Vec<_> = phys.render().iter().collect();
        assert_eq!(phys_chips.len(), 4);
        assert!(phys_chips.iter().all(|c| c.preview && !c.keyboard && !c.mouse));
        assert_eq!(phys_chips[0].label.as_str(), "✕");
        assert_eq!(phys_chips[1].label.as_str(), "L1");
        assert_eq!(phys_chips[2].label.as_str(), "L2");
        assert_eq!(phys_chips[3].label.as_str(), "左摇杆↑");

        // Virtual Controller B in PlayStation, Xbox, and Switch modes:
        let mut out = History::default();
        out.update_virtual_pad(7, 1, keys, [0., -0.9, 0., 0.], 1120, now);
        let ps_chips: Vec<_> = out.render().iter().collect();
        assert_eq!(ps_chips.len(), 4);
        assert!(ps_chips.iter().all(|c| !c.preview && !c.keyboard && !c.mouse));
        assert_eq!(ps_chips[0].label.as_str(), "PS ✕");
        assert_eq!(ps_chips[1].label.as_str(), "PS L1");
        assert_eq!(ps_chips[2].label.as_str(), "PS L2");
        assert_eq!(ps_chips[3].label.as_str(), "PS 左摇杆↑");

        // Switching target model to Xbox clears stale PS chips and emits Xbox labels:
        out.update_virtual_pad(8, 0, keys, [0., 0., 0.9, 0.], 1120, now);
        let xbox_chips: Vec<_> = out.render().iter().collect();
        assert_eq!(xbox_chips.len(), 4);
        assert!(xbox_chips.iter().all(|c| !c.preview && !c.keyboard && !c.mouse));
        assert_eq!(xbox_chips[0].label.as_str(), "Xbox A");
        assert_eq!(xbox_chips[1].label.as_str(), "Xbox LB");
        assert_eq!(xbox_chips[2].label.as_str(), "Xbox LT");
        assert_eq!(xbox_chips[3].label.as_str(), "Xbox 右摇杆→");

        // Switching target model to Nintendo Switch clears stale Xbox chips and emits NS labels:
        let mut ns_keys = keys;
        ns_keys[4] = true; // -
        ns_keys[6] = true; // +
        out.update_virtual_pad(9, 2, ns_keys, [0.; 4], 1120, now);
        let ns_labels: Vec<_> = out
            .render()
            .iter()
            .map(|c| c.label.to_string())
            .collect();
        assert_eq!(ns_labels, ["NS B", "NS -", "NS +", "NS L", "NS ZL"]);
    }

    #[test]
    fn steam_input_keyboard_outputs_render_user_friendly_chinese_labels() {
        let now = Instant::now();
        let mut out = History::default();
        out.expire(1400, now);
        for vk in [b'W' as u16, b'R' as u16, 0x20, 0xA0, 0x09, 0x0D, 0x1B, 0x26] {
            out.apply_kbm_event(KbmEvent::Key { vk, down: true }, now);
            // Auto-repeat while held must not duplicate chips.
            out.apply_kbm_event(KbmEvent::Key { vk, down: true }, now);
        }
        // Unassigned & IME packet keys are ignored.
        out.apply_kbm_event(KbmEvent::Key { vk: 0xE7, down: true }, now);
        let chips: Vec<_> = out.render().iter().collect();
        let labels: Vec<_> = chips.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(
            labels,
            ["键盘 W", "键盘 R", "空格", "左 Shift", "Tab", "回车", "Esc", "方向键↑"]
        );
        assert!(chips.iter().all(|c| !c.preview && c.keyboard && !c.mouse && c.held));

        // Releasing generic VK_SHIFT also releases held VK_LSHIFT.
        out.apply_kbm_event(KbmEvent::Key { vk: 0x10, down: false }, now);
        for vk in [b'W' as u16, b'R' as u16, 0x20, 0x09, 0x0D, 0x1B, 0x26] {
            out.apply_kbm_event(KbmEvent::Key { vk, down: false }, now);
        }
        assert!(out.items.iter().all(|i| !i.chip.held));
    }

    #[test]
    fn steam_input_mouse_buttons_wheel_and_motion_stream_live_and_release_cleanly() {
        let t0 = Instant::now();
        let mut out = History::default();
        out.expire(1400, t0);

        out.apply_kbm_event(
            KbmEvent::MouseBtn {
                button: MouseButton::Left,
                down: true,
            },
            t0,
        );
        out.apply_kbm_event(
            KbmEvent::MouseBtn {
                button: MouseButton::Right,
                down: true,
            },
            t0,
        );
        out.apply_kbm_event(KbmEvent::Wheel(WheelDir::Up), t0);
        // Sub-45ms smooth-scroll burst coalesces into one wheel chip; later wheel adds a new chip.
        out.apply_kbm_event(KbmEvent::Wheel(WheelDir::Up), t0 + Duration::from_millis(10));
        out.apply_kbm_event(KbmEvent::Wheel(WheelDir::Down), t0 + Duration::from_millis(10));
        out.apply_mouse_delta(-12, -12, t0 + Duration::from_millis(16));

        let chips: Vec<_> = out.render().iter().collect();
        let labels: Vec<_> = chips.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(
            labels,
            ["鼠标左键", "鼠标右键", "滚轮↑", "滚轮↓", "鼠标移动 ↖"]
        );
        assert!(chips.iter().all(|c| !c.preview && !c.keyboard && c.mouse));
        assert!(chips[0].held && chips[1].held && !chips[2].held && !chips[3].held && chips[4].held);

        // Release mouse buttons and let mouse motion idle out after MOUSE_MOVE_IDLE.
        let t1 = t0 + Duration::from_millis(200);
        out.apply_kbm_event(
            KbmEvent::MouseBtn {
                button: MouseButton::Left,
                down: false,
            },
            t1,
        );
        out.apply_kbm_event(
            KbmEvent::MouseBtn {
                button: MouseButton::Right,
                down: false,
            },
            t1,
        );
        out.apply_mouse_delta(0, 0, t1);
        assert!(out.items.iter().all(|i| !i.chip.held));
    }

    #[test]
    fn signals_are_directional_and_bounded() {
        let now = Instant::now();
        let mut m = History::default();
        for (x, y, i) in [
            (0., 0., 0),
            (1., 0., 1),
            (1., 1., 2),
            (0., 1., 3),
            (-1., 1., 4),
            (-1., 0., 5),
            (-1., -1., 6),
            (0., -1., 7),
            (1., -1., 8),
        ] {
            assert_eq!(direction(x, y), i);
            m.update_virtual_pad(1, 0, [false; 18], [0., 0., x, y], 1120, now);
            m.update_virtual_pad(1, 0, [false; 18], [0., 0., x, y], 1120, now);
        }
        assert_eq!(m.items.len(), 8);
        assert_eq!(m.items.iter().filter(|v| v.chip.held).count(), 1);
        m.update_virtual_pad(1, 0, [false; 18], [0.; 4], 1120, now);
        assert!(m.items.iter().all(|v| !v.chip.held));
        for k in 0..60 {
            m.push(3000 + k, ChipKind::Keyboard, "空格".into(), false, now);
        }
        assert_eq!(m.items.len(), MAX_CHIPS);
    }

    #[test]
    fn virtual_pad_disconnect_preserves_recent_kbm_chips_while_layout_change_clears_all() {
        let now = Instant::now();
        let rows = ModelRc::from(
            [Mapping {
                source: "下方键".into(),
                trigger: "普通按压".into(),
                output: "键盘 · W".into(),
            }]
            .as_slice(),
        );
        let mk_layout = |game: bool| Layout {
            rows: rows.clone(),
            game,
            mode: 0,
            set: 0,
            file: "same.vdf".into(),
        };
        let mut monitor = Monitor::default();
        monitor.reset_context(mk_layout(false), "DualShock 4".into());
        let mut keys = [false; 18];
        keys[0] = true;
        monitor
            .output
            .update_virtual_pad(3, 0, keys, [0.; 4], 1120, now);
        monitor
            .output
            .apply_kbm_event(KbmEvent::Key { vk: b'W' as u16, down: true }, now);
        assert_eq!(monitor.output.items.len(), 2);

        // Losing the virtual pad clears only the virtual gamepad chip, keeping live KBM output.
        monitor.output.clear_virtual_pad();
        assert_eq!(monitor.output.items.len(), 1);
        assert_eq!(monitor.output.items[0].chip.label.as_str(), "键盘 W");

        // Changing layout/mode resets both histories cleanly.
        monitor.reset_context(mk_layout(true), "DualShock 4".into());
        assert!(monitor.physical.items.is_empty());
        assert!(monitor.output.items.is_empty());
    }

    #[test]
    fn touch_clicks_and_contacts_do_not_invent_a_right_hand_contact() {
        let mut pressed = [false; stick::COUNT];
        pressed[17] = true;
        let physical = physical_buttons(pressed, [true, false, true, true, false]);
        let names = |buttons: Buttons| {
            buttons
                .into_iter()
                .enumerate()
                .filter(|(_, on)| *on)
                .map(|(i, _)| source(i))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(physical),
            ["左触控板", "中触控板", "左触控板触摸", "中触控板触摸"]
        );
    }

    #[test]
    fn model_mapping_matches_controller_families() {
        assert_eq!(physical_mode("Xbox Wireless Controller"), 0);
        assert_eq!(physical_mode("DualShock 4 (WinUSB)"), 1);
        assert_eq!(physical_mode("DualSense Edge"), 1);
        assert_eq!(physical_mode("Switch Pro"), 2);
        assert_eq!(virtual_mode(1, 1), 0);
        assert_eq!(virtual_mode(2, 0), 1);
        assert_eq!(virtual_mode(4, 2), 1);
        assert_eq!(virtual_mode(5, 0), 1);
        assert_eq!(virtual_mode(3, 1), 2);
        assert_eq!(virtual_mode(6, 0), 2);
        assert_eq!(virtual_mode(0, 2), 2);
    }
}

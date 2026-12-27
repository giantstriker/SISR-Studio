//! Upper row shows hardware input. Lower row shows confirmed writes, device
//! readbacks and observed synthetic or virtual USB keyboard/mouse events.
use crate::{
    engine::output::Reports,
    pads::{Pads, Readback},
    stick,
    ui::{SignalChip, SignalMore, Studio},
};
use slint::{ComponentHandle, Model, ModelRc};
use std::{
    collections::VecDeque,
    ffi::c_void,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicIsize, Ordering},
    },
    time::{Duration, Instant},
};

const START: i32 = 124;
const HISTORY_LIMIT: usize = 32;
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
    if dx == 0. && dy == 0. {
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
    crate::pads::physical_mode_from_name(model).unwrap_or(-1)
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
        "A",
        "B",
        "X",
        "Y",
        "Back",
        "Guide",
        "Start",
        "L3",
        "R3",
        "LB",
        "RB",
        "十字↑",
        "十字↓",
        "十字←",
        "十字→",
        "LT",
        "RT",
        "分享",
    ];
    const PS: [&str; 18] = [
        "×",
        "○",
        "□",
        "△",
        "Share",
        "PS",
        "Options",
        "L3",
        "R3",
        "L1",
        "R1",
        "十字↑",
        "十字↓",
        "十字←",
        "十字→",
        "L2",
        "R2",
        "触控板",
    ];
    const NS: [&str; 18] = [
        "B",
        "A",
        "Y",
        "X",
        "-",
        "Home",
        "+",
        "L3",
        "R3",
        "L",
        "R",
        "十字↑",
        "十字↓",
        "十字←",
        "十字→",
        "ZL",
        "ZR",
        "截图",
    ];
    const GENERIC: [&str; 18] = [
        "下方键",
        "右方键",
        "左方键",
        "上方键",
        "选择",
        "主页",
        "开始",
        "L3",
        "R3",
        "左肩",
        "右肩",
        "十字↑",
        "十字↓",
        "十字←",
        "十字→",
        "左扳机",
        "右扳机",
        "触控板",
    ];
    let table = match mode {
        0 => &XBOX,
        1 => &PS,
        2 => &NS,
        _ => &GENERIC,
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
        0x5B => Some("左 Win".into()),
        0x5C => Some("右 Win".into()),
        0x10D => Some("小键盘回车".into()),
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
    pad_device: Option<(u64, i32)>,
    extensions: u32,
    pad_dirs: [usize; 2],
    kbd_held: [u64; 5],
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
        if !held {
            self.trim_released();
        }
        self.changed = true;
    }

    // Only completed events use history capacity. A large held chord must
    // not eject a wheel event the instant it arrives. Release order can
    // differ from press order when e.g. a modifier is held for a long time.
    fn trim_released(&mut self) {
        if self.items.len() <= HISTORY_LIMIT {
            return;
        }
        let mut released = 0;
        let oldest = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, i)| !i.chip.held)
            .inspect(|_| released += 1)
            .min_by_key(|(_, i)| i.at)
            .map(|(n, _)| n);
        if released > HISTORY_LIMIT
            && let Some(n) = oldest
        {
            self.items.remove(n);
        }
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
            self.trim_released();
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
            self.extensions = 0;
            self.pad_dirs = [0; 2];
            let before = self.items.len();
            self.items.retain(|item| !(200..300).contains(&item.key));
            self.changed |= self.items.len() != before;
        }
    }

    fn update_virtual_pad(
        &mut self,
        id: u64,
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
        let word = idx >> 6;
        (self.kbd_held[word] & (1u64 << (idx & 63))) != 0
    }

    fn set_vk_held(&mut self, idx: usize, held: bool) {
        let word = idx >> 6;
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
                if vk > 0xff && vk != 0x10d {
                    return;
                }
                let idx = vk as usize;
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
                    // Buffer pairs generic and sided codes per device, before aggregation.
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
        self.update_motion(dx, dy, dx != 0 || dy != 0, now);
    }

    fn update_motion(&mut self, dx: i32, dy: i32, moved: bool, now: Instant) {
        if moved {
            // Count single-pixel movement. The first absolute position and two
            // opposite deltas in one tick prove motion but not a net direction.
            let dir = if dx == 0 && dy == 0 {
                9
            } else {
                self.mouse_smooth[0] = self.mouse_smooth[0] * 0.45 + dx as f32;
                self.mouse_smooth[1] = self.mouse_smooth[1] * 0.45 + dy as f32;
                let smooth = mouse_direction(self.mouse_smooth[0], self.mouse_smooth[1]);
                if smooth == 0
                    || self.mouse_smooth[0] * dx as f32 + self.mouse_smooth[1] * dy as f32 <= 0.0
                {
                    self.mouse_smooth = [dx as f32, dy as f32];
                    mouse_direction(dx as f32, dy as f32)
                } else {
                    smooth
                }
            };
            self.last_mouse_move = Some(now);
            if self.mouse_dir != dir {
                self.mouse_dir = dir;
                self.release(2200, now);
                let label = if dir == 9 {
                    "鼠标移动".to_owned()
                } else {
                    format!("鼠标移动 {}", ARROW[dir])
                };
                self.push(2200, ChipKind::Mouse, label, true, now);
            }
        } else if self.mouse_dir != 0
            && self
                .last_mouse_move
                .is_none_or(|last| now.duration_since(last) >= MOUSE_MOVE_IDLE)
        {
            self.mouse_dir = 0;
            self.mouse_smooth = [0.0; 2];
            self.last_mouse_move = None;
            self.release(2200, now);
        } else {
            self.mouse_smooth[0] *= 0.6;
            self.mouse_smooth[1] *= 0.6;
        }
    }

    fn clear_kbm(&mut self) {
        let before = self.items.len();
        self.items.retain(|i| !i.chip.keyboard && !i.chip.mouse);
        self.kbd_held = [0; 5];
        self.mouse_btn_held = [false; 5];
        self.mouse_dir = 0;
        self.mouse_smooth = [0.; 2];
        self.last_mouse_move = None;
        self.last_wheel = [None; 4];
        self.changed |= before != self.items.len();
    }

    fn update_extensions(&mut self, bits: u32, mode: i32, physical: bool, now: Instant) {
        let delta = bits ^ self.extensions;
        self.extensions = bits;
        if delta == 0 {
            return;
        }
        let names = if physical {
            [
                "左触控板按下",
                "右触控板按下",
                "触摸 · 左",
                "触摸 · 右",
                "触摸",
                match mode {
                    0 => "背键 P3",
                    2 => "GL",
                    _ => "背键 L4",
                },
                match mode {
                    0 => "背键 P1",
                    2 => "GR",
                    _ => "背键 R4",
                },
                if mode == 0 { "背键 P4" } else { "左 Fn" },
                if mode == 0 { "背键 P2" } else { "右 Fn" },
                "麦克风",
                "C",
                "截图",
            ]
        } else if mode == 2 {
            ["GL", "GR", "", "", "", "", "", "C", "", "", "", ""]
        } else {
            [
                "L4",
                "R4",
                "左 Fn",
                "右 Fn",
                "麦克风",
                "触点 1",
                "触点 2",
                "",
                "",
                "",
                "",
                "",
            ]
        };
        for (i, label) in names.into_iter().enumerate() {
            if label.is_empty() || delta & (1 << i) == 0 {
                continue;
            }
            let key = if physical { 130 + i } else { 230 + i };
            if bits & (1 << i) == 0 {
                self.release(key, now);
            } else if physical {
                self.push(key, ChipKind::PhysicalPad, label.into(), true, now);
            } else {
                self.push(
                    key,
                    ChipKind::VirtualPad,
                    format!("{} {label}", virtual_brand_prefix(mode)),
                    true,
                    now,
                );
            }
        }
    }

    fn more(&self, visible: usize) -> SignalMore {
        let hidden = self.items.len().saturating_sub(visible);
        if hidden == 0 {
            return Default::default();
        }
        let labels = |held: bool| {
            self.items
                .iter()
                .filter(|i| i.chip.held == held)
                .map(|i| i.chip.label.as_str())
                .collect::<Vec<_>>()
                .join("   ·   ")
                .into()
        };
        SignalMore {
            hidden_count: hidden as i32,
            held: labels(true),
            recent: labels(false),
        }
    }

    fn present(&mut self, w: &Studio, physical: bool) {
        let chips = self.render();
        let more = self.more(chips.row_count());
        if physical {
            w.set_physical_signals(chips);
            w.set_physical_more(more);
        } else {
            w.set_signals(chips);
            w.set_signal_more(more);
        }
    }

    // Reserve one visible chip for each active channel. Then prefer held
    // buttons over released history, preserving chronological order on screen.
    fn render(&mut self) -> ModelRc<SignalChip> {
        let available = (self.width - 200 - START).max(0);
        let mut choices = [None; 3];
        for (i, item) in self.items.iter().enumerate() {
            let lane = if item.chip.keyboard {
                1
            } else if item.chip.mouse {
                2
            } else {
                0
            };
            if item.chip.held || choices[lane].is_none_or(|j: usize| !self.items[j].chip.held) {
                choices[lane] = Some(i);
            }
        }
        let mut widths = vec![0i32; self.items.len()];
        let overflow = self.items.iter().map(|i| i.chip.size + 6).sum::<i32>() > available + 6;
        let mut room = available + 6 - if overflow { 44 } else { 0 };
        let mut left = choices.iter().flatten().count() as i32;
        for i in choices.into_iter().flatten() {
            let size = self.items[i].chip.size.min(room / left - 6);
            left -= 1;
            if size >= 40 {
                widths[i] = size;
                room -= size + 6;
            }
        }
        // Give space left by short labels back to long ones.
        for (i, item) in self.items.iter().enumerate() {
            if widths[i] > 0 {
                let extra = (item.chip.size - widths[i]).min(room);
                widths[i] += extra;
                room -= extra;
            }
        }
        for held in [true, false] {
            for (i, item) in self.items.iter().enumerate().rev() {
                let size = item.chip.size;
                if widths[i] == 0 && item.chip.held == held && room >= size + 6 {
                    widths[i] = size;
                    room -= size + 6;
                }
            }
        }
        let mut x = START;
        let mut chips = Vec::new();
        for (item, size) in self.items.iter().zip(widths) {
            if size == 0 {
                continue;
            }
            let mut chip = item.chip.clone();
            chip.size = size;
            chip.offset = x;
            x += size + 6;
            chips.push(chip);
        }
        self.changed = false;
        ModelRc::from(chips.as_slice())
    }
}

mod kbm;

#[derive(Clone, Copy)]
struct Route {
    model: i32,
    game: bool,
    local: bool,
}
#[derive(PartialEq)]
struct Layout {
    game: bool,
    mode: i32,
    file: slint::SharedString,
    local: bool,
}
#[derive(Default)]
pub struct Monitor {
    physical: History,
    output: History,
    layout: Option<Layout>,
    source_device: slint::SharedString,
    source_epoch: u64,
    scratch: Vec<KbmEvent>,
    cursor: u64,
    origins: [Option<Instant>; 2],
}
fn width(w: &Studio) -> i32 {
    w.get_frame_w().max(1120)
        - if w.get_input_name().is_empty() {
            0
        } else {
            435
        }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Evidence {
    Idle,
    Waiting,
    Submitted,
    Local,
    Matched,
    Device,
    Steam,
}

fn live(w: &Studio) -> bool {
    !w.get_stopping() && !w.get_paused() && (w.get_running() || w.get_game_mode() || standalone())
}
fn standalone() -> bool {
    crate::hid::mapped::started() && !crate::hid::mapped::source_bridge()
}
pub(crate) fn visible(w: &Studio) -> bool {
    w.get_monitor() && w.window().is_visible() && !w.window().is_minimized()
}
fn expected(w: &Studio, local: bool) -> i32 {
    if local {
        crate::hid::mapped::model() + 1
    } else {
        crate::ps::active(w.get_mode()) + 1
    }
}

fn output_enabled(visible: bool, live: bool, attached: bool, standby: bool) -> bool {
    visible && live && attached && !standby
}

fn native_keys(mode: i32, mut keys: [bool; 18], extensions: u32) -> [bool; 18] {
    // Apply this to every queued report as well as the final live state.
    // A tap may have ended before the next frame is drawn.
    match mode {
        0 => keys[17] |= extensions & (1 << 12) != 0,
        2 if extensions & (3 << 10) != 0 => keys[17] = false,
        _ => {}
    }
    keys
}

fn touch_bits(left: bool, right: bool, touched: bool, click: bool) -> u32 {
    u32::from(click && left)
        | (u32::from(click && right) << 1)
        | (u32::from(left) << 2)
        | (u32::from(right) << 3)
        | (u32::from(touched && !left && !right) << 4)
}

impl Monitor {
    fn reset_context(
        &mut self,
        layout: Layout,
        source_device: slint::SharedString,
        source_epoch: u64,
    ) {
        // The editor replaces its Slint rows on every repaint. Live input is
        // scoped to a device and layout, not to the UI model's allocation.
        if self.layout.as_ref() != Some(&layout) {
            self.layout = Some(layout);
            self.output = History::default();
            self.physical = History::default();
            self.cursor = 0;
            self.origins = [None; 2];
            kbm::clear();
        }
        if source_epoch != self.source_epoch
            || (source_epoch == 0 && self.source_device != source_device)
        {
            self.source_epoch = source_epoch;
            self.source_device = source_device;
            self.physical = History {
                changed: true,
                ..Default::default()
            };
        }
    }

    pub fn reports(&mut self, w: &Studio) -> Option<Reports> {
        if !visible(w) || !live(w) || w.get_game_mode() {
            return None;
        }
        let local = standalone();
        let switching = self.layout.as_ref().is_none_or(|l| {
            l.game || l.mode != w.get_mode() || l.file != w.get_file() || l.local != local
        });
        let cursor = if switching { 0 } else { self.cursor };
        let reports = if local {
            crate::hid::mapped::standalone_reports(cursor)
        } else if w.get_output_active() {
            Reports::read(cursor)
        } else {
            None
        };
        reports.filter(|batch| batch.last.model == expected(w, local))
    }

    fn apply_pad(
        &mut self,
        route: Route,
        frames: Option<&Reports>,
        readback: Option<Readback>,
        width: i32,
        now: Instant,
    ) -> (Evidence, i32) {
        let Route {
            model: target,
            game,
            local,
        } = route;
        let frames = frames.filter(|f| !game && f.last.model == target);
        let readback = readback.filter(|f| game || f.model == target);
        self.output.expire(width, now);
        if let Some(batch) = frames {
            let frame = batch.last;
            let mode = virtual_mode(frame.model, -1);
            // Disjoint namespaces for the DLL, mapped helper and OS handles.
            let id = (if local { 2u64 } else { 1 }) << 32 | u64::from(frame.generation);
            if frame.overflow {
                self.output.clear_virtual_pad();
            }
            if frame.cursor() != self.cursor || self.output.pad_device != Some((id, mode)) {
                for r in batch.iter() {
                    let keys = std::array::from_fn(|i| r.keys & (1 << i) != 0);
                    self.output.update_virtual_pad(
                        id,
                        mode,
                        keys,
                        stick::positions(r.axes),
                        width,
                        now,
                    );
                    self.output
                        .update_extensions(r.keys >> 18, mode, false, now);
                }
            }
            self.cursor = frame.cursor();
            // A neutral endpoint snapshot cannot confirm a short tap, and
            // a basic SDL readback cannot vouch for extra buttons/contacts.
            let matching = readback.is_some_and(|f| {
                !frame.overflow
                    && f.extra == 0
                    && self.output.extensions == 0
                    && (self.output.pad_keys.contains(&true) || self.output.pad_dirs != [0, 0])
                    && self
                        .output
                        .items
                        .iter()
                        .filter(|i| (200..300).contains(&i.key))
                        .all(|i| i.chip.held && !(230..250).contains(&i.key))
                    && self.output.pad_keys == f.keys
                    && self.output.pad_dirs
                        == [direction(f.xy[0], f.xy[1]), direction(f.xy[2], f.xy[3])]
            });
            let evidence = if !frame.mapped {
                Evidence::Waiting
            } else if matching {
                Evidence::Matched
            } else if local {
                Evidence::Local
            } else {
                Evidence::Submitted
            };
            return (evidence, frame.model);
        }

        // Keep listening from the start of a *new* controller generation.
        // No data received yet is distinct from returning from a hidden page.
        // Keep the last valid cursor across a transient read failure. Only
        // request all available frames while awaiting the initial generation.
        if self.cursor == 0 {
            self.cursor = u64::MAX;
        }
        if let Some(f) = readback {
            let mode = virtual_mode(f.model, -1);
            if f.pulses.keys != 0 || f.pulses.extra != 0 {
                self.output.update_virtual_pad(
                    u64::from(f.id),
                    mode,
                    f.pulses.overlay(f.keys),
                    f.xy,
                    width,
                    now,
                );
                self.output
                    .update_extensions(f.extra | f.pulses.extra, mode, false, now);
            }
            self.output
                .update_virtual_pad(u64::from(f.id), mode, f.keys, f.xy, width, now);
            self.output.update_extensions(f.extra, mode, false, now);
            return (
                if game {
                    Evidence::Steam
                } else {
                    Evidence::Device
                },
                f.model,
            );
        }
        self.output.clear_virtual_pad();
        (Evidence::Idle, 0)
    }

    fn physical_tick(&mut self, w: &Studio, pads: Option<&Pads>, width: i32, now: Instant) {
        let mode = crate::pads::detected_physical_mode(w)
            .unwrap_or_else(|| physical_mode(w.get_physical_model().as_str()));
        if let Some(p) = pads {
            for sample in &p.physical_reports {
                let xy = stick::positions(sample.sticks);
                self.physical.update_physical(
                    mode,
                    native_keys(
                        mode,
                        std::array::from_fn(|i| sample.buttons[i]),
                        sample.preview_buttons,
                    ),
                    xy,
                    width,
                );
                let touch = sample.touch.map_or(0, |t| {
                    let [left, right] = t.halves();
                    touch_bits(left, right, t.fingers[0].is_some(), t.click)
                });
                self.physical
                    .update_extensions(touch | sample.preview_buttons, mode, true, now);
            }
        }
        let pressed = w.get_pressed();
        let mut keys: [bool; 18] = std::array::from_fn(|i| pressed.row_data(i).unwrap_or(false));
        keys[17] |= w.get_touch_click() || w.get_touch_left_click() || w.get_touch_right_click();
        let xy = [
            w.get_left_x(),
            w.get_left_y(),
            w.get_right_x(),
            w.get_right_y(),
        ];
        keys = native_keys(mode, keys, pads.map_or(0, |p| p.extra_buttons));
        let extra = touch_bits(
            w.get_touch_left(),
            w.get_touch_right(),
            w.get_touch_down(),
            w.get_touch_click(),
        ) | pads.map_or(0, |p| p.extra_buttons);
        if let Some(p) = pads {
            let taps = p.physical_pulses(mode);
            if taps.keys != 0 || taps.extra != 0 {
                self.physical
                    .update_physical(mode, taps.overlay(keys), xy, width);
                self.physical
                    .update_extensions(extra | taps.extra, mode, true, now);
            }
        }
        self.physical.update_physical(mode, keys, xy, width);
        self.physical.update_extensions(extra, mode, true, now);
        if self.physical.changed {
            self.physical.present(w, true);
        }
    }

    fn publish(
        &mut self,
        w: &Studio,
        observation: (Evidence, i32),
        ready: u8,
        enabled: bool,
        now: Instant,
    ) {
        let (evidence, model) = observation;
        let seen = !self.output.items.is_empty();
        if w.get_output_seen() != seen {
            w.set_output_seen(seen);
        }
        if self.output.changed {
            self.output.present(w, false);
        } else if !seen && w.get_signals().row_count() != 0 {
            w.set_signals(ModelRc::default());
            w.set_signal_more(Default::default());
        }
        let kbm = self
            .output
            .items
            .iter()
            .any(|i| i.chip.keyboard || i.chip.mouse);
        let (origin, short) = match self
            .origins
            .map(|stamp| stamp.is_some_and(|t| now.saturating_duration_since(t) < CHIP_TTL))
        {
            [true, true] => ("合成与虚拟 USB", "混合"),
            [false, true] => ("虚拟 USB", "USB"),
            [true, false] => ("系统合成", "合成"),
            _ => ("键鼠输出", "键鼠"),
        };
        let brand = if model == 0 {
            ""
        } else {
            virtual_brand_prefix(virtual_mode(model, -1))
        };
        let mut label = match evidence {
            Evidence::Idle if kbm => origin.to_owned(),
            Evidence::Idle if w.get_game_mode() => "Steam 直连".to_owned(),
            Evidence::Idle if w.get_paused() => "已暂停".to_owned(),
            Evidence::Idle if w.get_stopping() => "停止中".to_owned(),
            Evidence::Idle if !w.get_running() && !standalone() => "未启动".to_owned(),
            Evidence::Idle => "等待输出".to_owned(),
            Evidence::Waiting => format!("{brand} · 待配对"),
            Evidence::Matched | Evidence::Device => format!("{brand} · 已回读"),
            Evidence::Steam => format!("{brand} · Steam"),
            Evidence::Local => format!("{brand} · 本地已发"),
            Evidence::Submitted => format!("{brand} · 引擎已发"),
        };
        if kbm && model != 0 {
            let state = match evidence {
                Evidence::Matched | Evidence::Device => "回读",
                Evidence::Local => "本地",
                Evidence::Steam => "直连",
                Evidence::Submitted => "已发",
                _ => "待配对",
            };
            label = format!("{brand} {state} · {short}");
        }
        if w.get_signal_source().as_str() != label {
            w.set_signal_source(label.into());
        }
        let detail = if kbm {
            origin
        } else if enabled && ready & 3 != 3 {
            "键鼠连接中"
        } else if enabled {
            "键鼠就绪"
        } else {
            ""
        };
        if w.get_signal_kbm().as_str() != detail {
            w.set_signal_kbm(detail.into());
        }
    }

    pub fn tick(&mut self, w: &Studio, pads: Option<&Pads>, frames: Option<&Reports>) {
        if pads.is_none() {
            w.set_virtual_readback(false);
            w.set_virtual_model(frames.filter(|_| live(w)).map_or(0, |f| f.last.model));
        }
        if !visible(w) {
            kbm::set_active(false);
            if self.layout.is_some() {
                *self = Self::default();
            }
            if w.get_physical_signals().row_count() != 0 {
                w.set_physical_signals(ModelRc::default());
                w.set_physical_more(Default::default());
            }
            if w.get_signals().row_count() != 0 {
                w.set_signals(ModelRc::default());
                w.set_signal_more(Default::default());
            }
            if w.get_output_seen() {
                w.set_output_seen(false);
            }
            if !w.get_signal_source().is_empty() {
                w.set_signal_source("".into());
                w.set_signal_kbm("".into());
            }
            return;
        }
        let (game, mode, local) = (w.get_game_mode(), w.get_mode(), standalone());
        self.reset_context(
            Layout {
                game,
                mode,
                local,
                file: w.get_file(),
            },
            w.get_device(),
            pads.map_or(0, |p| p.source_epoch),
        );
        let width = width(w);
        let now = Instant::now();
        self.physical_tick(w, pads, width, now);
        let relay = live(w);
        let model = expected(w, local);
        let readback = pads.and_then(|p| {
            if !relay {
                None
            } else if game {
                p.steam_preview()
            } else if local || w.get_output_active() {
                p.output_preview(model)
            } else {
                None
            }
        });
        let standby =
            crate::hid::mapped::source_bridge() && !crate::hid::winusb::physical_connected();
        let attached = w.get_physical_count() > 0
            || crate::hid::winusb::physical_connected()
            || (game && readback.is_some())
            || frames.is_some_and(|f| f.last.mapped);
        let enabled = output_enabled(pads.is_some() || frames.is_some(), relay, attached, standby);
        let ready = kbm::set_active(enabled);
        if !relay {
            self.output = History::default();
            self.cursor = 0;
            self.origins = [None; 2];
            self.publish(w, (Evidence::Idle, 0), 0, false, now);
            return;
        }
        let observed = self.apply_pad(Route { model, game, local }, frames, readback, width, now);
        if enabled {
            self.scratch.clear();
            let input = kbm::drain(&mut self.scratch);
            if input.reset {
                self.output.clear_kbm();
                self.origins = [None; 2];
            }
            for (i, stamp) in self.origins.iter_mut().enumerate() {
                if input.origins & (1 << i) != 0 {
                    *stamp = Some(now);
                }
            }
            for event in self.scratch.drain(..) {
                self.output.apply_kbm_event(event, now);
            }
            if input.moved && input.dx == 0 && input.dy == 0 {
                self.output.update_motion(0, 0, true, now);
            } else {
                self.output.apply_mouse_delta(input.dx, input.dy, now);
            }
        } else {
            self.output.clear_kbm();
            self.origins = [None; 2];
        }
        self.publish(w, observed, ready, enabled, now);
    }
}

mod replay;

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
        assert!(
            phys_chips
                .iter()
                .all(|c| c.preview && !c.keyboard && !c.mouse)
        );
        assert_eq!(phys_chips[0].label.as_str(), "×");
        assert_eq!(phys_chips[1].label.as_str(), "L1");
        assert_eq!(phys_chips[2].label.as_str(), "L2");
        assert_eq!(phys_chips[3].label.as_str(), "左摇杆↑");

        // Virtual Controller B in PlayStation, Xbox, and Switch modes:
        let mut out = History::default();
        out.update_virtual_pad(7, 1, keys, [0., -0.9, 0., 0.], 1120, now);
        let ps_chips: Vec<_> = out.render().iter().collect();
        assert_eq!(ps_chips.len(), 4);
        assert!(
            ps_chips
                .iter()
                .all(|c| !c.preview && !c.keyboard && !c.mouse)
        );
        assert_eq!(ps_chips[0].label.as_str(), "PS ×");
        assert_eq!(ps_chips[1].label.as_str(), "PS L1");
        assert_eq!(ps_chips[2].label.as_str(), "PS L2");
        assert_eq!(ps_chips[3].label.as_str(), "PS 左摇杆↑");

        // Switching target model to Xbox clears stale PS chips and emits Xbox labels:
        out.update_virtual_pad(8, 0, keys, [0., 0., 0.9, 0.], 1120, now);
        let xbox_chips: Vec<_> = out.render().iter().collect();
        assert_eq!(xbox_chips.len(), 4);
        assert!(
            xbox_chips
                .iter()
                .all(|c| !c.preview && !c.keyboard && !c.mouse)
        );
        assert_eq!(xbox_chips[0].label.as_str(), "Xbox A");
        assert_eq!(xbox_chips[1].label.as_str(), "Xbox LB");
        assert_eq!(xbox_chips[2].label.as_str(), "Xbox LT");
        assert_eq!(xbox_chips[3].label.as_str(), "Xbox 右摇杆→");

        // Switching target model to Nintendo Switch clears stale Xbox chips and emits NS labels:
        let mut ns_keys = keys;
        ns_keys[4] = true; // -
        ns_keys[6] = true; // +
        out.update_virtual_pad(9, 2, ns_keys, [0.; 4], 1120, now);
        let ns_labels: Vec<_> = out.render().iter().map(|c| c.label.to_string()).collect();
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
        out.apply_kbm_event(
            KbmEvent::Key {
                vk: 0xE7,
                down: true,
            },
            now,
        );
        let chips: Vec<_> = out.render().iter().collect();
        let labels: Vec<_> = chips.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "键盘 W",
                "键盘 R",
                "空格",
                "左 Shift",
                "Tab",
                "回车",
                "Esc",
                "方向键↑"
            ]
        );
        assert!(
            chips
                .iter()
                .all(|c| !c.preview && c.keyboard && !c.mouse && c.held)
        );

        // The observer normalizes a nonspecific release to the held side.
        out.apply_kbm_event(
            KbmEvent::Key {
                vk: 0xA0,
                down: false,
            },
            now,
        );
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
        out.apply_kbm_event(
            KbmEvent::Wheel(WheelDir::Up),
            t0 + Duration::from_millis(10),
        );
        out.apply_kbm_event(
            KbmEvent::Wheel(WheelDir::Down),
            t0 + Duration::from_millis(10),
        );
        out.apply_mouse_delta(-12, -12, t0 + Duration::from_millis(16));

        let chips: Vec<_> = out.render().iter().collect();
        let labels: Vec<_> = chips.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(
            labels,
            ["鼠标左键", "鼠标右键", "滚轮↑", "滚轮↓", "鼠标移动 ↖"]
        );
        assert!(chips.iter().all(|c| !c.preview && !c.keyboard && c.mouse));
        assert!(
            chips[0].held && chips[1].held && !chips[2].held && !chips[3].held && chips[4].held
        );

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
        assert_eq!(m.items.len(), HISTORY_LIMIT);
    }

    #[test]
    fn virtual_pad_disconnect_preserves_recent_kbm_chips_while_layout_change_clears_all() {
        let now = Instant::now();
        let mk_layout = |game: bool| Layout {
            game,
            mode: 0,
            local: false,
            file: "same.vdf".into(),
        };
        let mut monitor = Monitor::default();
        monitor.reset_context(mk_layout(false), "DualShock 4".into(), 0);
        let mut keys = [false; 18];
        keys[0] = true;
        monitor
            .output
            .update_virtual_pad(3, 0, keys, [0.; 4], 1120, now);
        monitor.output.apply_kbm_event(
            KbmEvent::Key {
                vk: b'W' as u16,
                down: true,
            },
            now,
        );
        assert_eq!(monitor.output.items.len(), 2);

        // Losing the virtual pad clears only the virtual gamepad chip, keeping live KBM output.
        monitor.output.clear_virtual_pad();
        assert_eq!(monitor.output.items.len(), 1);
        assert_eq!(monitor.output.items[0].chip.label.as_str(), "键盘 W");

        // Changing layout/mode resets both histories cleanly.
        monitor.reset_context(mk_layout(true), "DualShock 4".into(), 0);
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
    fn a_pixel_per_tick_is_real_mouse_output_and_idles_out() {
        let t = Instant::now();
        let mut history = History::default();
        for n in 0..10 {
            history.apply_mouse_delta(1, 0, t + Duration::from_millis(n * 16));
        }
        assert!(
            history
                .items
                .iter()
                .any(|e| e.chip.mouse && e.chip.held && e.chip.label.ends_with('→'))
        );
        history.apply_mouse_delta(0, 0, t + Duration::from_millis(320));
        assert!(history.items.iter().all(|i| !i.chip.held));
    }

    #[test]
    fn narrow_editor_retains_all_three_sources_when_history_overflows() {
        let now = Instant::now();
        let mut h = History::default();
        let mut keys = [false; 18];
        keys[0] = true;
        h.update_virtual_pad(3, 0, keys, [0.; 4], 1120 - 435, now);
        h.apply_kbm_event(KbmEvent::Key { vk: 87, down: true }, now);
        for t in 1..16 {
            h.apply_kbm_event(
                KbmEvent::Wheel(WheelDir::Up),
                now + Duration::from_millis(t * 50),
            );
        }
        let chips = h.render();
        assert!(chips.iter().any(|c| c.held && c.label == "Xbox A"));
        assert!(chips.iter().any(|c| c.held && c.keyboard));
        assert!(chips.iter().any(|c| c.mouse));
        assert!(chips.iter().all(|c| c.offset + c.size <= 1120 - 435 - 189));
    }

    #[test]
    fn unknown_controller_is_not_playstation_by_default() {
        assert_eq!(physical_mode("XInput Controller"), 0);
        assert_eq!(physical_mode("Joy-Con"), 2);
        assert_ne!(physical_mode("2 个实体手柄"), 1);
        assert_eq!(pad_button_name(2, 17), "截图");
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

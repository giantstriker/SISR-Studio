//! Native view models. Coordinates are logical pixels, also used for pointer hit-testing.
mod access;
mod actions;
mod backup_lists;
mod behavior;
mod components;
mod controller_view;
mod drawer_view;
mod flick_fields;
mod gyro;
mod gyro_extra;
mod gyro_fields;
mod layout_actions;
mod macro_view;
mod maintenance_view;
mod motion;
mod ms_gyro_ui;
mod overlay_view;
mod pad_fields;
mod ps_model;
mod quick_view;
mod region_fields;
mod region_guide;
mod region_pixels;
mod rumble;
mod shell_view;
mod snapshot_panes;
mod stick_fields;
mod templates;

pub(crate) use components::drivers_ready;
use components::{
    HIDHIDE_INSTALLER, USBIP_INSTALLER, hidhide_installed, install_hidhide, install_usbip,
    restart_steam_and_studio, usbip_installed,
};
use crate::{
    pads::NAMES,
    ui::{Studio, Tile},
    *,
};
use slint::{Color, Image, Model};
use std::time::Instant;

const BASE: u32 = 0x171a21;
const SIDE: u32 = 0x1b1f27;
const BG: u32 = 0x0e141b;
const ROW: u32 = 0x232832;
const SURF: u32 = 0x1e232b;
const EDGE: u32 = 0x2a2f38;
const BLUE: u32 = 0x1a9fff;
const CYAN: u32 = 0x66c0f4;
const INK: u32 = 0xe5e9ef;
const DIM: u32 = 0x8f98a0;
const KEY: u32 = 0x3d4450;
const MUTED: u32 = 0x687380;
const WHITE: u32 = 0xffffff;
const INPUT: u32 = 0x12151b;
const GREEN: u32 = 0x75b022;
fn col(rgb: u32) -> Color {
    if rgb == 0 {
        Color::default()
    } else {
        Color::from_argb_encoded(if rgb > 0xffffff {
            rgb
        } else {
            rgb | 0xff000000
        })
    }
}
#[derive(Default)]
struct Frame {
    v: Vec<Tile>,
    w: i32,
    h: i32,
}
impl Frame {
    fn tile(&mut self, x: i32, y: i32, w: i32, h: i32, bg: u32) -> &mut Tile {
        self.v.push(Tile {
            x,
            y,
            w: w.max(1),
            h: h.max(1),
            bg: col(bg),
            pad: -1,
            lane: -2,
            font: 13,
            ink: col(INK),
            ..Default::default()
        });
        self.v.last_mut().unwrap()
    }
    fn boxy(&mut self, x: i32, y: i32, w: i32, h: i32, bg: u32) -> &mut Tile {
        let a = self.tile(x, y, w, h, bg);
        a.radius = 4;
        a.edge = col(EDGE);
        a
    }
    fn text(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        s: impl ToString,
        font: i32,
        c: u32,
    ) -> &mut Tile {
        let a = self.tile(x, y, w, h, 0);
        a.font = font;
        a.ink = col(c);
        a.label = s.to_string().into();
        a
    }
    fn btn(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        s: impl ToString,
        id: impl ToString,
        bg: u32,
    ) -> &mut Tile {
        let a = self.text(x, y, w, h, s, 13, if bg == BLUE { WHITE } else { INK });
        a.radius = 3;
        a.bg = col(bg);
        a.align = 1;
        a.action = id.to_string().into();
        if bg == BLUE {
            a.kind = 5;
            a.bold = true;
        }
        a
    }
    fn icon(&mut self, x: i32, y: i32, w: i32, h: i32, s: &str, id: &str, c: u32) -> &mut Tile {
        let a = self.text(x, y, w, h, s, 14, c);
        a.align = 1;
        a.icon = true;
        a.action = id.into();
        a
    }
    fn dot(&mut self, x: i32, y: i32, c: u32) {
        self.tile(x, y, 6, 6, c).radius = 3;
    }
    fn check(&mut self, x: i32, y: i32, yes: bool, id: &str) {
        let a = self.btn(
            x,
            y,
            16,
            16,
            if yes { "✓" } else { "" },
            id,
            if yes { BLUE } else { INPUT },
        );
        a.edge = col(if yes { BLUE } else { 0x444b57 });
    }
    fn toggle(&mut self, x: i32, y: i32, yes: bool, id: &str) {
        self.btn(x, y, 40, 20, "", id, if yes { BLUE } else { KEY })
            .radius = 10;
        self.tile(
            x + if yes { 23 } else { 3 },
            y + 3,
            14,
            14,
            if yes { WHITE } else { 0xd8dfe5 },
        )
        .radius = 8;
    }
    fn line(&mut self, x: i32, y: i32, x1: i32, y1: i32, active: bool) {
        let l = self.tile(x.min(x1), y.min(y1), (x - x1).abs(), (y - y1).abs(), 0);
        l.kind = 4;
        l.align = (x > x1) as i32;
        l.radius = (y > y1) as i32;
        l.bold = active;
        l.ink = col(if active { BLUE } else { 0x65798d });
        l.font = (y - y1).abs().min(l.w - 18) + 16;
    }
    fn dialog(&mut self, w: i32, h: i32, title: &str) -> (i32, i32) {
        let (x, y) = ((self.w - w) / 2, (self.h - h) / 2);
        self.tile(0, 0, self.w, self.h, 0xaa080b11).action = "dismiss".into();
        self.boxy(x, y, w, h, 0x11171f).action = "block".into();
        self.text(x + 16, y + 7, w - 58, 33, title, 19, WHITE).bold = true;
        self.icon(x + w - 38, y + 4, 34, 31, "\u{e711}", "dismiss", DIM);
        (x, y)
    }
    fn field(&mut self, x: i32, y: i32, w: i32, h: i32) {
        let t = self.boxy(x, y, w, h, INPUT);
        t.kind = 3;
        t.edge = col(0x42576c);
    }
}
// Center each congested run around its anchors while preserving order.
fn leader_rows(mut rows: Vec<i32>, spacing: i32, height: i32) -> Vec<i32> {
    let (top, bottom) = (115, height - 149);
    let gap = spacing.min((bottom - top) / (rows.len() as i32 - 1).max(1));
    let mut blocks: Vec<(i32, i32)> = Vec::new();
    for (i, y) in rows.iter().enumerate() {
        let (mut sum, mut count) = (y - gap * i as i32, 1);
        while let Some(&(prev, n)) = blocks.last() {
            if prev * count <= sum * n { break; }
            blocks.pop();
            sum += prev;
            count += n;
        }
        blocks.push((sum, count));
    }
    let limit = bottom - gap * (rows.len() as i32 - 1);
    let mut i = 0;
    for (sum, n) in blocks {
        let base = (sum / n).clamp(top, limit.max(top));
        for _ in 0..n {
            rows[i] = base + gap * i as i32;
            i += 1;
        }
    }
    rows
}

#[test]
fn leaders_separate_shared_anchors_and_clear_status_bar() {
    for h in [720, 880, 1080] {
        let lanes = leader_rows(vec![400; 14], 6, h);
        assert!(lanes.windows(2).all(|a| a[1] - a[0] >= 6));
        let labels = leader_rows(lanes, 33, h);
        assert!(labels[0] >= 115 && labels[13] <= h - 149);
        assert!(labels.windows(2).all(|a| a[1] - a[0] >= 33));
    }
}

enum Removal {
    File {
        plan: catalog::removal::Plan,
        snapshot: Option<PathBuf>,
    },
    Set {
        id: String,
        name: String,
        version: u64,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CopiedLayout {
    Live(PathBuf),
    Snapshot { snap: PathBuf, file: PathBuf },
}

#[derive(Default)]
pub struct Desk {
    installer: Option<std::thread::JoinHandle<Result<bool, String>>>,
    removal: Option<Removal>,
    timeline: Rc<RefCell<timeline::Timeline>>,
    edit_cmd: String,
    copied: Option<usize>,
    clipboard: Option<CopiedLayout>,
    selected_backup: Option<PathBuf>,
    selected_current: Option<PathBuf>,
    context_set: Option<usize>,
    quick_modifier: usize,
    pending_mode: Rc<std::cell::Cell<Option<(i32,u64)>>>,
    live: Rc<RefCell<steam::Sync>>,
    access: access::Panel,
    native_editor: Option<std::thread::JoinHandle<Result<bool, String>>>,
    scroll: i32,
    motion_choice: String,
    motion_advanced: bool,
    ms_selected_pt: usize,
    ms_calib_open: bool,
    guide: region_guide::Guide,
    menu_scroll: i32,
    popup: String,
    edit: String,
    active: usize,
    sub: usize,
    filter: String,
    group: String,
    folder: i32,
    snap: i32,
    backup_lists: backup_lists::Lists,
    file_scroll: i32,
    current_scroll: i32,
    folder_scroll: i32,
    art: Vec<Image>,
    scaled: RefCell<[Option<(u32, Image)>; 3]>,
    last: String,
    flags: Vec<bool>,
    settings: Preferences,
    snapshots: Vec<catalog::snapshot::Snapshot>,
    files: LayoutFiles,
    destinations: LayoutFiles,
    visible_files: RefCell<LayoutFilter>,
    running_games: Vec<(u32, String)>,
    templates: templates::Dialog,
    snapshot_groups: Vec<(String,String,Vec<usize>)>,
    snapshot_group: usize,
    snapshot_files: Vec<std::path::PathBuf>,
    option: String,
    modifier: usize,
    showing: [i32; 2],
    inline_cursor: bool,
    key_mode: i32,
    preview: Option<Instant>,
    listen: bool,
    menu_xy: (i32, i32),
    selected_menu: usize,
    selected_item: usize,
}

// Keep the pointer outside the menu. Flip each axis independently, then
// clamp again on repaint in case the window was resized with the menu open.
fn context_origin(pointer: (i32, i32), menu: (i32, i32), frame: (i32, i32)) -> (i32, i32) {
    fn axis(at: i32, size: i32, bounds: i32) -> i32 {
        const GAP: i32 = 4;
        let end = (bounds - size - GAP).max(GAP);
        let at = at.clamp(0, bounds.max(0));
        if at + GAP <= end {
            at + GAP
        } else {
            (at - size - GAP).clamp(GAP, end)
        }
    }
    (axis(pointer.0, menu.0, frame.0), axis(pointer.1, menu.1, frame.1))
}

#[test]
fn layout_context_follows_pointer_and_flips_at_each_edge() {
    let frame = (1120, 720);
    // Mapping file, backup file, snapshot file and target game folder.
    for (w, h) in [(274, 128), (227, 128), (227, 98), (227, 38)] {
        let origin = |x, y| context_origin((x, y), (w, h), frame);
        assert_eq!(origin(600, 182), (604, 186));
        assert_eq!(origin(731, 182), (735, 186));
        assert_eq!(origin(1100, 182), (1096 - w, 186));
        assert_eq!(origin(600, 704), (604, 700 - h));
        assert_eq!(origin(1100, 704), (1096 - w, 700 - h));
        assert_eq!(origin(1600, 900), (1116 - w, 716 - h));
    }
}

fn glyph(mode: i32, i: usize) -> &'static str {
    if i >= stick::FIRST {
        return ["↑", "↓", "←", "→"][(i - stick::FIRST) % 4];
    }
    let face = [
        ["A", "B", "X", "Y"],
        ["×", "○", "□", "△"],
        ["B", "A", "Y", "X"],
    ];
    if i < 4 {
        return face[mode as usize][i];
    }
    if mode == 1 {
        [
            "Share", "PS", "Opt", "L3", "R3", "L1", "R1", "↑", "↓", "←", "→", "L2", "R2", "Pad",
        ][i - 4]
    } else if mode == 2 {
        [
            "−", "⌂", "+", "L3", "R3", "L", "R", "↑", "↓", "←", "→", "ZL", "ZR", "Pad",
        ][i - 4]
    } else {
        [
            "Back", "X", "Start", "L3", "R3", "LB", "RB", "↑", "↓", "←", "→", "LT", "RT", "Pad",
        ][i - 4]
    }
}
fn input_title(mode: i32, name: &str) -> String {
    if let Some(i) = NAMES.iter().position(|&s| s == name) {
        let g = glyph(mode, i);
        return match i {
            0 => format!("{g} 键 (确认)"),
            1 => format!("{g} 键 (取消)"),
            2 | 3 => format!("{g} 键"),
            4 => "分享 / 视图键".into(),
            6 => "选项 / 菜单键".into(),
            7..=10 | 15 | 16 => format!("{name} ({g})"),
            _ => name.into(),
        };
    }
    name.into()
}
pub(crate) fn output(o: &str) -> String {
    if o.starts_with("切换到") {
        return o.to_string();
    }
    if let Some((alias, _)) = o.split_once("  /  ") {
        return alias.to_owned();
    }
    let s = o.split(" · ").last().unwrap_or(o);
    match s.to_ascii_lowercase().as_str() {
        "shoulder_left" => "LB",
        "shoulder_right" => "RB",
        "select" => "Back",
        "start" => "Start",
        "joystick_left" => "左摇杆",
        "joystick_right" => "右摇杆",
        "dpad_up" | "dpad_north" => "十字上",
        "dpad_down" | "dpad_south" => "十字下",
        "dpad_left" | "dpad_west" => "十字左",
        "dpad_right" | "dpad_east" => "十字右",
        "trigger_left" => "左扳机",
        "trigger_right" => "右扳机",
        "escape" => "Esc",
        "left" if o.contains("扳机") => "左扳机",
        "right" if o.contains("扳机") => "右扳机",
        "left" => "左键",
        "right" => "右键",
        "middle" => "中键",
        "space" => "空格",
        "enter" => "回车",
        "left_shift" => "左 Shift",
        "left_control" => "左 Ctrl",
        "scroll_up" => "滚轮↑",
        "scroll_down" => "滚轮↓",
        _ => s,
    }
    .into()
}
impl Desk {
    fn paint(&mut self, u: &Studio, p: &Profile) {
        let mut f = Frame {
            w: u.get_frame_w().max(1120),
            h: u.get_frame_h().max(720),
            v: vec![],
        };
        u.set_show_signals(u.get_page() == 0);
        self.shell(&mut f, u);
        if u.get_page() == 0 {
            self.toolbar(&mut f, u);
            self.overview(&mut f, u, p)
        } else {
            self.maintenance(&mut f, u);
        }
        if self.guide.enabled {
            self.guide.values = if self.popup == "group" && self.motion_advanced && u.get_page()==0 {
                motion::region_values(p, u.get_set_index() as usize, &self.group)
            } else { None };
            if self.guide.values.is_none() { self.guide.enabled=false; }
            self.guide.refresh(u);
        }
        if !u.get_layout_loaded() && matches!(self.popup.as_str(), "sets"|"setmenu"|"cursor"|"pickdelete"|"fromset") {
            self.popup.clear();
            self.context_set = None;
        }
        self.overlays(&mut f, u, p);
        u.set_modal(!self.popup.is_empty() || !self.edit.is_empty());
        u.set_block_sync(popup_blocks_live_sync(&self.popup, &self.edit));
        if self.popup == "group" && !self.ms_calib_open && self.edit.is_empty()
            && let Some(max) = self.motion_max(p, u)
            && max > 0
        {
            u.set_vscroll_max(max);
            u.set_vscroll_pos(self.menu_scroll.clamp(0, max));
            u.set_vscroll_view((u.get_frame_h() - 80).max(200));
        } else {
            u.set_vscroll_max(0);
            u.set_vscroll_pos(0);
        }
        u.set_tiles(ModelRc::from(f.v.as_slice()));
    }
}

pub(crate) fn popup_blocks_live_sync(popup: &str, edit: &str) -> bool {
    !edit.is_empty()
        || matches!(
            popup,
            "newlayout"
                | "confirmremove"
                | "files"
                | "filemenu"
                | "onefile"
                | "copy"
                | "pastelive"
                | "pastesnap"
                | "snapgames"
                | "psmodels"
                | "nsmodels"
                | "mode"
                | "pickdelete"
        )
}

fn group_values(k: &str) -> &'static [&'static str] {
    match k {
        "gyro_axis" => &["偏航", "滚转", "偏航与滚转"],
        "gyro_to_2d_conversion_style" => &["偏航", "滚转", "偏航 + 滚转", "本地空间", "玩家空间", "世界空间", "激光指针"],
        "output_joystick" => &[
            "左摇杆 (Left Joystick)",
            "右摇杆 (Right Joystick)",
            "相对鼠标 (Relative Mouse)",
        ],
        "output_trigger" => &[
            "禁用模拟输出",
            "左扳机 (Left Trigger)",
            "右扳机 (Right Trigger)",
        ],
        "adaptive_threshold" => &[
            "简单阈值 (Simple)",
            "快速扳机 (Hair Trigger)",
            "腰射 · 普通",
            "腰射 · 激进",
            "腰射 · 柔和",
            "腰射 · 独占",
        ],
        "layout" => &[
            "8 向重叠 (8-Way Overlap)",
            "8 向无重叠",
            "4 向 (4-Way)",
            "十字门控 (Cross Gate)",
            "径向 (Radial)",
        ],
        "curve_exponent" => &[
            "线性 (Linear)",
            "激进 (Aggressive)",
            "柔和 (Relaxed)",
            "宽 (Wide)",
            "超宽 (Extra Wide)",
            "自定义 (Custom)",
        ],
        "haptic_intensity" => &["关", "低", "中", "高"],
        "deadzone_shape" => &["十字", "圆形", "方形"],
        _ => &[],
    }
}
const CHORD: [(&str, &str); 17] = [
    ("left_bumper", "LB / L1"),
    ("right_bumper", "RB / R1"),
    ("left_trigger", "LT / L2"),
    ("right_trigger", "RT / R2"),
    ("left_stick_click", "L3"),
    ("right_stick_click", "R3"),
    ("button_a", "A / ×"),
    ("button_b", "B / ○"),
    ("button_x", "X / □"),
    ("button_y", "Y / △"),
    ("dpad_north", "十字上"),
    ("dpad_south", "十字下"),
    ("dpad_west", "十字左"),
    ("dpad_east", "十字右"),
    ("button_back", "View / Share"),
    ("button_start", "Menu / Options"),
    ("button_guide", "Guide / PS"),
];
#[link(name = "shell32")]
unsafe extern "system" {
    fn ShellExecuteW(
        owner: *mut std::ffi::c_void,
        verb: *const u16,
        file: *const u16,
        params: *const u16,
        dir: *const u16,
        show: i32,
    ) -> isize;
    fn SHBrowseForFolderW(info: *const BrowseInfo) -> *mut std::ffi::c_void;
    fn SHGetPathFromIDListW(id: *const std::ffi::c_void, path: *mut u16) -> i32;
}
#[link(name = "ole32")]
unsafe extern "system" {
    fn CoTaskMemFree(p: *mut std::ffi::c_void);
}
#[repr(C)]
struct BrowseInfo {
    owner: *mut std::ffi::c_void,
    root: *const std::ffi::c_void,
    display: *mut u16,
    title: *const u16,
    flags: u32,
    callback: usize,
    param: isize,
    image: i32,
}
fn browse() -> Option<String> {
    let title: Vec<_> = "选择目录\0".encode_utf16().collect();
    let mut path = [0u16; 260];
    let mut display = [0u16; 260];
    unsafe {
        let info = BrowseInfo {
            owner: GetActiveWindow(),
            root: std::ptr::null(),
            display: display.as_mut_ptr(),
            title: title.as_ptr(),
            flags: 0x51,
            callback: 0,
            param: 0,
            image: 0,
        };
        let id = SHBrowseForFolderW(&info);
        if id.is_null() {
            return None;
        }
        let ok = SHGetPathFromIDListW(id, path.as_mut_ptr());
        CoTaskMemFree(id);
        if ok == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(
            &path[..path.iter().position(|v| *v == 0)?],
        ))
    }
}
pub fn launch(p: &Path) -> Result<(), String> {
    launch_with(p, None)
}
pub fn launch_with(p: &Path, args: Option<&str>) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    let w = p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let null = std::ptr::null();
    let args = args.map(|s| s.encode_utf16().chain([0]).collect::<Vec<_>>());
    if unsafe {
        ShellExecuteW(
            GetActiveWindow(),
            null,
            w.as_ptr(),
            args.as_ref().map_or(null, |v| v.as_ptr()),
            null,
            1,
        )
    } <= 32
    {
        Err("系统未能打开该项目".into())
    } else {
        Ok(())
    }
}
const BANK: [&str; 4] = [
    "ESCAPE F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12|1 2 3 4 5 6 7 8 9 0 DASH EQUALS BACKSPACE|TAB Q W E R T Y U I O P LEFT_BRACKET RIGHT_BRACKET BACKSLASH|CAPSLOCK A S D F G H J K L SEMICOLON APOSTROPHE ENTER|LEFT_SHIFT Z X C V B N M COMMA PERIOD SLASH RIGHT_SHIFT|LEFT_CONTROL LEFT_ALT SPACE RIGHT_ALT RIGHT_CONTROL LEFT_ARROW UP_ARROW DOWN_ARROW RIGHT_ARROW|INSERT HOME PAGE_UP DELETE END PAGE_DOWN PRINTSCREEN PAUSE",
    "LEFT MIDDLE RIGHT|BACK FORWARD|SCROLL_UP SCROLL_DOWN",
    "A B X Y|shoulder_left shoulder_right TRIGGER_LEFT TRIGGER_RIGHT|JOYSTICK_LEFT JOYSTICK_RIGHT SELECT START|DPAD_LEFT DPAD_UP DPAD_DOWN DPAD_RIGHT",
    "KP_7 KP_8 KP_9 KP_DIVIDE KP_MULTIPLY|KP_4 KP_5 KP_6 KP_MINUS KP_PLUS|KP_1 KP_2 KP_3 KP_0 KP_PERIOD",
];
fn key_index(t: usize, i: usize) -> usize {
    BANK.iter()
        .take(t)
        .map(|s| s.split([' ', '|']).count())
        .sum::<usize>()
        + i
}

fn key_label(k: &str) -> &str {
    match k {
        "ESCAPE" => "Esc",
        "TAB" => "Tab",
        "CAPSLOCK" => "Caps",
        "DASH" | "KP_MINUS" => "-",
        "EQUALS" => "=",
        "BACKSPACE" => "退格",
        "LEFT_BRACKET" => "[",
        "RIGHT_BRACKET" => "]",
        "BACKSLASH" => "\\",
        "SEMICOLON" => ";",
        "APOSTROPHE" => "'",
        "ENTER" => "回车",
        "LEFT_SHIFT" | "RIGHT_SHIFT" => "Shift",
        "LEFT_CONTROL" | "RIGHT_CONTROL" => "Ctrl",
        "LEFT_ALT" | "RIGHT_ALT" => "Alt",
        "SPACE" => "空格",
        "COMMA" => ",",
        "PERIOD" | "KP_PERIOD" => ".",
        "SLASH" | "KP_DIVIDE" => "/",
        "KP_MULTIPLY" => "×",
        "KP_PLUS" => "+",
        "LEFT_ARROW" => "←",
        "UP_ARROW" => "↑",
        "DOWN_ARROW" => "↓",
        "RIGHT_ARROW" => "→",
        "INSERT" => "Ins",
        "HOME" => "Home",
        "END" => "End",
        "PAGE_UP" => "PgUp",
        "DELETE" => "Del",
        "PAGE_DOWN" => "PgDn",
        "PRINTSCREEN" => "PrtSc",
        "PAUSE" => "Pause",
        "LEFT" => "左键",
        "MIDDLE" => "中键",
        "RIGHT" => "右键",
        "BACK" => "侧键1",
        "FORWARD" => "侧键2",
        "SCROLL_UP" => "滚轮 ↑",
        "SCROLL_DOWN" => "滚轮 ↓",
        _ => k.trim_start_matches("KP_"),
    }
}
fn key_rows(t: i32, mode: i32) -> Vec<Vec<(String, usize, i32)>> {
    let mut i = 0;
    BANK[t as usize]
        .split('|')
        .map(|s| {
            s.split_whitespace()
                .map(|k| {
                    let label = if t == 2 {
                        glyph(
                            mode,
                            [0, 1, 2, 3, 9, 10, 15, 16, 7, 8, 4, 6, 13, 11, 12, 14][i],
                        )
                    } else {
                        key_label(k)
                    };
                    let span = match k {
                        "SPACE" => 45,
                        "CAPSLOCK" | "TAB" | "LEFT_CONTROL" | "RIGHT_CONTROL" => 16,
                        "BACKSPACE" | "ENTER" | "LEFT_SHIFT" | "RIGHT_SHIFT" => 20,
                        _ => 10,
                    };
                    let id = key_index(t as usize, i);
                    i += 1;
                    (label.to_owned(), id, span)
                })
                .collect()
        })
        .collect()
}
// Keyboard capture is an editor shortcut for selecting a keyboard output.
fn captured_key(mode: i32, text: &str) -> Option<usize> {
    all_choices(mode).iter().position(|(label, cmd)| {
        cmd.strip_prefix("key_press ")
            .is_some_and(|key| key.eq_ignore_ascii_case(text) || label.eq_ignore_ascii_case(text))
    })
}
#[test]
fn keyboard_capture_never_selects_controller_or_mouse() {
    for mode in 0..3 {
        let choices = all_choices(mode);
        for text in ["A", "B", "X", "Y", "SPACE", "ENTER"] {
            let index = captured_key(mode, text).unwrap();
            assert!(choices[index].1.starts_with("key_press "));
        }
        for (label, _) in &choices {
            if let Some(index) = captured_key(mode, label) {
                assert!(choices[index].1.starts_with("key_press "));
            }
        }
    }
}
fn all_choices(mode: i32) -> Vec<(String, String)> {
    let mut out = vec![];
    for (t, s) in BANK.iter().enumerate() {
        for (k, (label, _, _)) in s
            .split([' ', '|'])
            .zip(key_rows(t as i32, mode).into_iter().flatten())
        {
            let prefix = match t {
                1 if k.starts_with("SCROLL") => "mouse_wheel",
                1 => "mouse_button",
                2 => "xinput_button",
                _ => "key_press",
            };
            out.push((label, format!("{prefix} {k}")));
        }
    }
    out
}
pub fn choices(t: i32) -> Vec<(String, String)> {
    let t = t as usize;
    all_choices(0)[key_index(t, 0)..key_index(t + 1, 0)].to_vec()
}
fn category(n: &str) -> usize {
    if n.contains("方向") || n.contains("dpad") {
        2
    } else if n.contains("扳机") || n.contains("trigger") {
        3
    } else if n.contains("摇杆") || n.contains("joystick") {
        4
    } else if n.contains("触控") || n.contains("trackpad") || n.contains("gyro") {
        5
    } else {
        1
    }
}
fn game_menu_rows(games: &[(u32, String)], current: i32, mut add: impl FnMut(&str, &str)) {
    for (id, title) in games {
        let mark = if *id as i32 == current { "✓ 当前" } else { "切换至" };
        add(&format!("{mark} · {title}  ({id})"), &format!("selectgame:{id}"));
    }
}

#[test]
fn running_game_rows_target_the_id_even_for_duplicate_names() {
    let games = [(12, "同名游戏".into()), (34, "同名游戏".into())];
    for current in [0, 34] {
        let mut rows = Vec::new();
        game_menu_rows(&games, current, |caption, action| {
            rows.push((caption.to_owned(), action.to_owned()));
        });
        assert_eq!(rows[0].1, "selectgame:12");
        assert_eq!(rows[1].1, "selectgame:34");
        assert!(rows[0].0.starts_with("切换至"));
        assert_eq!(rows[1].0.starts_with("✓ 当前"), current == 34);
    }
}

// Only the title shown to the user changes. Keep the actual folder, shortcut
// identity, file name, menu indices and backup manifest intact.
fn display_title(name: &str) -> &str {
    if crate::shortcut::studio_title(name) || name.eq_ignore_ascii_case(crate::PRODUCT_NAME) {
        crate::PRODUCT_NAME
    } else {
        name
    }
}

fn layout_caption(label: &str) -> String {
    match label.split_once("   /   ") {
        Some((name, file)) => format!("{}   /   {file}", display_title(name)),
        None => label.to_owned(),
    }
}

#[test]
fn studio_brand_changes_only_the_catalog_title() {
    for title in ["SteamInput Studio", "Steam Input Studio Rust", "SISR Studio"] {
        assert_eq!(display_title(title), "SISR Studio");
        assert_eq!(
            layout_caption(&format!("{title}   /   SteamInput Studio.vdf")),
            "SISR Studio   /   SteamInput Studio.vdf"
        );
    }
    let other = "SteamInput Studio Tools   /   custom.vdf";
    assert_eq!(layout_caption(other), other);
}

fn group_label(n: &str) -> &'static str {
    if let Some(i) = stick::index(n) {
        return if i < 4 {
            "左摇杆 (Left Joystick)"
        } else {
            "右摇杆 (Right Joystick)"
        };
    }
    match n {
        "左摇杆按下" => "左摇杆 (Left Joystick)",
        "右摇杆按下" => "右摇杆 (Right Joystick)",
        "左扳机" => "左扳机 (Left Trigger)",
        "右扳机" => "右扳机 (Right Trigger)",
        "触控板" => "右触控板 (Right Trackpad)",
        key if key.starts_with("右触控板") => "右触控板 (Right Trackpad)",
        "左肩键" | "右肩键" => "肩键 (Bumpers)",
        "返回" | "菜单" | "主键" => "系统与功能键",
        "左背键" | "右背键" => "背键 (Back Grip)",
        key if key.starts_with("左触控板") => "左触控板 (Left Trackpad)",
        key if key.starts_with("中触控板") => "中触控板 · 整板 (Center Trackpad)",
        _ => match category(n) {
            2 => "十字键 (D-Pad)",
            3 => "扳机 (Triggers)",
            4 => "摇杆 (Joysticks)",
            5 => "触控板 (Trackpad)",
            _ => "四按钮",
        },
    }
}
#[derive(Default)]
struct Preferences {
    steam: String,
    dir: String,
    keep: i32,
    confirm: bool,
    log: String,
}
static PREFS_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn prefs() -> serde_json::Value {
    let _g = PREFS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    fs::read_to_string(root().join("Data/settings.json"))
        .ok()
        .and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_else(|| serde_json::json!({}))
}
fn write_preferences(dir: &Path, value: &serde_json::Value) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join("settings.tmp");
    fs::write(&tmp, value.to_string())
        .and_then(|_| fs::rename(&tmp, dir.join("settings.json")))
        .map_err(|e| e.to_string())
}

fn update_flag(dir: &Path, key: &str, enabled: bool) -> Result<(), String> {
    update_setting(dir,key,enabled.into())
}
pub(super) fn save_rumble(v: serde_json::Value) -> Result<(), String> {
    update_setting(&root().join("Data"),"Rumble",v)
}
pub(crate) fn update_setting(dir: &Path, key: &str, enabled: serde_json::Value) -> Result<(), String> {
    let _g = PREFS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut j = match fs::read_to_string(dir.join("settings.json")) {
        Ok(text) => serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}'))
            .map_err(|e| e.to_string())?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::json!({}),
        Err(e) => return Err(e.to_string()),
    };
    if !j.is_object() {
        return Err("设置文件格式错误，已保留原文件".into());
    }
    j[key] = enabled;
    write_preferences(dir, &j)
}

pub fn remember(u: &Studio, key: &str, enabled: bool) {
    if let Err(e) = update_flag(&root().join("Data"), key, enabled) {
        notify(u, -1, format!("本次选择已生效，但未能保存偏好 · {e}"));
    }
}

#[test]
fn global_switches_survive_restart_and_keep_other_preferences() {
    let dir = std::env::temp_dir().join(format!("studio-flags-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("settings.json");
    update_flag(&dir, "LiveSync", true).unwrap();
    update_flag(&dir, "GameMode", true).unwrap();
    let read = || serde_json::from_str::<serde_json::Value>(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(read()["LiveSync"], true);
    update_flag(&dir, "LiveSync", false).unwrap();
    assert_eq!(read()["LiveSync"], false);
    assert_eq!(read()["GameMode"], true);
    fs::write(&file, "broken").unwrap();
    assert!(update_flag(&dir, "LiveSync", true).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "broken");
    fs::remove_file(file).unwrap();
    fs::remove_dir(dir).unwrap();
}

pub fn backup_dir() -> PathBuf {
    prefs()["BackupDirectory"]
        .as_str()
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .unwrap_or(root().join("Backups"))
}
impl Preferences {
    fn load() -> Self {
        let j = prefs();
        Self {
            steam: catalog::steam().unwrap_or_default().display().to_string(),
            dir: backup_dir().display().to_string(),
            keep: j["Retention"].as_i64().unwrap_or(30).clamp(1, 100) as i32,
            confirm: j["Confirm"].as_bool().unwrap_or(true),
            ..Default::default()
        }
    }
    fn save(&self) -> Result<(), String> {
        let _g = PREFS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut j = fs::read_to_string(root().join("Data/settings.json"))
            .ok()
            .and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_else(|| serde_json::json!({}));
        j["SteamDir"] = self.steam.clone().into();
        j["BackupDirectory"] = self.dir.clone().into();
        j["Retention"] = self.keep.into();
        j["Confirm"] = self.confirm.into();
        write_preferences(&root().join("Data"), &j)
    }
    fn backup(&self) -> PathBuf {
        PathBuf::from(&self.dir)
    }
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetActiveWindow() -> *mut std::ffi::c_void;
    fn ReleaseCapture() -> i32;
    fn GetKeyState(key: i32) -> i16;
    fn GetForegroundWindow() -> *mut std::ffi::c_void;
}
pub fn ask(msg: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let m: Vec<_> = format!("{msg}\0").encode_utf16().collect();
    let t = crate::dialog_title("");
    unsafe {
        MessageBoxW(
            GetActiveWindow(),
            m.as_ptr(),
            t.as_ptr(),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
        ) == IDYES
    }
}
fn open(p: &Path) -> Result<(), String> {
    if !p.is_dir() {
        return Err(format!("目录不存在或无法访问 · {}", p.display()));
    }
    // ShellExecute accepts a directory directly, including spaces and commas.
    // Explorer does not understand Rust's canonical extended-length prefix.
    let full = std::path::absolute(p).map_err(|e| e.to_string())?;
    launch(&shell_directory(&full))
}
fn shell_directory(full: &Path) -> PathBuf {
    let text = full.to_string_lossy();
    if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{unc}"));
    }
    if let Some(local) = text.strip_prefix(r"\\?\") {
        return PathBuf::from(local);
    }
    full.to_owned()
}
#[test]
fn shell_paths_keep_the_exact_layout_directory() {
    for (source, dest) in [
        (r"\\?\D:\Steam Controller Configs\steaminput studio", r"D:\Steam Controller Configs\steaminput studio"),
        (r"\\?\UNC\server\Backups\快照, 1", r"\\server\Backups\快照, 1"),
        (r"D:\Backups\日期\123", r"D:\Backups\日期\123"),
    ] {
        assert_eq!(shell_directory(Path::new(source)), Path::new(dest));
    }
}
type State = Rc<RefCell<Editor>>;
type LayoutFiles = Rc<RefCell<Vec<(String, PathBuf)>>>;
// The mapping menu and its scroll range share a single per-open cache. Keep
// the original catalog index so backup rows and context actions never shift.
#[derive(Default)]
struct LayoutFilter {
    rows: std::collections::HashMap<usize, (PathBuf, i32, bool)>,
}

impl LayoutFilter {
    fn lookup(&self, index: usize, path: &Path, mode: i32) -> Option<bool> {
        self.rows
            .get(&index)
            .filter(|(p, m, _)| p == path && *m == mode)
            .map(|(_, _, visible)| *visible)
    }

    fn visible(&mut self, index: usize, path: &Path, mode: i32) -> bool {
        if let Some(visible) = self.lookup(index, path, mode) {
            return visible;
        }
        let visible = catalog::visible_for_mode(path, mode);
        self.rows.insert(index, (path.to_owned(), mode, visible));
        visible
    }
}

#[test]
fn mapping_menu_keeps_original_indices_and_rejects_stale_rows() {
    let paths = ["训练__Xbox.vdf", "训练__NS.vdf", "训练__PS.vdf"].map(Path::new);
    let mut cache = LayoutFilter::default();
    let indices = paths
        .iter()
        .enumerate()
        .filter_map(|(i, path)| cache.visible(i, path, 1).then_some(i))
        .collect::<Vec<_>>();
    assert_eq!(indices, [0, 1, 2]);
    assert_eq!(cache.lookup(0, paths[0], 1), Some(true));
    assert_eq!(cache.lookup(2, paths[2], 1), Some(true));
    assert_eq!(cache.lookup(2, paths[2], 0), None);
    assert_eq!(cache.lookup(2, paths[1], 1), None);
    assert!(cache.visible(2, paths[1], 2));
    assert_eq!(cache.lookup(2, paths[2], 1), None);
}

enum LayoutChoice {
    Open(usize),
    Snapshot(usize),
    Apply(usize),
    Import,
}

impl LayoutChoice {
    fn applies(&self, current: bool) -> bool {
        match self {
            Self::Open(_) => current,
            Self::Snapshot(_) => false,
            Self::Apply(_) | Self::Import => true,
        }
    }
}

#[test]
fn double_click_applies_only_current_layouts_and_never_snapshots() {
    assert!(LayoutChoice::Open(0).applies(true));
    assert!(!LayoutChoice::Open(0).applies(false));
    for current in [false, true] {
        assert!(!LayoutChoice::Snapshot(0).applies(current));
        assert!(LayoutChoice::Apply(0).applies(current));
        assert!(LayoutChoice::Import.applies(current));
    }
}

fn detach_preview(mut doc: Editor) -> Editor {
    doc.path = None;
    doc.file.push_str("（仅预览）");
    doc
}

#[test]
fn preview_detaches_the_writable_path_but_keeps_the_original_mapping() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/demo.vdf");
    let original = Editor::load(&file).unwrap();
    let text = original.profile.text.clone();
    let preview = detach_preview(original);
    assert!(preview.path.is_none());
    assert_eq!(preview.profile.text, text);
    assert!(preview.file.ends_with("（仅预览）"));
}
fn apply_change(
    u: &Studio,
    state: &State,
    i: usize,
    make: impl FnOnce(&Profile) -> Result<Profile, String>,
) -> Result<(), String> {
    let mut e = state.borrow_mut();
    let next = make(&e.profile)?;
    if next.text != e.profile.text {
        e.apply(u, i, Ok(next), "布局已修改，可撤销");
    }
    Ok(())
}
impl Desk {
    fn detect(&mut self) {
        let steam = Path::new(&self.settings.steam);
        self.flags = vec![
            steam.join("steam.exe").exists(),
            [
                "Engine/sisrcore.dll",
                "Engine/StudioPads.dll",
                "Engine/SDL3.dll",
                "Engine/vcruntime140.dll",
                "Engine/vcruntime140_1.dll",
                USBIP_INSTALLER,
                HIDHIDE_INSTALLER,
            ]
            .iter()
            .all(|s| engine::verified(s).is_ok()),
            usbip_installed() && hidhide_installed(),
            steam.join(".cef-enable-remote-debugging").exists(),
        ];
        self.settings.log = if self.installer.is_some() {
            "正在离线安装驱动…".into()
        } else {
            format!(
                "内置文件 {}    USB/IP {}    HidHide {}",
                if self.flags[1] {
                    "校验通过"
                } else {
                    "异常"
                },
                if usbip_installed() {
                    "已安装"
                } else {
                    "未安装"
                },
                if hidhide_installed() {
                    "已安装"
                } else {
                    "未安装"
                }
            )
        };
    }
    pub fn prepare_access(&mut self, _u: &Studio) {
        // Mapping never implicitly requests administrator privileges.
        if !crate::hid::mapped::source_bridge() {
            self.access.refresh();
        }
    }
    pub fn release_access(&mut self) -> Result<(), String> {
        self.access.release_all()
    }
    // UI smoke fixtures only. Selection always revalidates the real Steam ID.
    pub(super) fn preview_games(&mut self, games: Vec<(u32, String)>) {
        self.running_games = games;
    }
    pub fn paint_now(&mut self, u: &Studio, p: &Profile) {
        self.paint(u, p)
    }
}
// Never auto-start VIIPER KBM emulation; must be manually enabled each session.
static KBM_ENABLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static KBM_BLOCK_REAL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn kbm_enabled() -> bool {
    KBM_ENABLED.load(std::sync::atomic::Ordering::Relaxed)
}

fn set_kbm_enabled(enabled: bool) {
    KBM_ENABLED.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

fn kbm_block_real_enabled() -> bool {
    KBM_BLOCK_REAL.load(std::sync::atomic::Ordering::Relaxed)
}

fn set_kbm_block_real_enabled(enabled: bool) {
    KBM_BLOCK_REAL.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

pub fn shortcut_id() -> Option<String> {
    shortcut::id().map(|n| n.to_string())
}
pub fn ps_choice() -> i32 {
    ps_model::choice()
}
pub fn ns_choice() -> i32 {
    ps_model::ns_choice()
}
fn display_mode(u: &Studio) -> i32 {
    if u.get_game_mode() {
        return crate::pads::detected_physical_mode(u).unwrap_or_else(|| u.get_mode());
    }
    match u.get_target_mode() { n @ 0..=2 => n, _ => u.get_mode() }
}

/// Shared normalized (0..1000, 0..pad_art_height) anchor coordinates used by both
/// the main simple-layout controller diagram (`overview`) and the binding picker modal.
/// Order: [South, East, West, North, Select, Guide, Start, L3, R3, DpadCenter].
fn pad_art_height(mode: i32) -> i32 {
    if mode == 1 { 620 } else { 702 }
}

fn pad_points(mode: i32) -> [(i32, i32); 10] {
    match mode {
        1 => [
            (813, 262),
            (886, 188),
            (741, 188),
            (813, 114),
            (296, 87),
            (500, 332),
            (707, 87),
            (342, 332),
            (658, 332),
            (188, 188),
        ],
        2 => [
            (763, 275),
            (841, 211),
            (686, 211),
            (763, 143),
            (377, 135),
            (570, 211),
            (622, 135),
            (223, 211),
            (631, 349),
            (346, 349),
        ],
        _ => [
            (761, 263),
            (829, 196),
            (691, 196),
            (761, 129),
            (429, 193),
            (500, 95),
            (574, 193),
            (245, 194),
            (634, 346),
            (367, 357),
        ],
    }
}

/// Computes `(artwork_rect, 16_button_rects)` in picker-local coordinates (relative to modal `(x, y)`),
/// mirroring the exact coordinate frame of `overview()` so Xbox / PS / NS buttons align with their artwork.
fn picker_pad_layout(mode: i32) -> ((i32, i32, i32, i32), [(i32, i32, i32, i32); 16]) {
    let cx = 470i32;
    let cy = 366i32;
    let scale = 1.04f64;
    let px = |a: f64| cx + ((a - 280.) * scale).round() as i32;
    let py = |a: f64| cy + ((a - 190.) * scale).round() as i32;
    let sx = |n: i32| px(56. + 0.448 * n as f64);
    let sy = |n: i32| py(64. + 0.448 * n as f64);
    let p = pad_points(mode);
    let art_x = sx(0);
    let art_y = sy(0);
    let art_w = sx(1000) - art_x;
    let art_h = sy(pad_art_height(mode)) - art_y;
    let dpad_off = 52;
    let centers = [
        (sx(p[0].0), sy(p[0].1)),              // 0: South (A / × / B)
        (sx(p[1].0), sy(p[1].1)),              // 1: East  (B / ○ / A)
        (sx(p[2].0), sy(p[2].1)),              // 2: West  (X / □ / Y)
        (sx(p[3].0), sy(p[3].1)),              // 3: North (Y / △ / X)
        (px(158.), py(51.)),                   // 4: LB / L1 / L
        (px(402.), py(51.)),                   // 5: RB / R1 / R
        (px(158.), py(24.)),                   // 6: LT / L2 / ZL
        (px(402.), py(24.)),                   // 7: RT / R2 / ZR
        (sx(p[7].0), sy(p[7].1)),              // 8: L3
        (sx(p[8].0), sy(p[8].1)),              // 9: R3
        (sx(p[4].0), sy(p[4].1)),              // 10: Select / Share / −
        (sx(p[6].0), sy(p[6].1)),              // 11: Start / Opt / +
        (sx(p[9].0 - dpad_off), sy(p[9].1)),   // 12: D-pad Left
        (sx(p[9].0), sy(p[9].1 - dpad_off)),   // 13: D-pad Up
        (sx(p[9].0), sy(p[9].1 + dpad_off)),   // 14: D-pad Down
        (sx(p[9].0 + dpad_off), sy(p[9].1)),   // 15: D-pad Right
    ];
    let mut rects = [(0, 0, 0, 0); 16];
    for (i, (tx, ty)) in centers.into_iter().enumerate() {
        let (ww, hh) = if (4..8).contains(&i) {
            (80, 24)
        } else if (8..10).contains(&i) {
            (38, 38)
        } else if (10..12).contains(&i) {
            let sw = match mode {
                1 => 50,
                2 => 38,
                _ => 48,
            };
            (sw, 24)
        } else if i >= 12 {
            (24, 24)
        } else {
            (30, 30)
        };
        rects[i] = (tx - ww / 2, ty - hh / 2, ww, hh);
    }
    ((art_x, art_y, art_w, art_h), rects)
}

#[test]
fn picker_pad_buttons_align_and_never_overlap_for_all_three_controllers() {
    for mode in 0..=2 {
        let ((ax, ay, aw, ah), rects) = picker_pad_layout(mode);
        assert!(ax > 1 && ax + aw < 939, "mode {mode} art X out of bounds");
        assert!(ay > 144 && ay + ah < 585, "mode {mode} art Y out of bounds");
        for (i, &(x0, y0, w0, h0)) in rects.iter().enumerate() {
            assert!(
                x0 >= 10 && x0 + w0 <= 930 && y0 >= 150 && y0 + h0 <= 580,
                "mode {mode} button {i} out of modal bounds: {:?}",
                (x0, y0, w0, h0)
            );
            for (j, &(x1, y1, w1, h1)) in rects.iter().enumerate().skip(i + 1) {
                let overlap = x0 < x1 + w1 && x0 + w0 > x1 && y0 < y1 + h1 && y0 + h0 > y1;
                assert!(
                    !overlap,
                    "mode {mode} buttons {i} and {j} overlap: {:?} vs {:?}",
                    (x0, y0, w0, h0),
                    (x1, y1, w1, h1)
                );
            }
        }
        // Asymmetric controllers (Xbox=0, Switch=2) must place L3 ABOVE D-pad,
        // while symmetric PS (1) places D-pad ABOVE L3.
        let l3_cy = rects[8].1 + rects[8].3 / 2;
        let dpad_cy = (rects[13].1 + rects[14].1 + rects[14].3) / 2;
        if mode == 1 {
            assert!(dpad_cy < l3_cy, "PS D-pad should sit above L3");
        } else {
            assert!(l3_cy < dpad_cy, "mode {mode} L3 should sit above D-pad");
        }
    }
}
fn selected_output(u: &Studio) -> i32 {
    crate::ps::wanted(display_mode(u)) + 1
}
fn signature(u: &Studio) -> String {
    format!(
        "{:?}{:?}{}{}{}{}{}",
        (
            u.get_frame_w(),
            u.get_frame_h(),
            u.get_page(),
            (u.get_mode(), u.get_target_mode(), crate::ps::model(), crate::ps::ns_model(), crate::hid::kbm_guard::remaining_secs()),
            u.get_set_index(),
            u.get_selected(),
            (u.get_gyro(), u.get_gyro_available())
        ),
        (
            u.get_dirty(),
            u.get_running(),
            (
                u.get_output_active(),
                u.get_output_stage(),
                u.get_virtual_model(),
                u.get_virtual_readback(),
                u.get_physical_count(),
                u.get_paused(),
                u.get_stopping(),
                (
                    crate::hid::mapped::source_bridge(),
                    crate::hid::mapped::started(),
                    crate::hid::winusb::output_ready(),
                    crate::hid::winusb::physical_connected(),
                    crate::hid::winusb::physical_label(),
                    crate::hid::switcher::taking(),
                    crate::hid::switcher::restoring(),
                    crate::hid::switcher::transitioning(),
                    crate::hid::switcher::active_shield_mode() as u8,
                    crate::hid::switcher::shield_mode() as u8,
                )
            ),
            (u.get_syncing(), u.get_sync_result()),
            u.get_game_mode(),
            u.get_rows().row_count()
        ),
        u.get_file(),
        u.get_device(),
        u.get_game(),
        u.get_input_name(),
        u.get_status()
    )
}
// Cancel the Slint grab without manufacturing a click, menu action or macro drop.
pub(crate) fn cancel_pointer(w: &Studio) {
    w.window()
        .dispatch_event(slint::platform::WindowEvent::PointerExited);
    w.invoke_cancel_interaction();
}
pub fn wire(
    w: &Studio,
    state: State,
    timeline: Rc<RefCell<timeline::Timeline>>,
    live: Rc<RefCell<steam::Sync>>,
    files: LayoutFiles,
    destinations: LayoutFiles,
    pending_mode: Rc<std::cell::Cell<Option<(i32,u64)>>>,
) -> (Rc<RefCell<Desk>>, slint::Timer) {
    let base = catalog::steam()
        .unwrap_or_default()
        .join("steamui/images/controller");
    let art = [("x360", "xbox"), ("ps4", "ps"), ("switch_pro", "switch")]
        .map(|(model, alt)| {
            Image::load_from_path(&base.join(format!("controller_config_controller_{model}.png")))
                .or_else(|_| Image::load_from_path(&root().join(format!("assets/{alt}.png"))))
                .unwrap_or_default()
        })
        .to_vec();
    let mut d = Desk {
        pending_mode,
        destinations,
        files,
        live,
        art,
        settings: Preferences::load(),
        timeline,
        snap: -1,
        ..Desk::default()
    };
    d.detect();
    if !w.get_game_mode() && (!usbip_installed() || !hidhide_installed()) {
        notify(
            w,
            0,
            "检测到未安装 USB/IP 或 HidHide 驱动，请前往「组件管理」一键离线安装（无需联网）",
        );
    }
    d.access.refresh();
    // Never leave the editor open on the internal `_studio_physical.vdf` mirror file.
    if state
        .borrow()
        .path
        .as_ref()
        .and_then(|p| p.file_stem())
        .and_then(|s| s.to_str())
        .is_some_and(|stem| stem.eq_ignore_ascii_case("_studio_physical"))
    {
        if let Some(p) = catalog::preferred(w.get_game_mode()) {
            if let Ok(next) = crate::Editor::load(&p) {
                let mut ed = state.borrow_mut();
                *ed = next;
                ed.draw(w, 0);
            }
        }
    }
    d.paint(w, &state.borrow().profile);
    let desk = Rc::new(RefCell::new(d));
    let d = desk.clone();
    let st = state.clone();
    let weak = w.as_weak();
    w.on_operate(move |id, mouse| {
        let Some(u) = weak.upgrade() else { return };
        let Ok(mut desk) = d.try_borrow_mut() else {
            return;
        };

        if let Err(e) = desk.action(&u, &st, id.as_str(), mouse) {
            let action = id.split(':').next().unwrap_or_default();
            match action {
                "savechanges" | "rumb" | "psmodel" | "gyrokey" | "gyrobehavior" => notify(&u, -1, e),
                a if a.starts_with('q') || a.starts_with("access") => {
                    notify(&u, -1, e)
                }
                "delset" => notify(&u, -1, format!("无法删除操作集 · {e}")),
                "trash" | "confirmdelete" => notify(&u, -1, format!("删除失败 · {e}")),
                "native" | "openlayoutdir" | "reveal" | "revealbackup" => notify(&u, -1, e),
                "pick" | "layout" | "snapfile" | "import" | "applyfile" | "create" | "selectgame" | "game" | "global" => {
                    notify(&u, -1, format!("切换配置失败 · {e}"))
                }
                _ => u.set_status(e.into()),
            }
        }

        desk.last = signature(&u);
        desk.paint(&u, &st.borrow().profile);
    });
    let d = desk.clone();
    let st = state.clone();
    let weak = w.as_weak();
    w.on_drop_index({
        let weak = w.as_weak();
        move |lane, seq, x| {
            let Some(u) = weak.upgrade() else { return seq };
            let mut dest = seq;
            for a in u
                .get_tiles()
                .iter()
                .filter(|a| a.kind == 6 && a.lane == lane)
            {
                let center = a.x + a.w / 2;
                if a.seq > seq && x >= center {
                    dest = dest.max(a.seq)
                }
                if a.seq < seq && x <= center {
                    dest = dest.min(a.seq)
                }
            }
            dest
        }
    });
    w.on_drag(move |lane, seq, dest| {
        if let Some(u) = weak.upgrade() {
            u.invoke_macro_action(7, lane);
            u.invoke_macro_action(6, seq);
            if seq != dest {
                u.invoke_macro_action(8, dest)
            }
            d.borrow_mut().paint(&u, &st.borrow().profile)
        }
    });
    let d = desk.clone();
    let st = state.clone();
    let weak = w.as_weak();
    w.on_vscroll_changed(move |pos| {
        if let Some(u) = weak.upgrade() {
            let mut d = d.borrow_mut();
            if d.popup == "group" && !d.ms_calib_open && d.edit.is_empty() {
                let Ok(e) = st.try_borrow() else { return };
                let max = d.motion_max(&e.profile, &u).unwrap_or(0);
                let next = pos.clamp(0, max);
                if d.menu_scroll != next {
                    d.menu_scroll = next;
                    d.motion_choice.clear();
                    d.paint(&u, &e.profile);
                }
            }
        }
    });
    let d = desk.clone();
    let st = state.clone();
    let weak = w.as_weak();
    w.on_scrolled(move |x, y, dy| {
        if let Some(u) = weak.upgrade() {
            let mut d = d.borrow_mut();
            if !d.edit.is_empty() || d.ms_calib_open {
                return;
            }
            if !d.popup.is_empty() {
                let step = match d.popup.as_str() {
                    "group" | "props" => 100,
                    _ => 30,
                };
                let max = match d.popup.as_str() {
                    "props" => (1300 - u.get_frame_h()).max(0),
                    "group" => d.motion_max(&st.borrow().profile,&u).unwrap_or_else(||(advanced::controls(&d.group).len() as i32 * 74 + 510 - u.get_frame_h()).max(0)),
                    "sets" | "pair" | "target" | "fromset" | "pickdelete" => {
                        let extra = match d.popup.as_str() {
                            "sets" => 7,
                            "target" => 1,
                            "fromset" => -1,
                            _ => 0,
                        };
                        (u.get_sets().row_count() as i32 + extra - (u.get_frame_h() - 140) / 30)
                            .max(0)
                            * 30
                    }
                    "qlink" => {
                        (st.borrow().profile.menus().len() as i32 - (u.get_frame_h() - 140) / 30)
                            .max(0)
                            * 30
                    }
                    "mode" => (d.running_games.len() as i32 + 2 - (u.get_frame_h() - 140) / 30)
                        .max(0)
                        * 30,
                    "files" => {
                        (u.get_catalog()
                            .iter()
                            .enumerate()
                            .filter(|(i, s)| d.visible_layout(&u, *i, s))
                            .count() as i32
                            + 4 + d.running_games.len() as i32
                            - (u.get_frame_h() - 140) / 30)
                            .max(0)
                            * 30
                    }
                    "snapgames" => (d.snapshot_groups.len() as i32 - (u.get_frame_h()-140)/30).max(0)*30,
                    _ => 0,
                };

                d.menu_scroll = (d.menu_scroll + dy * step).clamp(0, max);
            } else if u.get_page() == 2 {
                let height = u.get_frame_h();
                let [(x0, nav), (x1, live), (x2, manual), (x3, saved)] =
                    backup_lists::columns(u.get_frame_w());
                let mid = backup_lists::middle(height);
                if !(117..height - 45).contains(&y) {
                    return;
                }
                let scroll = |old: i32, total: usize, visible: usize| {
                    let max = total.saturating_sub(visible) as i32;
                    (old.clamp(0, max) + dy * 2).clamp(0, max)
                };
                let visible = backup_lists::capacity(height);
                if (x0..x0 + nav).contains(&x) {
                    if y >= mid {
                        d.backup_lists.wheel_deleted(height, dy);
                    } else {
                        d.folder_scroll = scroll(d.folder_scroll, u.get_folders().row_count(),
                            ((mid - 169) / 33).max(1) as usize);
                    }
                } else if (x1..x1 + live).contains(&x) {
                    d.current_scroll = scroll(d.current_scroll, d.current_indices(&u).len(), visible);
                } else if (x2..x2 + manual).contains(&x) {
                    d.backup_lists.wheel_upper(height, dy);
                } else if (x3..x3 + saved).contains(&x) {
                    d.file_scroll = scroll(d.file_scroll, d.snapshot_indices().len(), visible);
                }
            } else {
                let max = if u.get_timeline() {
                    u.get_blocks().row_count() as i32 * 90
                } else {
                    (u.get_rows().row_count() as i32 + 20) * 62
                };
                d.scroll = (d.scroll + dy * 54).clamp(0, max)
            }
            d.paint(&u, &st.borrow().profile)
        }
    });
    let weak = w.as_weak();
    let d = desk.clone();
    w.on_capture(move |s| {
        let Some(u) = weak.upgrade() else {
            return false;
        };
        if !d.borrow().listen {
            return false;
        }
        let text = match s.as_str() {
            " " => "SPACE",
            "\n" | "\r" => "ENTER",
            "\t" => "TAB",
            _ => s.as_str(),
        }
        .to_ascii_uppercase();
        if let Some(n) = captured_key(u.get_mode(), &text) {
            u.invoke_operate(format!("key:{n}").into(), 0)
        }
        true
    });
    let title = w.as_weak();
    w.on_title_drag(move || {
        let weak = title.clone();
        // The TouchArea only grabs after its down handler returns. Cancel it
        // before entering Windows' non-client move loop, which consumes button-up.
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            let Some(u) = weak.upgrade() else { return };
            if u.get_pointer_owner() != 1 {
                return;
            }
            cancel_pointer(&u);
            unsafe {
                let win = GetActiveWindow();
                if !win.is_null() && win == GetForegroundWindow() && GetKeyState(1) < 0 {
                    ReleaseCapture();
                    windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(win, 0xa1, 2, 0);
                }
            }
        });
    });
    let weak = w.as_weak();
    let d = desk.clone();
    let timer = slint::Timer::default();
    let mut painted = 0;
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(90),
        move || {
            let Some(u) = weak.upgrade() else { return };
            let button = u.get_pointer_owner();
            if button != 0 {
                // GetKeyState reflects events processed by this UI thread.
                // Do not replace the pressed tile model during a real drag.
                if unsafe {
                    !GetActiveWindow().is_null()
                        && GetActiveWindow() == GetForegroundWindow()
                        && GetKeyState(button) < 0
                } {
                    return;
                }
                cancel_pointer(&u);
            }
            let Ok(mut d) = d.try_borrow_mut() else {
                return;
            };
            if d.guide.enabled { d.guide.refresh(&u); }
            if d.native_editor.as_ref().is_some_and(|job| job.is_finished()) {
                match d.native_editor.take().unwrap().join() {
                    Ok(Ok(true)) => u.set_status("已请求 Steam 打开当前手柄布局".into()),
                    Ok(Ok(false)) => notify(&u, 0, "已请求打开 Steam 布局，请在 Steam 中确认手柄选择"),
                    Ok(Err(e)) => notify(&u, -1, e),
                    Err(_) => notify(&u, -1, "Steam 布局窗口请求中断"),
                }
            }
            if d.installer.as_ref().is_some_and(|t| t.is_finished()) {
                let result = d
                    .installer
                    .take()
                    .unwrap()
                    .join()
                    .unwrap_or_else(|_| Err("安装任务异常退出".into()));
                d.detect();
                let ok_done = result.is_ok();
                let msg = match result {
                    Err(e) => e,
                    Ok(true) => "组件安装完成，建议重启生效。".into(),
                    Ok(false) if d.flags[1..3].iter().all(|&b| b) => {
                        "组件安装完成，检测通过。".into()
                    }
                    Ok(false) => format!("组件安装完成。{}", d.settings.log),
                };
                u.set_status(msg.clone().into());
                if ok_done
                    && ask(
                        "组件已安装/重装完成。\n\n需要重启 Steam 并重新启动 SISR Studio 以使驱动立即生效。\n是否现在自动重启 Steam 并重启本软件？",
                    )
                {
                    restart_steam_and_studio();
                    std::process::exit(0);
                }
                d.settings.log = msg;
                d.last.clear();
            }
            let (access_changed, poll_action) = d.access.poll(&u);
            if access_changed {
                d.last.clear();
            }
            match poll_action {
                access::PollAction::None => {}
                access::PollAction::ScrubSyncOnly => {
                    d.live.borrow_mut().scrub_for_mode_switch();
                }
                access::PollAction::RestartOutputAndSync => {
                    d.live.borrow_mut().scrub_for_mode_switch();
                    if !u.get_game_mode() {
                        if u.get_paused() {
                            u.set_paused(false);
                        }
                        let weak_gate = u.as_weak();
                        std::thread::spawn(move || {
                            if let Err(e) = crate::steam::output_gate(false) {
                                let _ = weak_gate.upgrade_in_event_loop(move |u| {
                                    notify(&u, -1, format!("恢复 Steam 输入状态未确认 · {e}"));
                                });
                            }
                        });
                        if !u.get_running() && !u.get_stopping() {
                            u.invoke_toggle();
                        }
                    }
                    if let Ok(ed) = state.try_borrow()
                        && let Some(path) = ed.path.as_ref()
                    {
                        d.live.borrow_mut().send(&u, path, ed.version);
                    }
                }
                access::PollAction::FollowupSync => {
                    if !u.get_game_mode()
                        && !u.get_paused()
                        && !u.get_running()
                        && !u.get_stopping()
                        && !crate::hid::switcher::blocks_output()
                    {
                        u.invoke_toggle();
                    }
                    if let Ok(ed) = state.try_borrow()
                        && let Some(path) = ed.path.as_ref()
                    {
                        d.live.borrow_mut().send(&u, path, ed.version);
                    }
                }
            }
            let mut sig = signature(&u);
            if u.get_page() == rumble::PAGE { sig.push_str(&crate::rumble::status()); }
            if d.ms_calib_open {
                sig.push_str(&format!("|mscal:{}", crate::motion_ms::calib_tick()));
            }
            let Ok(e) = state.try_borrow() else { return };
            if (painted != e.version || d.last != sig || d.preview.is_some() )
                && d.edit.is_empty()
                && d.popup != "picker"
            {
                if d.preview.is_some_and(|t| t.elapsed().as_millis() > 2600) {
                    d.preview = None
                }
                d.last = sig;
                painted = e.version;
                d.paint(&u, &e.profile)
            }
        },
    );
    (desk, timer)
}

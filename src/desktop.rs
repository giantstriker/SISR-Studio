//! Native view models. Coordinates are logical pixels, also used for pointer hit-testing.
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
#[derive(Default)]
pub struct Desk {
    timeline: Rc<RefCell<timeline::Timeline>>,
    edit_cmd: String,
    copied: Option<usize>,
    live: Rc<RefCell<steam::Sync>>,
    access: hid::Access,
    advanced: bool,
    tab: usize,
    scroll: i32,
    menu_scroll: i32,
    bound: bool,
    popup: String,
    edit: String,
    active: usize,
    sub: usize,
    filter: String,
    group: String,
    folder: i32,
    snap: i32,
    snap_scroll: i32,
    file_scroll: i32,
    folder_scroll: i32,
    art: Vec<Image>,
    scaled: RefCell<[Option<(u32, Image)>; 3]>,
    last: String,
    flags: Vec<bool>,
    settings: Preferences,
    snapshots: Vec<std::path::PathBuf>,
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
            9 | 10 | 15 | 16 => format!("{name} ({g})"),
            _ => name.into(),
        };
    }
    name.into()
}
fn output(o: &str) -> String {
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
    fn shell(&self, f: &mut Frame, u: &Studio) {
        let (w, h) = (f.w, f.h);
        f.tile(0, 0, w, 44, BASE).action = "title".into();
        f.tile(0, 44, w, 1, EDGE);
        f.tile(0, 45, 188, h - 74, SIDE);
        f.tile(188, 45, 1, h - 74, EDGE);
        f.boxy(15, 9, 26, 26, 0x133549).edge = col(BLUE);
        f.icon(15, 9, 26, 26, "\u{e7fc}", "", CYAN).font = 16;
        f.text(51, 0, 179, 44, crate::PRODUCT_NAME, 13, WHITE).bold = true;
        f.btn(231, 15, 37, 15, "INPUT", "", ROW).font = 9;
        let game = u.get_game_mode();
        let running = u.get_running();
        let mut px = w - 225;
        for (i, g) in [
            "\u{e921}",
            if u.window().is_maximized() {
                "\u{e923}"
            } else {
                "\u{e922}"
            },
            "\u{e8bb}",
        ]
        .iter()
        .enumerate()
        {
            f.icon(
                w - 126 + i as i32 * 42,
                0,
                42,
                44,
                g,
                ["min", "max", "quit"][i],
                DIM,
            )
            .font = 11;
        }
        if !game {
            f.btn(
                px - 3,
                8,
                90,
                28,
                if running {
                    "■  停止输出"
                } else {
                    "▶  启动输出"
                },
                "output",
                if running { 0xde452c } else { 0x609712 },
            )
            .bold = true;
            px -= 96;
        }
        f.btn(
            px,
            8,
            84,
            28,
            if game {
                "游戏模式  ▼"
            } else {
                "全局模式  ▼"
            },
            "mode",
            KEY,
        );
        f.icon(px - 40, 6, 34, 32, "\u{e72c}", "refresh", DIM);
        px -= 55;
        let ready = self.flags.iter().all(|b| *b);
        for (s, ok, act) in [
            (if ready { "组件就绪" } else { "待配置" }, ready, "nav:4"),
            (
                if u.get_output_active() {
                    "正在输出"
                } else if running {
                    "等待手柄"
                } else {
                    "输出已停止"
                },
                u.get_output_active(),
                "output",
            ),
            (
                if self.flags.first() == Some(&true) {
                    "Steam 已安装"
                } else {
                    "未找到 Steam"
                },
                self.flags.first() == Some(&true),
                "refresh",
            ),
        ] {
            if game && act == "output" {
                continue;
            }
            let len = match act {
                "nav:4" => 78,
                "refresh" => 94,
                _ => 95,
            };
            px -= len;
            f.boxy(px, 10, len, 25, ROW).action = act.into();
            f.dot(px + 10, 19, if ok { 0xa5d332 } else { MUTED });
            f.text(px + 22, 10, len - 23, 25, s, 11, WHITE);
            px -= 8;
        }
        f.text(16, 53, 165, 25, "控制器配置", 11, DIM);
        f.tile(15, 167, 159, 1, EDGE);
        f.text(16, 173, 165, 23, "系统与维护", 11, DIM);
        for (i, (name, icon, y)) in [
            ("按键映射", "\u{e7fc}", 79),
            ("手柄访问", "\u{ea18}", 117),
            ("配置备份", "\u{e74e}", 198),
            ("应用设置", "\u{e713}", 236),
            ("组件管理", "\u{e896}", 274),
        ]
        .iter()
        .enumerate()
        {
            let sel = u.get_page() == i as i32;
            f.tile(0, *y, 188, 38, if sel { 0x323a47 } else { SIDE })
                .action = format!("nav:{i}").into();
            if sel {
                f.tile(1, y + 5, 3, 28, BLUE).radius = 1;
            }
            let c = if sel { WHITE } else { DIM };
            f.icon(9, *y, 27, 38, icon, "", c);
            f.text(41, *y, 139, 38, name, 13, c).bold = sel;
        }
        let d = u.get_device();
        let online = !d.is_empty() && !d.starts_with('0');
        f.boxy(11, h - 87, 167, 48, ROW);
        f.dot(22, h - 74, if online { GREEN } else { MUTED });
        f.text(
            35,
            h - 82,
            139,
            21,
            if online {
                d.split("  ·  ").last().unwrap_or(&d)
            } else {
                "等待手柄连接"
            },
            11,
            if online { WHITE } else { DIM },
        );
        f.text(
            35,
            h - 63,
            139,
            17,
            if online {
                "手柄已连接"
            } else {
                "正在检测手柄"
            },
            11,
            MUTED,
        );
        f.tile(0, h - 29, w, 29, BASE);
        f.tile(0, h - 29, w, 1, EDGE);
        f.dot(15, h - 18, if u.get_dirty() { 0xf1a742 } else { MUTED });
        f.text(
            28,
            h - 29,
            w - 280,
            29,
            format!("{}   ·   {}", u.get_status(), u.get_file()),
            11,
            DIM,
        );
        for (x, t, label, act) in [
            (238, "Ctrl+S", "保存", "apply"),
            (154, "Ctrl+Z", "撤销", "undo"),
            (71, "Esc", "关闭", "escape"),
        ] {
            let wide = if x == 71 { 25 } else { 44 };
            f.btn(w - x, h - 22, wide, 16, t, act, ROW).font = 10;
            f.text(w - x + wide + 5, h - 29, 32, 29, label, 11, MUTED);
        }
    }
    fn toolbar(&self, f: &mut Frame, u: &Studio) {
        let w = f.w;
        f.tile(189, 45, w - 189, 51, BASE);
        f.tile(189, 96, w - 189, 1, EDGE);
        let game = u.get_game_mode();
        let locating = game && (u.get_game() == "Steam" || u.get_game().is_empty());
        let name = if locating {
            "正在检测游戏".into()
        } else if game {
            u.get_game()
        } else {
            "SteamInput Studio".into()
        };
        let xx = if w < 1280 {
            125
        } else if game {
            132
        } else {
            208
        };
        f.boxy(201, 53, xx, 36, SURF).action = "files".into();
        f.dot(
            211,
            67,
            if u.get_dirty() {
                0xf1a742
            } else if locating {
                MUTED
            } else {
                GREEN
            },
        );
        f.text(227, 55, xx - 31, 18, name, 12, WHITE).bold = true;
        f.text(
            227,
            72,
            xx - 30,
            16,
            if locating {
                "等待游戏启动".to_owned()
            } else {
                format!(
                    "{} · {}",
                    ["Xbox 360", "DualShock 4 (PS4)", "Switch Pro"][u.get_mode() as usize],
                    u.get_file()
                )
            },
            10,
            CYAN,
        );
        let x = 209 + xx;
        f.boxy(x, 54, 112, 34, 0x10141a);
        for (i, (k, dx, dw)) in [("Xbox", 3, 43), ("PS", 47, 30), ("NS", 78, 31)]
            .iter()
            .enumerate()
        {
            let sel = u.get_mode() == i as i32;
            f.btn(
                x + dx,
                58,
                *dw,
                26,
                k,
                format!("skin:{i}"),
                if sel { BLUE } else { ROW },
            )
            .ink = col(if sel { WHITE } else { DIM });
        }
        f.btn(x + 119, 57, 54, 28, "陀螺仪", "gyro", KEY);
        let pos = w - if u.get_syncing() { 524 } else { 581 };
        let left = x + 183;
        let width = (pos - left - 39).clamp(64, 137);
        let n = u
            .get_sets()
            .row_data(u.get_set_index() as usize)
            .unwrap_or_default();
        let caption = if width >= 126 {
            format!("操作集 · {n}  ▼")
        } else {
            format!("{n} ▼")
        };
        f.btn(left, 57, width, 28, caption, "sets", KEY).font = 12;
        f.icon(left + width + 6, 57, 29, 28, "\u{e713}", "cursor", INK)
            .bg = col(KEY);
        let pos = pos.max(left + width + 42);
        f.boxy(pos, 55, 142, 32, 0x10141a);
        for (i, t) in ["简易布局", "进阶布局"].iter().enumerate() {
            let active = (i == 1) == self.advanced;
            f.btn(
                pos + 3 + i as i32 * 68,
                58,
                68,
                26,
                t,
                format!("view:{i}"),
                if active { BLUE } else { ROW },
            )
            .font = 12;
        }
        let mut k = pos + 150;
        if k + 342 <= w {
            f.btn(
                k,
                57,
                85,
                28,
                if u.get_syncing() {
                    "同步已开启"
                } else if u.get_dirty() {
                    "待保存"
                } else {
                    "手动模式"
                },
                "sync",
                ROW,
            )
            .radius = 14;
            k += 90;
        }
        f.toggle(k, 61, u.get_syncing(), "sync");
        f.text(k + 47, 56, 55, 29, "实时同步", 12, WHITE);
        k += 102;
        if k + 105 < w {
            f.icon(k, 56, 30, 30, "\u{e7a7}", "undo", DIM);
            f.icon(k + 32, 56, 30, 30, "\u{e7a6}", "redo", DIM);
            f.btn(k + 65, 57, 43, 28, "恢复", "revert", ROW).font = 12;
            k += 116;
        }
        if !u.get_syncing() && k + 80 <= w {
            f.btn(k, 57, 70, 28, "应用改动", "apply", BLUE).font = 12;
        }
        f.btn(w - 36, 57, 31, 28, "···", "more", BASE);
    }

    // Keep thin outlines visible when the full-resolution PNG is reduced to a small preview.
    fn artwork(&self, mode: usize, width: u32) -> Image {
        let original = &self.art[mode];
        if width == 0 || width >= original.size().width {
            return original.clone();
        }
        let mut cache = self.scaled.borrow_mut();
        if let Some((last, buffer)) = &cache[mode] {
            if width == *last {
                return buffer.clone();
            }
        }
        let Some(src) = original.to_rgba8_premultiplied() else {
            return original.clone();
        };
        let sw = src.width() as usize;
        let sh = src.height() as usize;
        let dw = width as usize;
        let dh = ((sh * dw + sw / 2) / sw).max(1);
        let mut result = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(width, dh as u32);
        let bytes = src.as_bytes();
        let out = result.make_mut_bytes();
        for y in 0..dh {
            let (top, bottom) = (y * sh, (y + 1) * sh);
            for x in 0..dw {
                let (left, right) = (x * sw, (x + 1) * sw);
                let mut sum = [0usize; 4];
                for v in top / dh..bottom.div_ceil(dh) {
                    let wy = bottom.min((v + 1) * dh) - top.max(v * dh);
                    for u in left / dw..right.div_ceil(dw) {
                        let weight = wy * (right.min((u + 1) * dw) - left.max(u * dw));
                        for i in 0..4 {
                            sum[i] += weight * bytes[4 * (v * sw + u) + i] as usize;
                        }
                    }
                }
                for i in 0..4 {
                    out[4 * (y * dw + x) + i] = ((sum[i] + sw * sh / 2) / (sw * sh)) as u8;
                }
            }
        }
        let image = Image::from_rgba8_premultiplied(result);
        cache[mode] = Some((width, image.clone()));
        image
    }
    fn overview(&self, f: &mut Frame, u: &Studio, profile: &Profile) {
        let mode = u.get_mode();
        let input = u.get_input_name();
        let quick = !input.is_empty();
        let w = f.w - 189 - if quick { 435 } else { 0 };
        let h = f.h - 162;
        let cx = 189 + w / 2;
        let cy = 98 + h / 2;
        let reference = w + if quick { 96 } else { 0 };
        let avail = reference - 2 * (reference * 16 / 100).clamp(94, 146);
        let scale = (avail as f64 / 560.)
            .min((h - 28) as f64 / 380.)
            .clamp(0.42, 1.35)
            * 0.8;
        let scale = scale.min(((w - 264) as f64 / 560.).max(0.40));
        let px = |a: f64| cx + ((a - 280.) * scale).round() as i32;
        let py = |a: f64| cy + ((a - 190.) * scale).round() as i32;
        let sx = |n: i32| px(56. + 0.448 * n as f64);
        let sy = |n: i32| py(64. + 0.448 * n as f64);
        let p = match mode {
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
        };
        f.tile(189, 97, w, h, 0).action = "closequick".into();
        f.tile(189, 97, w, h, 0).kind = 2;
        let t = f.tile(
            sx(0),
            sy(0),
            sx(1000) - sx(0),
            sy(if mode == 1 { 620 } else { 702 }) - sy(0),
            0,
        );
        t.kind = 1;
        t.photo = self.artwork(
            mode as usize,
            (t.w as f32 * u.window().scale_factor()).round() as u32,
        );
        let mut points = vec![];
        let pad_start = f.v.len();
        for (i, name) in NAMES.iter().enumerate() {
            if i == 17 && mode != 1 {
                continue;
            }
            let shoulder = matches!(i, 9 | 10 | 15 | 16);
            let dir = i >= stick::FIRST;
            let axis = i.saturating_sub(stick::FIRST);
            let distance = ((if mode == 2 { 30. } else { 25. }) * scale)
                .round()
                .max(12.) as i32;
            let (x, y) = match i {
                stick::FIRST.. => {
                    let center = p[7 + axis / 4];
                    let (dx, dy) = [(0, -1), (0, 1), (-1, 0), (1, 0)][axis % 4];
                    (sx(center.0) + dx * distance, sy(center.1) + dy * distance)
                }
                0..=8 => (sx(p[i].0), sy(p[i].1)),
                11..=14 => (
                    sx(p[9].0 + [0, 0, -48, 48][i - 11]),
                    sy(p[9].1 + [-48, 48, 0, 0][i - 11]),
                ),
                17 => (sx(500), sy(126)),
                _ => (
                    px(if i == 9 || i == 15 { 158. } else { 402. }),
                    py(if i < 11 { 51. } else { 24. }),
                ),
            };
            let selected = input == *name || (i == 17 && input == "左触控板");
            let (ww, hh) = if dir {
                let hit = (distance * 3 / 4).clamp(11, 22);
                (hit, hit)
            } else if i == 7 || i == 8 {
                let side = 2 * distance - (distance * 3 / 4).clamp(11, 22) - 1;
                (side, side)
            } else if shoulder {
                ((74. * scale).round() as i32, (23. * scale).round() as i32)
            } else if i == 17 {
                (sx(332) - sx(0), sy(190) - sy(0))
            } else {
                let s = ((if i == 7 || i == 8 {
                    36.
                } else if (11..15).contains(&i) {
                    21.
                } else {
                    29.
                }) * scale)
                    .round() as i32;
                (s, s)
            };
            let t = f.btn(
                x - ww / 2,
                y - hh / 2,
                ww,
                hh,
                if shoulder { glyph(mode, i) } else { "" },
                format!("pad:{i}"),
                if selected {
                    0x9931a8ff
                } else if shoulder {
                    0x272d36
                } else {
                    0
                },
            );
            t.radius = if shoulder || i == 17 { 5 } else { ww / 2 };
            t.pad = i as i32;
            t.font = 12;
            t.bold = true;
            t.edge = col(if selected {
                BLUE
            } else if shoulder {
                0x434b56
            } else {
                0
            });
            if dir {
                t.label = ["\u{e70e}", "\u{e70d}", "\u{e76b}", "\u{e76c}"][axis % 4].into();
                t.icon = true;
                t.font = (ww * 3 / 5).clamp(8, 12);
                t.ink = col(if selected { WHITE } else { 0xabbac9 });
                t.bold = false;
            }
            let outs = u
                .get_rows()
                .iter()
                .filter(|r| r.source == *name)
                .map(|r| output(&r.output))
                .collect::<Vec<_>>();
            if dir && !selected && !outs.is_empty() {
                t.ink = col(CYAN)
            }
            if let Some(first) = outs.first() {
                points.push((
                    x > cx || i == 17,
                    y,
                    x,
                    i,
                    first.clone(),
                    outs.len(),
                    selected,
                ));
            }
        }
        let pad_end = f.v.len();
        // Keep the touchpad ahead of face buttons and the square ahead of circle at equal height.
        points.sort_by_key(|a| (a.0, a.1 - if a.3 == 17 { 10 } else { 0 }, a.2));
        // Reserve room below every leader label before assigning the next row.
        let right_count = points.iter().filter(|p| p.0).count() as i32;
        let mut left = [points.len() as i32 - right_count, right_count];
        let mut last = [92, 92];
        for (right, y, x, i, label, count, selected) in points {
            let l = &mut last[right as usize];
            let remaining = &mut left[right as usize];
            *remaining -= 1;
            let ey = y.max(*l + 33).min(f.h - 80 - 33 * *remaining);
            *l = ey;
            let ex = if right { 189 + w - 130 } else { 319 };
            let lx = if right { ex } else { ex - 108 };
            if y == ey {
                f.tile(
                    x.min(ex),
                    y,
                    (ex - x).abs(),
                    if selected { 2 } else { 1 },
                    if selected { BLUE } else { 0x65798d },
                );
            } else {
                f.line(x, y, ex, ey, selected);
            }
            for (a, b) in [(x, y), (ex, ey)] {
                f.tile(a - 2, b - 2, 4, 4, if selected { BLUE } else { 0x8296a9 })
                    .radius = 2;
            }

            if selected {
                f.boxy(lx, ey - 14, 108, 28, 0x243548).edge = col(BLUE);
            }
            let n = if count > 1 { 26 } else { 0 };
            let t = f.text(lx + 9, ey - 14, 90 - n, 28, label, 12, WHITE);
            t.align = if right { 0 } else { 2 };
            t.action = format!("pad:{i}").into();
            if count > 1 {
                f.btn(
                    lx + if right { 73 } else { 4 },
                    ey - 7,
                    26,
                    15,
                    format!("+{}", count - 1),
                    format!("pad:{i}"),
                    0x10304a,
                )
                .ink = col(CYAN);
            }
        }
        // Paint the hit areas over leader lines so that a lit direction stays legible.
        f.v[pad_start..].rotate_left(pad_end - pad_start);
        if mode != 0 {
            let (gx, gy) = (px(452.), py(if mode == 1 { 264. } else { 297. }));
            let s = (40. * scale).round() as i32;
            let a = f.btn(gx - s / 2, gy - s / 2, s, s, "", "quickgyro", 0x252c37);
            a.kind = 7;
            a.radius = s / 2;
            a.font = (s * 2 / 3).max(14);
            a.ink = col(CYAN);
            a.edge = col(0x39465b);
        }
        f.tile(189, f.h - 65, f.w - 189, 36, BASE);
        f.tile(189, f.h - 65, f.w - 189, 1, EDGE);
        let set = u
            .get_sets()
            .row_data(u.get_set_index() as usize)
            .unwrap_or_default();
        let num = u
            .get_rows()
            .iter()
            .map(|r| r.source)
            .collect::<std::collections::HashSet<_>>()
            .len();
        let total = 22
            + u.get_rows()
                .iter()
                .filter(|r| stick::index(&r.source).is_some())
                .map(|r| r.source)
                .collect::<std::collections::HashSet<_>>()
                .len();
        let base = (205
            + 55
            + set
                .chars()
                .map(|c| if c.is_ascii() { 7 } else { 12 })
                .sum::<i32>())
        .min(408);
        let device = if u.get_device().is_empty() {
            "等待手柄连接".into()
        } else {
            u.get_device()
        };
        f.text(
            205,
            f.h - 65,
            base - 205,
            36,
            format!("操作集 · {set}"),
            12,
            WHITE,
        )
        .bold = true;
        f.text(
            base,
            f.h - 65,
            (f.w - base - 330).min(450),
            36,
            format!(
                "·  已绑定 {num} / {} 个按键   ·  ●  {device}",
                total.max(num)
            ),
            11,
            DIM,
        );
        f.text(
            f.w - 320,
            f.h - 65,
            304,
            36,
            "选择手柄按键或指令即可编辑  ·  Ctrl+S 保存",
            11,
            MUTED,
        )
        .align = 2;
        if quick {
            self.quick(f, u, profile);
        }
    }
    fn quick(&self, f: &mut Frame, u: &Studio, profile: &Profile) {
        let x = f.w - 422;
        let input = u.get_input_name();
        let mode = u.get_mode();
        f.tile(x - 12, 97, 435, f.h - 162, SURF);
        f.tile(x - 12, 97, 1, f.h - 162, EDGE);
        f.text(x, 106, 374, 29, input_title(mode, &input), 17, WHITE)
            .bold = true;
        f.icon(x + 381, 106, 30, 30, "\u{e711}", "closequick", DIM)
            .font = 10;
        let set = u
            .get_sets()
            .row_data(u.get_set_index() as usize)
            .unwrap_or_default();
        f.text(
            x,
            134,
            401,
            20,
            if stick::index(&input).is_some()
                && !profile
                    .describe_group(u.get_set_index() as usize, &input)
                    .is_some_and(|a| a.1 == "dpad")
            {
                "绑定方向后，摇杆将改为方向键，按下摇杆的功能不变。".to_owned()
            } else {
                format!("{set}  ·  {}", group_label(&input))
            },
            11,
            DIM,
        );
        if input == "陀螺仪" {
            f.text(x + 3, 161, 400, 24, "陀螺仪行为", 13, WHITE).bold = true;
            for (i, title) in ["关闭", "陀螺仪转鼠标", "陀螺仪转摇杆", "陀螺仪转视角"]
                .iter()
                .enumerate()
            {
                f.btn(
                    x + 3,
                    191 + 36 * i as i32,
                    403,
                    31,
                    title,
                    format!("gmode:{i}"),
                    if u.get_gyro() == i as i32 { BLUE } else { KEY },
                );
            }
            f.check(x + 4, 343, u.get_passthrough(), "sensor");
            f.text(
                x + 27,
                339,
                380,
                23,
                "转发传感器数据（PS / NS，下次启动输出时生效）",
                12,
                DIM,
            )
            .action = "sensor".into();
            if u.get_gyro() > 0 {
                f.btn(x + 3, 373, 403, 30, "详细设置", "group:gyro", KEY);
            }
            f.btn(x + 3, 413, 403, 30, "进入进阶布局  →", "gyro", BLUE);
            return;
        }
        for (i, s) in edit::LABELS.iter().enumerate() {
            let a = f.btn(
                x + i as i32 % 3 * 136,
                156 + i as i32 / 3 * 26,
                136,
                26,
                s,
                format!("trig:{i}"),
                if u.get_trigger_index() == i as i32 {
                    BLUE
                } else {
                    ROW
                },
            );
            a.font = 12;
            a.kind = 0;
            if u.get_trigger_index() != i as i32 {
                a.ink = col(DIM);
            }
        }
        let slots = u
            .get_rows()
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                r.source == input
                    && Some(r.trigger.as_str())
                        == edit::LABELS.get(u.get_trigger_index() as usize).copied()
            })
            .collect::<Vec<_>>();
        let many = slots.len() > 1;
        let dy = if u.get_trigger_index() == 5 {
            f.btn(
                x + 3,
                215,
                403,
                28,
                format!("组合键修饰键  ·  {}   ▼", CHORD[self.modifier].1),
                "chord",
                KEY,
            );
            36
        } else {
            0
        };
        f.boxy(x, 214 + dy, 411, if many { 84 } else { 44 }, BG);
        f.text(x + 11, 217 + dy, 380, 16, "当前输出", 11, MUTED);
        let current = u
            .get_rows()
            .row_data(u.get_selected() as usize)
            .map(|r| output(&r.output))
            .unwrap_or_else(|| "未绑定".into());
        let key = NAMES
            .iter()
            .position(|n| input == *n)
            .map(|i| glyph(mode, i))
            .unwrap_or("");
        f.text(
            x + 11,
            232 + dy,
            388,
            20,
            if current == "未绑定" {
                current
            } else {
                format!("{key}   ·   {current}")
            },
            13,
            CYAN,
        )
        .bold = true;
        if many {
            for (n, (i, row)) in slots.iter().take(6).enumerate() {
                f.btn(
                    x + 11 + n as i32 * 65,
                    263 + dy,
                    62,
                    27,
                    output(&row.output),
                    format!("row:{i}"),
                    if *i == u.get_selected() as usize {
                        BLUE
                    } else {
                        KEY
                    },
                )
                .font = 11;
            }
        }
        let y = dy + if many { 306 } else { 266 };
        for (i, name) in ["键盘", "鼠标", "手柄"].iter().enumerate() {
            f.btn(
                x + 2 + (i as i32 * 409 + 1) / 3,
                y,
                133,
                28,
                name,
                format!("keys:{i}"),
                if u.get_category() == i as i32 {
                    BLUE
                } else {
                    KEY
                },
            );
        }
        let current = profile
            .command_label(u.get_set_index() as usize, u.get_selected() as usize)
            .0;
        let y = self.palette(f, u, x + 2, y + 36, 409, u.get_category(), false, &current) + 1;
        let tight = y + 169 > f.h - 65;
        let pair = profile
            .held_switch(u.get_set_index() as usize, &input)
            .map(|(_, target, _)| {
                format!("切换到「{}」  ·  松开返回   ▼", profile.sets[target].title)
            })
            .unwrap_or_else(|| "切换操作集  ·  选择目标   ▼".into());
        f.btn(x + 3, y + 8, 403, 30, pair, "pair", KEY);
        for (i, (s, cmd)) in [
            (
                if self.listen {
                    "请按下键盘按键…"
                } else {
                    "从键盘录入"
                },
                "listen",
            ),
            ("清除当前指令", "clear"),
            ("添加额外指令（同时触发）", "extra"),
            (
                if many {
                    "编辑宏"
                } else {
                    "添加子指令（宏）"
                },
                "macro",
            ),
        ]
        .iter()
        .enumerate()
        {
            let enabled = i == 0 || i == 3 || u.get_selected() >= 0;
            let t = f.btn(
                x + 3 + (i as i32 % 2) * 204,
                y + if tight { 40 } else { 46 } + (i as i32 / 2) * if tight { 29 } else { 34 },
                198,
                28,
                s,
                if enabled { *cmd } else { "" },
                if enabled { KEY } else { 0x2b313c },
            );
            t.font = 12;
            if !enabled {
                t.ink = col(MUTED);
            }
        }
        f.btn(
            x + 3,
            y + if tight { 99 } else { 116 },
            403,
            29,
            "进入进阶布局  →",
            "view:1",
            BLUE,
        );
        if tight {
            return;
        }
        f.text(
            x + 2,
            y + 150,
            406,
            22,
            if u.get_syncing() {
                "更改将自动同步至 Steam。按 Ctrl+Z 撤销。"
            } else {
                "按 Ctrl+S 保存，按 Ctrl+Z 撤销。"
            },
            11,
            MUTED,
        );
    }
    fn palette(
        &self,
        f: &mut Frame,
        u: &Studio,
        x: i32,
        y: i32,
        width: i32,
        tab: i32,
        wide: bool,
        selected: &str,
    ) -> i32 {
        let highlight = if selected.is_empty() {
            None
        } else {
            all_choices(u.get_mode())
                .iter()
                .position(|(_, cmd)| cmd.eq_ignore_ascii_case(selected))
        };
        let mut yy = y;
        let mut rows = key_rows(tab, u.get_mode());
        if wide {
            match tab {
                0 => {
                    rows.pop();
                }
                1 => rows.extend(key_rows(3, u.get_mode())),
                _ => {
                    let v = key_rows(0, u.get_mode());
                    rows.extend(v.last().unwrap()[..6].chunks(3).map(|s| s.to_vec()));
                }
            }
        }
        for row in rows {
            let rh = if wide || tab == 0 { 26 } else { 36 };
            let total = row.iter().map(|k| k.2).sum::<i32>();
            let mut start = 0;
            for (name, id, span) in row {
                let a = x + (start * width + total / 2) / total;
                start += span;
                let b = x + (start * width + total / 2) / total;
                let k = f.btn(
                    a,
                    yy,
                    b - a - 4,
                    rh - 4,
                    &name,
                    format!("key:{id}"),
                    if Some(id) == highlight { BLUE } else { KEY },
                );
                k.font = if name.chars().count() > 2 { 10 } else { 12 };
            }
            yy += rh;
        }
        yy
    }
    fn advanced(&self, f: &mut Frame, u: &Studio, p: &Profile) {
        let h = f.h;
        let mode = u.get_mode();
        f.tile(189, 97, 210, h - 126, SURF);
        f.tile(398, 97, 1, h - 126, EDGE);
        f.boxy(199, 109, 189, 30, INPUT).action = "search".into();
        f.icon(201, 109, 24, 30, "\u{e721}", "search", MUTED).font = 12;
        f.text(
            227,
            109,
            156,
            30,
            if self.filter.is_empty() {
                "搜索按键或指令…"
            } else {
                &self.filter
            },
            12,
            if self.filter.is_empty() { MUTED } else { INK },
        )
        .action = "search".into();
        f.check(201, 147, self.bound, "bound");
        f.text(224, 144, 151, 22, "仅显示已绑定按键", 12, DIM)
            .action = "bound".into();
        let rows = u.get_rows().iter().enumerate().collect::<Vec<_>>();
        let mut counts = [0; 8];
        for name in rows
            .iter()
            .map(|r| r.1.source.to_string())
            .collect::<std::collections::HashSet<_>>()
        {
            counts[0] += 1;
            counts[category(&name)] += 1;
        }
        let mut entries = names_for_category(0);
        for name in [
            "左背键",
            "右背键",
            "左触控板",
            "左触控板触摸",
            "右触控板触摸",
        ] {
            if !entries.iter().any(|s| s == name) {
                entries.push(name.to_string());
            }
        }
        let standard = if self.tab == 7 {
            entries.clone()
        } else {
            Vec::new()
        };
        for (_, r) in &rows {
            if !entries.iter().any(|s| s == r.source.as_str()) {
                entries.push(r.source.to_string());
            }
        }
        let mut total = [0usize; 8];
        for name in &entries {
            total[0] += 1;
            total[category(name)] += 1;
        }
        let names = [
            "全部按键",
            "按键",
            "十字键",
            "扳机",
            "摇杆",
            "触控板与陀螺仪",
            "虚拟菜单",
            "操作集与层",
        ];
        for (i, s) in names.iter().enumerate() {
            let y = 175 + i as i32 * 38;
            let active = self.tab == i;
            let c = if active { WHITE } else { DIM };
            f.tile(189, y, 209, 38, if active { 0x323a47 } else { SURF })
                .action = format!("section:{i}").into();
            if active {
                f.tile(189, y + 5, 3, 28, BLUE);
            }
            f.icon(
                200,
                y,
                26,
                38,
                [
                    "\u{ea37}", "\u{e7fc}", "\u{e81d}", "\u{e945}", "\u{e90f}", "\u{e962}",
                    "\u{e80a}", "\u{e81e}",
                ][i],
                "",
                c,
            );
            f.text(231, y, 134, 38, s, 12, c).bold = active;
            f.text(
                340,
                y,
                41,
                38,
                if i == 7 {
                    p.sets.len().to_string()
                } else if i == 6 {
                    String::new()
                } else {
                    format!("{}/{}", counts[i], total[i])
                },
                11,
                MUTED,
            )
            .align = 2;
        }
        f.tile(189, h - 143, 209, 1, EDGE);
        let device = u.get_device();
        let online = !device.is_empty() && !device.starts_with('0');
        f.dot(199, h - 129, if online { GREEN } else { MUTED });
        f.text(
            211,
            h - 136,
            177,
            20,
            if online {
                device.split("  ·  ").last().unwrap_or(&device)
            } else {
                "等待手柄连接"
            },
            11,
            INK,
        );
        f.text(
            199,
            h - 118,
            189,
            19,
            format!(
                "手柄外观 · {}",
                ["Xbox", "PlayStation", "Switch"][mode as usize]
            ),
            11,
            MUTED,
        );
        f.tile(199, h - 95, 189, 1, EDGE);
        let game = if u.get_game_mode() {
            u.get_game().to_string()
        } else {
            "SteamInput Studio".to_string()
        };
        let locked = !game.is_empty() && game != "Steam" && !game.starts_with("正在查找");
        f.dot(199, h - 84, if locked { GREEN } else { MUTED });
        f.text(
            211,
            h - 92,
            177,
            21,
            if locked {
                format!(
                    "{} · {game}",
                    if u.get_game_mode() {
                        "当前游戏"
                    } else {
                        "全局映射"
                    }
                )
            } else {
                "等待游戏启动".into()
            },
            11,
            DIM,
        );
        f.btn(200, h - 67, 187, 28, "    重新加载布局", "reload", KEY)
            .font = 12;
        f.icon(245, h - 67, 21, 28, "\u{e72c}", "reload", INK).font = 12;
        let scrollbar = |f: &mut Frame, from: i32, view: i32, content: i32, offset: i32| {
            if content > view && view > 0 {
                let length = (view * view / content).max(24).min(view);
                let dy = (view - length) * offset / (content - view);
                f.tile(f.w - 7, from + dy, 6, length, KEY).radius = 3;
            }
        };
        let current = u.get_set_index().max(0) as usize;
        if self.tab == 7 {
            let height = 22
                + 118
                + 14
                + p.sets
                    .iter()
                    .map(|s| 64 + 41 * p.layers(&s.id).len() as i32)
                    .sum::<i32>()
                - 6;
            let viewport = h - 29 - 162;
            let scroll = self.scroll.clamp(0, (height - viewport).max(0));
            let right = f.w - 25 - (if height > viewport { 8 } else { 0 });
            let width = right - 423;
            f.text(
                423,
                109,
                width - 193,
                21,
                "操作集与层 (ACTION SETS & LAYERS)",
                11,
                DIM,
            )
            .bold = true;
            let sync = if u.get_syncing() {
                "更改实时同步至 Steam。"
            } else {
                "点击「应用改动」同步至 Steam。"
            };
            f.text(
                423,
                128,
                width - 193,
                21,
                format!("操作集层沿用所属操作集的映射，也可单独修改部分按键。{sync}"),
                12,
                DIM,
            );
            f.btn(right - 180, 116, 97, 28, "＋ 添加操作集", "newset", BLUE)
                .font = 12;
            f.btn(
                right - 73,
                116,
                72,
                28,
                "＋ 新建层",
                format!("addlayer:{current}"),
                KEY,
            )
            .font = 12;
            let mut y = 162 - scroll;
            for (i, set) in p.sets.iter().enumerate() {
                if y >= 153 && y + 58 <= h - 29 {
                    let active = i == current && p.layer.is_none();
                    let bound = set
                        .rows
                        .iter()
                        .map(|r| r.source.as_str())
                        .collect::<std::collections::HashSet<_>>();
                    let groups = bound
                        .iter()
                        .filter_map(|s| p.describe_group(i, s).map(|g| g.0))
                        .collect::<std::collections::HashSet<_>>();
                    let inputs = standard.len()
                        + bound
                            .iter()
                            .filter(|&&s| !standard.iter().any(|v| v == s))
                            .count();
                    f.boxy(423, y, width, 58, ROW).action = format!("set:{i}").into();
                    let name_width = set
                        .title
                        .chars()
                        .map(|c| if c.is_ascii() { 8 } else { 14 })
                        .sum::<i32>()
                        .min(width - 306);
                    f.text(438, y + 8, name_width.max(30), 23, &set.title, 13, WHITE)
                        .bold = true;
                    if active {
                        let b = f.btn(
                            438 + name_width + 6,
                            y + 12,
                            54,
                            15,
                            "当前激活",
                            "",
                            0x203d51,
                        );
                        b.font = 10;
                        b.bold = true;
                        b.ink = col(CYAN);
                    }
                    f.text(
                        438,
                        y + 30,
                        width - 236,
                        19,
                        format!(
                            "操作集 {} · {} 个按键组 · 已绑定 {}/{} 个按键",
                            set.id,
                            groups.len(),
                            bound.len(),
                            inputs
                        ),
                        11,
                        DIM,
                    );
                    for (dx, w, caption, cmd) in [
                        (217, 43, "编辑", "editset"),
                        (166, 52, "重命名", "rename"),
                        (106, 41, "复制", "cloneset"),
                        (57, 41, "删除", "delset"),
                    ] {
                        let disabled = cmd == "delset" && set.id == "0";
                        let action = if disabled {
                            "block".to_owned()
                        } else {
                            format!("{cmd}:{i}")
                        };
                        let bg = match cmd {
                            "editset" => BLUE,
                            "delset" if disabled => 0x683431,
                            "delset" => 0xc04131,
                            _ => KEY,
                        };
                        let b = f.btn(right - dx, y + 16, w, 26, caption, action, bg);
                        b.font = 12;
                        if disabled {
                            b.ink = col(MUTED);
                        }
                    }
                }
                y += 64;
                for (id, name) in p.layers(&set.id) {
                    if y >= 153 && y + 38 <= h - 29 {
                        f.btn(
                            445,
                            y,
                            width - 22,
                            38,
                            format!("    ↳ {name}"),
                            format!("layer:{id}"),
                            ROW,
                        )
                        .align = 0;
                    }
                    y += 41;
                }
            }
            y += 16;
            if let Some(set) = p.sets.get(current)
                && y >= 152
                && y + 118 <= h - 29
            {
                f.boxy(423, y, width, 118, SURF);
                f.text(440, y + 10, 247, 23, "根据光标状态自动切换操作集", 11, DIM)
                    .bold = true;
                f.text(
                    688,
                    y + 10,
                    width - 283,
                    23,
                    format!("· 当前操作集：{}", set.title),
                    11,
                    MUTED,
                );
                for (i, n) in [u.get_shown(), u.get_hidden()].iter().enumerate() {
                    let yy = y + 39 + i as i32 * 36;
                    let label = if i == 0 {
                        "游戏显示鼠标光标时自动切换至"
                    } else {
                        "游戏隐藏鼠标光标时自动切换至"
                    };
                    let id = format!("target:{i}");
                    f.text(440, yy, width - 266, 28, label, 12, INK).action = id.clone().into();
                    let name = if *n <= 0 {
                        "不自动切换".to_string()
                    } else {
                        u.get_targets()
                            .row_data(*n as usize)
                            .unwrap_or_default()
                            .to_string()
                    };
                    let b = f.btn(right - 237, yy, 220, 28, format!("   {name}"), &id, KEY);
                    b.font = 12;
                    b.align = 0;
                    b.edge = col(EDGE);
                    f.icon(right - 46, yy, 26, 28, "\u{e70d}", &id, DIM).font = 10;
                }
            }
            scrollbar(f, 162, viewport, height, scroll);
            return;
        }
        if self.tab == 6 {
            self.virtuals(f, p);
            return;
        }
        let order = [
            NAMES[0],
            NAMES[1],
            NAMES[2],
            NAMES[3],
            NAMES[9],
            NAMES[10],
            NAMES[6],
            NAMES[4],
            NAMES[5],
            "左背键",
            "右背键",
            NAMES[11],
            NAMES[12],
            NAMES[14],
            NAMES[13],
            NAMES[15],
            NAMES[16],
            NAMES[7],
            NAMES[8],
            "左触控板",
            "左触控板触摸",
            NAMES[17],
            "右触控板触摸",
        ];
        entries.retain(|s| self.tab == 0 || category(s) == self.tab);
        entries.sort_by_key(|s| order.iter().position(|n| *n == s).unwrap_or(order.len()));
        // Keep a stick's digital outputs next to its center click, independently of the hat.
        for (side, center) in ["左摇杆按下", "右摇杆按下"].iter().enumerate() {
            if let Some(pos) = entries.iter().position(|s| s == center) {
                let mut keys = vec![];
                entries.retain(|s| {
                    if stick::index(s).is_some_and(|j| j / 4 == side) {
                        keys.push(s.clone());
                        false
                    } else {
                        true
                    }
                });
                keys.sort_by_key(|s| stick::index(s));
                entries.splice(pos + 1..pos + 1, keys);
            }
        }
        let mut list = Vec::new();
        let mut last = "";
        let mut pos = if self.tab == 5 { 239 } else { 112 };
        let filter = self.filter.to_lowercase();
        for s in &entries {
            let matches = rows
                .iter()
                .filter(|(_, r)| r.source == s.as_str())
                .collect::<Vec<_>>();
            if self.bound && matches.is_empty() {
                continue;
            }
            let n = NAMES.iter().position(|k| *k == s);
            let (key, title): (&str, String) = match s.as_str() {
                "左触控板" => ("LPad", "左触控板 · 按下".into()),
                "左触控板触摸" => ("LPad", "左触控板 · 触摸".into()),
                "触控板" => ("RPad", "右触控板 · 按下".into()),
                "右触控板触摸" => ("RPad", "右触控板 · 触摸".into()),
                "左背键" => ("L4", "背键 L4".into()),
                "右背键" => ("R4", "背键 R4".into()),
                _ => {
                    if let Some(i) = n {
                        let k = glyph(mode, i);
                        let t = match i {
                            0..=3 if mode == 2 => {
                                format!("{k} 键 ({})", ["下", "右", "左", "上"][i])
                            }
                            0..=3 if mode == 0 => format!("{k} 键"),
                            4 if mode == 2 => "减号键 (−)".into(),
                            4 if mode == 0 => "视图键 (View)".into(),
                            6 if mode == 2 => "加号键 (+)".into(),
                            6 if mode == 0 => "菜单键 (Menu)".into(),
                            7 | 8 => {
                                format!("{}摇杆 · 按下 ({k})", if i == 7 { "左" } else { "右" })
                            }
                            11..=14 => format!("十字键 {}", ["上", "下", "左", "右"][i - 11]),
                            15 | 16 => format!("{s} · 全按 (Full Pull)"),
                            _ => input_title(mode, s),
                        };
                        (k, t)
                    } else {
                        ("•", s.clone())
                    }
                }
            };
            if !filter.is_empty()
                && !format!("{s} {title} {key}")
                    .to_lowercase()
                    .contains(&filter)
                && !matches.iter().any(|(_, r)| {
                    format!("{} {} {}", r.trigger, r.output, output(&r.output))
                        .to_lowercase()
                        .contains(&filter)
                })
            {
                continue;
            }
            let group = match group_label(s) {
                "四按钮" => "面键 (动作按键)",
                g => g,
            };
            let heading = if group != last {
                if !last.is_empty() {
                    pos += 23;
                }
                last = group;
                let start = pos;
                pos += 25;
                let behavior = if matches!(category(s), 2..=4) {
                    p.describe_group(current, s)
                        .map(|g| g.1)
                        .or_else(|| (category(s) == 4).then(String::new))
                } else {
                    None
                };
                if behavior.is_some() {
                    pos += 54;
                }
                Some((start, group, behavior))
            } else {
                None
            };
            let height = 46 * matches.len().max(1) as i32;
            list.push((s, key, title, n, heading, pos, matches));
            pos += height;
        }
        let viewport = h - 126;
        let height = pos - 97 + 15;
        let scroll = self.scroll.clamp(0, (height - viewport).max(0));
        let right = f.w - 23 - (if height > viewport { 8 } else { 0 });
        let width = right - 421;
        let clip_from = f.v.len();
        if self.tab == 5 && scroll < 122 {
            let y = 112 - scroll;
            f.text(421, y, width, 22, "陀螺仪", 12, DIM).bold = true;
            f.boxy(421, y + 24, width, 82, INPUT).edge = col(INPUT);
            f.text(435, y + 36, 105, 30, "陀螺仪行为", 12, WHITE);
            let gyro = u.get_gyro().clamp(0, 4) as usize;
            let label = [
                "关闭",
                "陀螺仪转鼠标",
                "陀螺仪转摇杆",
                "陀螺仪转视角",
                "进阶陀螺仪",
            ][gyro];
            let a = f.btn(
                551,
                y + 36,
                width - 234,
                30,
                format!("   {label}"),
                "gyroopts",
                KEY,
            );
            a.font = 12;
            a.align = 0;
            a.edge = col(EDGE);
            f.icon(right - 135, y + 36, 30, 30, "\u{e70d}", "gyroopts", DIM)
                .font = 10;
            let a = f.btn(
                right - 93,
                y + 37,
                78,
                28,
                "详细设置",
                "group:gyro",
                if gyro == 0 { ROW } else { KEY },
            );
            a.font = 12;
            if gyro == 0 {
                a.ink = col(MUTED);
            }
            f.check(435, y + 78, u.get_passthrough(), "sensor");
            f.text(
                459,
                y + 74,
                width - 58,
                24,
                "转发传感器数据（PS / NS，下次启动输出时生效）",
                12,
                DIM,
            )
            .action = "sensor".into();
        }
        for (s, key, title, n, heading, start, matches) in list {
            if let Some((top, group, behavior)) = heading {
                let y = top - scroll;
                if y > h - 29 {
                    break;
                }
                if y >= 72 {
                    let heading = f.text(421, y, width, 25, group, 11, DIM);
                    heading.bold = true;
                    // Keep the heading clickable so groups without a mode bar stay editable.
                    heading.action = format!("group:{s}").into();
                }
                let y = y + 25;
                if let Some(behavior) = behavior
                    && y >= 49
                {
                    let caption = advanced::MODES
                        .iter()
                        .find(|a| a.0 == behavior)
                        .map_or(behavior.as_str(), |a| a.1);
                    let caption = if behavior.is_empty() {
                        "未设置 · 选择行为"
                    } else if behavior == "dpad" {
                        "方向键"
                    } else {
                        caption
                    };
                    f.boxy(421, y, width, 48, SURF);
                    f.text(436, y, 61, 48, "行为模式", 12, DIM);
                    let a = f.btn(
                        498,
                        y + 10,
                        190,
                        28,
                        format!("   {caption}"),
                        format!("groupmode:{s}"),
                        KEY,
                    );
                    a.font = 12;
                    a.align = 0;
                    a.edge = col(EDGE);
                    f.icon(
                        659,
                        y + 10,
                        26,
                        28,
                        "\u{e70d}",
                        &format!("groupmode:{s}"),
                        DIM,
                    )
                    .font = 10;
                    if category(s) == 4 {
                        let first = stick::FIRST + if s.starts_with('右') { 4 } else { 0 };
                        for dir in 0..4 {
                            let idx = first + dir;
                            let a = f.btn(
                                707 + dir as i32 * 34,
                                y + 10,
                                30,
                                28,
                                glyph(mode, idx),
                                format!("source:{}", NAMES[idx]),
                                ROW,
                            );
                            a.pad = idx as i32;
                            a.ink = col(if rows.iter().any(|(_, r)| r.source == NAMES[idx]) {
                                CYAN
                            } else {
                                DIM
                            });
                        }
                    }
                    let changed = advanced::controls(s)
                        .iter()
                        .filter(|&&(_, k, _, _)| p.read_setting(current, 0, s, k).is_some())
                        .count();
                    if changed > 0 && (category(s) != 4 || right > 1020) {
                        let a = f.btn(
                            right - 175,
                            y + 14,
                            72,
                            20,
                            format!("{changed} 项自定义"),
                            format!("group:{s}"),
                            0x22384a,
                        );
                        a.edge = col(BLUE);
                        a.ink = col(CYAN);
                        a.font = 11;
                    }
                    f.btn(
                        right - 92,
                        y + 11,
                        76,
                        26,
                        "    组设置",
                        format!("group:{s}"),
                        KEY,
                    )
                    .font = 12;
                    f.icon(
                        right - 89,
                        y + 10,
                        28,
                        28,
                        "\u{e713}",
                        &format!("group:{s}"),
                        INK,
                    )
                    .font = 12;
                }
            }
            for j in 0..matches.len().max(1) {
                let y = start - scroll + 46 * j as i32;
                if y < 49 {
                    continue;
                }
                if y > h - 29 {
                    break;
                }
                let (cmd, lbl, out) = if let Some((i, row)) = matches.get(j) {
                    let mut out = output(&row.output);
                    if matches!(out.as_str(), "a" | "b" | "x" | "y") {
                        out.make_ascii_uppercase();
                    }
                    (
                        format!("bind:{i}"),
                        if row.trigger == "普通按压" {
                            "常规按压"
                        } else {
                            row.trigger.as_str()
                        },
                        out,
                    )
                } else {
                    (format!("newcmd:{s}"), "常规按压", "添加指令".into())
                };
                let kw = match key.chars().count() {
                    3 => 36,
                    4 => 42,
                    5.. => 47,
                    _ => 28,
                };
                let x = 448 + kw;
                f.boxy(421, y, width, 48, ROW);
                f.tile(422, y + 3, width - 2, 42, 0).action = cmd.clone().into();
                let t = f.btn(438, y + 11, kw, 26, key, format!("source:{s}"), INPUT);
                t.edge = col(0x444b57);
                t.bold = true;
                t.font = 12;
                if let Some(i) = n {
                    t.pad = i as i32;
                    if i < 4 || matches!(i, 5 | 7 | 8) {
                        t.radius = 14;
                    }
                    if i < 4 && mode != 2 {
                        let c = if mode == 1 {
                            [0x86baff, 0xf26658, 0xe67bc5, 0x5bdbc2][i]
                        } else {
                            [0x82c44a, 0xef5656, 0x4c9cfd, 0xf4cb42][i]
                        };
                        t.ink = col(c);
                        t.edge = col(c);
                    }
                }
                f.text(x, y, 638 - x, 47, &title, 12, WHITE).action = format!("source:{s}").into();
                f.text(652, y, 116, 47, lbl, 11, DIM).action = cmd.clone().into();
                let a = f.btn(776, y + 9, width - 436, 30, format!("    {out}"), &cmd, KEY);
                a.align = 0;
                a.bold = !matches.is_empty();
                a.edge = col(0x444b57);
                if matches.is_empty() {
                    a.ink = col(MUTED);
                }
                let extra = matches.get(j).map_or(cmd, |(i, _)| format!("props:{i}"));
                f.icon(right - 74, y + 4, 32, 38, "\u{e713}", &extra, DIM);
                f.icon(
                    right - 42,
                    y + 7,
                    32,
                    32,
                    "\u{e710}",
                    &format!("newcmd:{s}"),
                    DIM,
                )
                .font = 12;
            }
        }
        // Clip both visuals and their pointer regions to the editor viewport.
        for item in &mut f.v[clip_from..] {
            let bottom = (item.y + item.h).min(h - 29);
            item.y = item.y.max(97);
            item.h = (bottom - item.y).max(0);
            if item.h == 0 {
                item.action = "".into();
            }
        }
        scrollbar(f, 97, viewport, height, scroll);
    }

    fn maintenance(&self, f: &mut Frame, u: &Studio) {
        let (w, h) = (f.w, f.h);
        let folder = self.settings.backup();
        match u.get_page() {
            1 => {
                f.check(209, 61, self.settings.shield, "shield");
                f.text(
                    233,
                    55,
                    w - 260,
                    28,
                    "仅允许 Steam 和本应用访问实体手柄",
                    13,
                    WHITE,
                )
                .action = "shield".into();
                f.text(209, 90, 540, 32, "实体手柄访问", 19, WHITE);
                f.text(209,122,w-240,24,"此设置适用于全局模式和游戏模式。其他应用仍可使用虚拟手柄。关闭此选项或正常退出后，将恢复原有权限。",12,DIM);
                f.text(209, 153, w - 240, 28, u.get_device(), 13, WHITE);
                f.text(209, 186, w - 240, 28, &self.settings.shield_msg, 12, CYAN);
                f.btn(209, 224, 168, 28, "打开 HidHide 设置", "manage:1", KEY);
                f.text(209, 278, w - 240, 32, "虚拟手柄输入限制", 19, WHITE);
                f.text(209, 312, w - 240, 24, "全局模式仅转发与实体手柄匹配的 Steam 映射。无法验证输入来源时，应用会停止转发。", 12, DIM);
                f.text(209, 338, w - 240, 24, "键盘可用于编辑布局或设置手柄按键的输出，无法直接控制虚拟手柄。此限制始终生效。", 12, DIM);
            }
            2 => {
                f.text(209, 58, 350, 31, "配置备份", 20, WHITE).bold = true;
                f.text(209, 88, w - 550, 19, folder.display(), 11, DIM);
                f.btn(w - 330, 68, 132, 28, "立即备份全部配置", "backup", BLUE);
                f.btn(w - 188, 68, 103, 28, "打开备份目录", "manage:3", KEY);
                f.btn(w - 75, 68, 53, 28, "刷新", "refresh", KEY);
                let mid = (h - 178) / 2 + 117;
                f.boxy(209, 117, 368, mid - 117, SURF);
                f.boxy(209, 117, 368, 50, ROW);
                f.text(224, 123, 201, 24, "游戏配置清单", 11, DIM).bold = true;
                f.btn(472, 128, 89, 28, "返回按键映射", "nav:0", KEY).font = 12;
                for (i, name) in u
                    .get_folders()
                    .iter()
                    .enumerate()
                    .skip(self.folder_scroll as usize)
                {
                    let y = 170 + (i as i32 - self.folder_scroll) * 33;
                    if y + 32 > mid {
                        break;
                    }
                    let t = f.btn(
                        212,
                        y,
                        362,
                        32,
                        format!("   {name}"),
                        format!("folder:{i}"),
                        if self.folder == i as i32 && self.snap < 0 {
                            0x224a6b
                        } else {
                            SURF
                        },
                    );
                    t.align = 0;
                }
                f.boxy(209, mid + 12, 368, h - mid - 57, SURF);
                f.boxy(209, mid + 12, 368, 34, ROW);
                f.text(224, mid + 12, 300, 34, "备份快照（最新优先）", 11, DIM)
                    .bold = true;
                if self.snapshots.is_empty() {
                    f.text(
                        224,
                        mid + 60,
                        345,
                        19,
                        "暂无备份快照。单击右上角的「立即备份全部配置」，",
                        11,
                        MUTED,
                    );
                    f.text(
                        224,
                        mid + 78,
                        345,
                        19,
                        "即可备份当前的 Steam 手柄布局。",
                        11,
                        MUTED,
                    );
                }
                for (i, p) in self
                    .snapshots
                    .iter()
                    .enumerate()
                    .skip(self.snap_scroll as usize)
                {
                    let y = mid + 49 + (i as i32 - self.snap_scroll) * 31;
                    if y >= h - 74 {
                        break;
                    }
                    let n = p.file_name().unwrap_or_default().to_string_lossy();
                    f.btn(
                        213,
                        y,
                        360,
                        30,
                        n,
                        format!("snap:{i}"),
                        if i as i32 == self.snap {
                            0x224a6b
                        } else {
                            SURF
                        },
                    );
                }
                f.boxy(589, 117, w - 610, h - 162, SURF);
                f.boxy(589, 117, w - 610, 59, ROW);
                let title = if self.snap >= 0 {
                    "备份快照".into()
                } else {
                    u.get_folders()
                        .row_data(self.folder as usize)
                        .unwrap_or("请选择游戏或快照".into())
                };
                f.text(606, 125, w - 835, 30, &title, 14, WHITE).bold = true;
                for (j, (s, id, ww)) in [
                    ("还原全部布局", "restore", 107),
                    ("归档快照", "delsnap", 78),
                ]
                .iter()
                .enumerate()
                {
                    let a = f.btn(
                        w - if j == 0 { 234 } else { 117 },
                        132,
                        *ww,
                        28,
                        s,
                        if self.snap < 0 { "" } else { *id },
                        if j == 0 { KEY } else { 0x983d2c },
                    );
                    if self.snap < 0 {
                        a.ink = col(MUTED);
                    }
                }
                let rows = if self.snap >= 0 {
                    self.snapshot_files
                        .iter()
                        .enumerate()
                        .map(|(i, p)| {
                            (
                                i,
                                format!(
                                    "{}   /   {}",
                                    catalog::title(
                                        &p.parent().unwrap().file_name().unwrap().to_string_lossy()
                                    ),
                                    p.file_name().unwrap().to_string_lossy()
                                ),
                            )
                        })
                        .collect::<Vec<_>>()
                } else {
                    u.get_catalog()
                        .iter()
                        .enumerate()
                        .filter_map(|(i, d)| {
                            d.split_once("   /   ").and_then(|(n, file)| {
                                (n == title.as_str()).then(|| (i, file.to_owned()))
                            })
                        })
                        .collect()
                };
                for (index, (i, name)) in rows
                    .iter()
                    .skip(self.file_scroll.max(0) as usize)
                    .enumerate()
                {
                    let y = 184 + index as i32 * 39;
                    if y > h - 125 {
                        break;
                    }
                    let a = f.btn(
                        599,
                        y,
                        w - 630,
                        36,
                        format!("    {name}"),
                        format!("layout:{i}"),
                        if *i as i32 == u.get_copy_index() {
                            0x224a6b
                        } else {
                            ROW
                        },
                    );
                    a.align = 0;
                }
                f.text(604,h-78,w-650,29,if self.snap>=0{"单击查看副本，右键单击可单独还原。还原前将备份现有布局。"}else{"右键单击布局文件进行复制，再右键单击目标游戏进行粘贴。重名文件将另存为副本。"},11,MUTED);
            }
            3 => {
                let x = (w + 189 - 960) / 2;
                let x = x.max(209);
                let width = (w - x - 20).min(960);
                f.text(x, 58, 370, 30, "应用设置", 20, WHITE).bold = true;
                f.text(
                    x,
                    87,
                    width - 132,
                    22,
                    "设置 Steam 安装位置、备份目录和保存选项。",
                    12,
                    DIM,
                );
                f.btn(x + width - 90, 68, 90, 30, "保存设置", "saveprefs", BLUE);
                f.tile(189, 119, w - 189, 1, EDGE);
                for (y, title) in [
                    (130, "Steam 安装位置"),
                    (242, "备份与快照"),
                    (399, "保存选项"),
                ] {
                    f.text(x, y, width, 25, title, 11, DIM).bold = true;
                }
                for (y, a, b, path, id) in [
                    (
                        158,
                        "Steam 安装目录",
                        format!("已识别 {} 个布局文件", u.get_catalog().row_count()),
                        self.settings.steam.clone(),
                        "steamdir",
                    ),
                    (
                        270,
                        "备份目录",
                        "存放布局快照和备份清单的文件夹".into(),
                        folder.display().to_string(),
                        "backupdir",
                    ),
                ] {
                    let hh = if y == 158 { 70 } else { 60 };
                    f.boxy(x, y, width, hh, SURF);
                    f.text(x + 17, y + 9, 254, 23, a, 14, WHITE);
                    f.text(x + 17, y + 32, 254, 19, b, 11, DIM);
                    let len = width - 367 - if y == 158 { 86 } else { 0 };
                    f.boxy(x + 277, y + hh / 2 - 19, len, 38, INPUT).action = id.into();
                    f.text(x + 293, y + hh / 2 - 19, len - 22, 38, path, 13, WHITE);
                    if y == 158 {
                        f.btn(x + width - 167, y + 21, 78, 28, "自动检测", "detect", KEY);
                    }
                    f.btn(
                        x + width - 81,
                        y + hh / 2 - 14,
                        63,
                        28,
                        "浏览…",
                        format!("browse:{id}"),
                        KEY,
                    );
                }
                f.boxy(x, 329, width, 56, SURF);
                f.text(x + 17, 336, 250, 23, "保留快照数", 13, WHITE);
                f.text(
                    x + 17,
                    358,
                    250,
                    20,
                    "超出数量的旧快照将移至 Archive 文件夹",
                    11,
                    DIM,
                );
                f.tile(x + 277, 355, 260, 4, KEY);
                let n = self.settings.keep as i32;
                f.tile(x + 277, 355, n * 260 / 100, 4, BLUE);
                f.boxy(x + 270 + n * 260 / 100, 350, 14, 14, WHITE).radius = 7;

                for j in 0..=50 {
                    f.tile(x + 277 + 5 * j, 346, 5, 24, 0).action =
                        format!("keep:{}", (j * 2).max(1)).into();
                }
                f.btn(x + 550, 346, 62, 22, format!("{n}  份"), "retention", ROW)
                    .font = 12;
                f.boxy(x, 427, width, 56, SURF);
                f.text(x + 17, 434, 264, 21, "保存布局前确认", 13, WHITE);
                f.text(
                    x + 17,
                    456,
                    width - 88,
                    20,
                    "手动保存至 Steam 原布局文件前，询问是否继续",
                    11,
                    DIM,
                );
                f.toggle(x + width - 57, 445, self.settings.confirm, "confirm");
            }
            _ => {
                f.text(209, 58, 430, 32, "组件管理", 20, WHITE).bold = true;
                f.text(
                    209,
                    89,
                    550,
                    18,
                    "根据需要安装驱动或启用布局同步功能。",
                    12,
                    DIM,
                );
                f.btn(w - 318, 69, 78, 28, "重新检测", "refresh", KEY);
                f.btn(w - 230, 69, 103, 28, "重新安装驱动", "installall", KEY);
                let n = self.flags.iter().filter(|b| **b).count();
                let ok = n == self.flags.len();
                let drivers_ready = self.flags[2] && self.flags[3];
                f.btn(
                    w - 117,
                    69,
                    96,
                    28,
                    if drivers_ready {
                        "驱动已就绪"
                    } else {
                        "安装缺失驱动"
                    },
                    if drivers_ready { "" } else { "install" },
                    if drivers_ready { ROW } else { BLUE },
                );
                f.boxy(209, 119, w - 230, 40, SURF);
                f.tile(210, 120, 4, 38, if ok { GREEN } else { 0xd4894a });
                f.text(
                    230,
                    119,
                    w - 386,
                    40,
                    if ok {
                        "所有组件均已就绪。"
                    } else {
                        "部分组件尚未就绪，请查看下方说明。"
                    },
                    12,
                    WHITE,
                );
                f.text(w - 109, 119, 80, 40, format!("{n} / 5 就绪"), 11, GREEN);
                f.boxy(209, 173, w - 230, h - 382, SURF);
                f.boxy(209, 173, w - 230, 34, ROW);
                f.text(226, 173, 235, 34, "组件及用途", 11, DIM);
                f.text(w - 219, 173, 90, 34, "状态", 11, DIM);
                f.text(w - 60, 173, 38, 34, "操作", 11, DIM);
                let rh = ((h - 416) / 5).min(70);
                for (i, (a, b, c, btn, id)) in [
                    (
                        "Steam 客户端",
                        "通过 Steam Input 读取手柄映射",
                        self.settings.steam.as_str(),
                        "打开 Steam 目录",
                        "steamfolder",
                    ),
                    (
                        "手柄映射组件",
                        "检测手柄并输出映射后的按键信号",
                        "随本应用提供，无需单独安装",
                        "检查内置文件",
                        "refresh",
                    ),
                    (
                        "USB/IP 虚拟手柄驱动",
                        "让 Windows 识别本应用创建的虚拟手柄",
                        "用于全局模式下的虚拟手柄输出",
                        "离线安装",
                        "manage:6",
                    ),
                    (
                        "HidHide 驱动",
                        "限制其他应用访问实体手柄，避免重复输入",
                        "可在「手柄访问」中设置",
                        "离线安装",
                        "manage:7",
                    ),
                    (
                        "Steam 布局同步",
                        "通过 Steam 远程调试功能同步手柄布局",
                        "启用后需重启 Steam",
                        if self.flags[4] { "已就绪" } else { "启用" },
                        "cef",
                    ),
                ]
                .iter()
                .enumerate()
                {
                    let y = 207 + (i as i32) * rh;
                    let ready = self.flags[i];
                    f.tile(210, y + rh - 1, w - 232, 1, EDGE);
                    f.dot(226, y + rh / 2, if ready { GREEN } else { 0xf19645 });
                    f.text(246, y + 6, w - 560, 21, *a, 13, INK).bold = true;
                    f.text(246, y + 26, w - 550, 17, b, 12, DIM);
                    if rh > 61 {
                        f.text(246, y + 44, w - 550, 17, c, 11, MUTED);
                    }
                    f.btn(
                        w - 234,
                        y + rh / 2 - 10,
                        52,
                        20,
                        if ready { "已就绪" } else { "缺失" },
                        "",
                        if ready { 0x64a722 } else { 0xc06739 },
                    )
                    .font = 11;
                    f.btn(w - 146, y + rh / 2 - 14, 107, 28, btn, id, KEY).font = 12;
                }
                f.boxy(209, h - 197, w - 230, 152, INPUT);
                f.boxy(209, h - 197, w - 230, 46, ROW);
                f.text(224, h - 197, 120, 46, "安装日志", 11, DIM);
                f.btn(w - 75, h - 188, 38, 28, "清空", "clearlog", KEY).font = 12;
                f.text(222, h - 150, w - 260, 30, &self.settings.log, 11, WHITE);
            }
        }
    }
    fn macro_view(&self, f: &mut Frame, u: &Studio, d: &timeline::Timeline) {
        let (x, y) = ((f.w - 1020) / 2, (f.h - 710) / 2);
        f.tile(0, 0, f.w, f.h, 0xaa080b11).action = "dismiss".into();
        f.tile(x, y, 1020, 710, 0x000001).action = "block".into();
        f.tile(x + 14, y + 10, 992, 690, BG).action = "block".into();
        let title = NAMES
            .iter()
            .position(|s| u.get_input_name() == *s)
            .filter(|&i| i < 4)
            .map(|i| glyph(u.get_mode(), i).to_owned())
            .unwrap_or_else(|| u.get_input_name().to_string());
        f.text(
            x + 15,
            y + 6,
            609,
            33,
            format!(
                "{}  ·  {}  ·  宏编辑器",
                title,
                edit::LABELS[u.get_trigger_index().clamp(0, 5) as usize]
            ),
            20,
            WHITE,
        )
        .bold = true;
        let lanes = d.view();
        let span = lanes.iter().map(|v| v.0).max().unwrap_or(0);
        f.text(
            x + 630,
            y + 9,
            376,
            27,
            format!(
                "{} 条序列    ·    {} 组    ·    {span} ms",
                lanes.len(),
                d.count()
            ),
            12,
            CYAN,
        )
        .align = 2;
        let mut left = x + 18;
        for (s, id, ww) in [
            ("↓↑ 添加按键", "macroadd", 91),
            ("Ⅱ  延迟", "delayadd", 58),
            (&format!("{} ms", u.get_delay())[..], "delaybase", 88),
            ("＋ 序列", "ma:4", 58),
            ("▶ 预览", "preview", 57),
            ("←", "prev", 29),
            ("→", "next", 29),
            ("复制", "ma:10", 43),
            ("删除", "ma:5", 43),
        ] {
            if id == "delaybase" {
                let a = f.btn(left, y + 47, 58, 27, u.get_delay(), id, INPUT);
                a.edge = col(0x42576c);
                a.font = 12;
                f.text(left + 63, y + 46, 25, 28, "ms", 12, WHITE).action = id.into();
            } else {
                f.btn(left, y + 46, ww, 28, s, id, KEY).font = 12;
            }
            left += ww + 7;
        }
        f.text(
            x + 18,
            y + 82,
            960,
            21,
            "拖动按键或延迟块可调整顺序，双击可编辑。各序列同时开始，延迟分别计算。",
            12,
            DIM,
        );
        f.boxy(x + 14, y + 108, 992, 312, 0x192531);
        let start = u.get_lane().max(0) as usize / 4 * 4;
        if lanes.len() > 4 {
            if start > 0 {
                f.btn(
                    x + 826,
                    y + 77,
                    80,
                    26,
                    "上一页",
                    format!("lane:{}", start - 1),
                    KEY,
                );
            }
            if start + 4 < lanes.len() {
                f.btn(
                    x + 916,
                    y + 77,
                    80,
                    26,
                    "下一页",
                    format!("lane:{}", start + 4),
                    KEY,
                );
            }
        }
        for (n, (ms, items)) in lanes.iter().enumerate().skip(start) {
            let yy = y + 121 + (n - start) as i32 * 67;
            if yy > y + 380 {
                break;
            }
            f.btn(
                x + 26,
                yy,
                133,
                34,
                format!("序列 {}  ·   {ms} ms", n + 1),
                format!("lane:{n}"),
                if n == u.get_lane() as usize { KEY } else { ROW },
            )
            .ink = col(CYAN);
            let mut left = x + 166 - self.scroll;
            for (i, (s, tm)) in items.iter().enumerate() {
                let ww = if s.ends_with("ms") {
                    81
                } else {
                    (s.chars().count() as i32 * 10 + 7).clamp(38, 142)
                };
                if left >= x + 160 && left + ww <= x + 1003 {
                    let a = f.btn(
                        left,
                        yy,
                        ww,
                        34,
                        if s.ends_with("ms") {
                            format!("Ⅱ   {s}")
                        } else {
                            s.clone()
                        },
                        format!("block:{n}:{i}"),
                        if s.ends_with("↑") {
                            0x655480
                        } else if s.ends_with("↓") {
                            0x185980
                        } else {
                            0x324052
                        },
                    );
                    a.kind = 6;
                    a.lane = n as i32;
                    a.seq = i as i32;
                    a.font = 12;
                    if (n == u.get_lane() as usize && i == u.get_block() as usize)
                        || self
                            .preview
                            .is_some_and(|p| p.elapsed().as_millis().abs_diff(*tm as u128) < 90)
                    {
                        a.edge = col(0xffdc27);
                    }
                }
                left += ww + 6;
            }
        }
        if d.overlaps() {
            f.text(
                x + 26,
                y + 374,
                934,
                30,
                "多条序列在同一时段按住同一按键，Steam 可能合并这些输入。",
                12,
                0xffbc55,
            );
        }
        f.text(
            x + 16,
            y + 423,
            204,
            31,
            "选择按键即可添加按下和抬起动作。",
            12,
            CYAN,
        );
        for (i, (s, id)) in [
            ("按抬起顺序依次按下", "ma:12"),
            ("＋ 同时按键", "simul"),
            ("移除最后一个按键", "ma:13"),
            ("删除空序列", "ma:11"),
        ]
        .iter()
        .enumerate()
        {
            let disabled = i == 0 && !d.can_stagger();
            let b = f.btn(
                x + [217, 354, 444, 568][i],
                y + 426,
                [129, 82, 116, 78][i],
                28,
                s,
                if disabled { "block" } else { id },
                if disabled { 0x252b33 } else { KEY },
            );
            b.font = 12;
            if disabled {
                b.ink = col(MUTED);
            }
        }
        for (tab, title, dx, ww) in [
            (2, "手柄", 20, 178),
            (0, "键盘", 207, 622),
            (1, "鼠标  /  数字键盘", 838, 164),
        ] {
            f.text(x + dx, y + 456, ww, 22, title, 11, CYAN);
            self.palette(f, u, x + dx, y + 481, ww, tab, true, "");
        }
        f.text(x+15,y+636,982,23,"开始延迟从序列起点算到按下，结束延迟按该键的按住时长计算，每项最多 1000 毫秒。预览按轻触估算，实际释放时间取决于实体按键的按住时长。",11,DIM);
        let status = u.get_status();
        f.text(
            x + 15,
            y + 667,
            764,
            28,
            if status.ends_with("份配置 · 点击打开") || status.is_empty() {
                "保存后，选择原按键即可再次编辑宏。".into()
            } else {
                status
            },
            12,
            DIM,
        );
        f.btn(x + 796, y + 669, 80, 28, "取消", "dismiss", KEY);
        f.btn(x + 889, y + 667, 116, 32, "保存宏", "ma:2", BLUE);
    }

    fn virtuals(&self, f: &mut Frame, p: &Profile) {
        let w = f.w;
        f.text(419, 109, 340, 32, "虚拟菜单", 19, WHITE).bold = true;
        f.text(
            419,
            137,
            w - 815,
            23,
            "创建径向轮盘、触摸网格或快捷栏，并将其快速绑定到触控板或摇杆。",
            12,
            DIM,
        );
        for (i, label) in ["＋ 新建径向菜单", "＋ 新建触摸菜单", "＋ 新建快捷栏"]
            .iter()
            .enumerate()
        {
            f.btn(
                w - 365 + i as i32 * 122,
                120,
                if i == 2 { 99 } else { 112 },
                28,
                label,
                format!("newmenu:{i}"),
                if i == 0 { BLUE } else { KEY },
            )
            .font = 12;
        }
        let menus = p.menus();
        if menus.is_empty() {
            f.boxy(419, 178, 520, 88, SURF).radius = 6;
            f.text(438, 190, 459, 27, "尚未创建任何虚拟菜单", 13, WHITE)
                .bold = true;
            f.text(
                438,
                216,
                488,
                19,
                "请在右上角选择要创建的菜单类型。",
                12,
                DIM,
            );
            f.text(
                438,
                233,
                467,
                20,
                "创建后可将菜单绑定到摇杆或触控板。",
                12,
                DIM,
            );
            return;
        }
        let capacity = ((f.h - 207) / 40).max(1) as usize;
        let first = (self.scroll.max(0) as usize / 40).min(menus.len().saturating_sub(capacity));
        for (index, (name, _)) in menus.iter().enumerate().skip(first).take(capacity) {
            f.btn(
                420,
                175 + (index - first) as i32 * 40,
                202,
                36,
                name,
                format!("menu:{index}"),
                if index == self.selected_menu {
                    BLUE
                } else {
                    KEY
                },
            );
        }
        if let Some((name, items)) = menus.get(self.selected_menu) {
            f.boxy(638, 175, w - 660, f.h - 225, SURF);
            f.text(651, 181, w - 935, 30, name, 16, WHITE);
            for (i, (label, id)) in [
                ("重命名", "vmrename"),
                ("绑定到…", "vmbind"),
                ("＋ 添加", "vmadd"),
                ("删除", "vmdel"),
            ]
            .iter()
            .enumerate()
            {
                f.btn(w - 312 + i as i32 * 70, 182, 66, 28, label, id, KEY)
                    .font = 12;
            }
            let offset = self
                .scroll
                .clamp(0, (items.len() as i32 * 43 - (f.h - 281)).max(0));
            for (i, label) in items.iter().enumerate() {
                let y = 230 + i as i32 * 43 - offset;
                if y < 225 || y + 36 > f.h - 50 {
                    continue;
                }
                f.btn(657, y, w - 894, 36, label, format!("vmpick:{i}"), KEY);
                for (n, cmd) in ["up", "down", "remove"].iter().enumerate() {
                    f.btn(
                        w - 224 + n as i32 * 60,
                        y,
                        54,
                        36,
                        ["↑", "↓", "移除"][n],
                        format!("vm{cmd}:{i}"),
                        ROW,
                    );
                }
            }
        }
    }
    fn picker(&self, f: &mut Frame, u: &Studio) {
        let (x, y) = f.dialog(940, 640, "选择指令");
        f.tile(x + 1, y + 1, 938, 89, BASE);
        f.text(x + 19, y + 7, 215, 37, "选择指令", 16, WHITE).bold = true;
        let value = u
            .get_rows()
            .row_data(u.get_selected() as usize)
            .map_or("未绑定".to_string(), |b| output(&b.output));
        let key = NAMES
            .iter()
            .position(|n| *n == u.get_input_name().as_str())
            .map_or("按键", |i| glyph(u.get_mode(), i));
        f.btn(
            x + 95,
            y + 15,
            135,
            23,
            format!("{key} · 当前：{value}"),
            "",
            ROW,
        )
        .font = 11;
        f.text(x + 685, y + 12, 48, 28, "显示名", 12, DIM);
        if self.edit.is_empty() {
            f.field(x + 737, y + 13, 148, 28);
        }
        f.icon(x + 892, y + 8, 38, 38, "\u{e711}", "dismiss", DIM);
        f.tile(x + 1, y + 52, 938, 1, EDGE);
        let mut dx = 13;
        for (i, s) in ["手柄", "键盘", "数字键盘", "鼠标", "操作集", "系统", "视角"]
            .iter()
            .enumerate()
        {
            let width = if i == 2 {
                80
            } else if i == 4 {
                67
            } else {
                54
            };
            let a = f.btn(x + dx, y + 54, width, 34, s, format!("picktab:{i}"), BASE);
            a.ink = col(if self.sub == i { WHITE } else { DIM });
            if self.sub == i {
                f.tile(x + dx, y + 88, width, 2, BLUE);
            }
            dx += width;
        }
        f.tile(x + 1, y + 90, 938, 54, SURF);
        let filter = if self.filter.is_empty() {
            "搜索按键或指令，例如空格、Shift、滚轮或截图…"
        } else {
            &self.filter
        };
        let btn = f.btn(
            x + 19,
            y + 101,
            if self.sub == 1 { 719 } else { 901 },
            32,
            format!("    {filter}"),
            "picksearch",
            INPUT,
        );
        btn.align = 0;
        btn.font = 12;
        btn.ink = col(DIM);
        if self.sub == 1 {
            f.btn(
                x + 752,
                y + 102,
                169,
                30,
                if self.listen {
                    "按下任意键…"
                } else {
                    "●  从键盘录入"
                },
                "listen",
                KEY,
            )
            .font = 12;
        }
        f.tile(x + 1, y + 144, 938, 441, BG);
        if !self.filter.is_empty() {
            let mut i = 0;
            for (n, (label, cmd)) in all_choices(u.get_mode()).iter().enumerate() {
                if format!("{label} {cmd}")
                    .to_lowercase()
                    .contains(&self.filter.to_lowercase())
                {
                    if i < 60 {
                        f.btn(
                            x + 18 + i % 6 * 151,
                            y + 164 + i / 6 * 38,
                            146,
                            33,
                            label,
                            format!("key:{n}"),
                            KEY,
                        );
                    }
                    i += 1;
                }
            }
        } else {
            match self.sub {
                0 => {
                    let t = f.tile(x + 181, y + 215, 578, 315, 0);
                    t.kind = 1;
                    t.photo = self.art[u.get_mode() as usize].clone();
                    for (i, (tx, ty)) in [
                        (628, 362),
                        (669, 322),
                        (587, 322),
                        (628, 281),
                        (315, 224),
                        (624, 224),
                        (315, 194),
                        (624, 194),
                        (396, 389),
                        (543, 389),
                        (429, 297),
                        (511, 297),
                        (282, 322),
                        (312, 292),
                        (312, 352),
                        (342, 322),
                    ]
                    .iter()
                    .enumerate()
                    {
                        let (ww, hh) = if (4..8).contains(&i) {
                            (85, 25)
                        } else if (10..12).contains(&i) {
                            (48, 24)
                        } else if i >= 12 {
                            (30, 30)
                        } else {
                            (38, 38)
                        };
                        let a = f.btn(
                            x + tx - ww / 2,
                            y + ty - hh / 2,
                            ww,
                            hh,
                            &all_choices(u.get_mode())[key_index(2, i)].0,
                            format!("key:{}", key_index(2, i)),
                            ROW,
                        );
                        a.radius = if ww >= 70 || i >= 12 { 4 } else { hh / 2 };
                        a.edge = col(0x465361);
                        a.bold = true;
                    }
                }
                _ => {
                    if self.sub == 1 {
                        f.boxy(x + 38, y + 220, 864, 295, SURF).edge = col(KEY);
                    } else if self.sub == 2 {
                        f.boxy(x + 221, y + 215, 498, 302, SURF).edge = col(KEY);
                    } else if self.sub == 3 {
                        f.boxy(x + 345, y + 207, 142, 305, SURF).radius = 71;
                        f.tile(x + 346, y + 319, 139, 1, KEY);
                        f.tile(x + 416, y + 210, 1, 110, KEY);
                        f.boxy(x + 403, y + 255, 27, 51, SURF).radius = 14;
                        for py in [351, 404] {
                            f.boxy(x + 341, y + py, 18, 36, SURF).radius = 6;
                        }
                    }
                    for (j, &(label, _, dx, dy, ww, hh)) in
                        picker::TABS[self.sub].iter().enumerate()
                    {
                        let a = f.btn(
                            x + dx,
                            y + dy,
                            ww,
                            hh,
                            label,
                            format!("special:{j}"),
                            0x252b35,
                        );
                        a.edge = col(0x454b57);
                        a.font = 12;
                        a.bold = true;
                    }
                }
            }
        }
        f.tile(x + 1, y + 585, 938, 54, BASE);
        f.btn(x + 20, y + 597, 116, 30, "移除 / 清空指令", "clear", KEY)
            .ink = col(0xe75b3d);
        f.text(
            x + 215,
            y + 592,
            490,
            40,
            "选择指令后立即应用。如需设置参数，请在提示中确认。按 Esc 关闭。",
            11,
            DIM,
        )
        .align = 1;
        f.btn(x + 859, y + 597, 61, 30, "取消", "dismiss", KEY);
    }
    fn drawer(&self, f: &mut Frame, u: &Studio, p: &Profile) {
        let props = self.popup == "props";
        let width = if props { 360 } else { 460 };
        let x = f.w - width;
        let y = 97;
        f.tile(189, y, x - 189, f.h - 126, 0x66000000).action = "dismiss".into();
        f.tile(x, y, width, f.h - 126, SURF).action = "block".into();
        let set = u.get_set_index() as usize;
        let row = u.get_selected() as usize;
        let clip = |frame: &mut Frame, from: usize, top: i32, bottom: i32| {
            for item in &mut frame.v[from..] {
                let end = (item.y + item.h).min(bottom);
                item.y = item.y.max(top);
                item.h = (end - item.y).max(0);
                if item.h == 0 {
                    item.action = "".into();
                }
            }
        };
        let thumb = |frame: &mut Frame, top: i32, max: i32| {
            if max <= 0 {
                return;
            }
            let view = frame.h - top - 30;
            let bar = (view * view / (view + max)).max(20);
            frame.tile(frame.w - 7, top, 6, view, BASE);
            frame
                .tile(
                    frame.w - 7,
                    top + (view - bar) * self.menu_scroll.clamp(0, max) / max,
                    6,
                    bar,
                    KEY,
                )
                .radius = 3;
        };
        if props {
            f.text(x + 17, y + 8, 270, 26, "指令设置", 15, WHITE).bold = true;
            let (raw, _) = p.command_label(set, row);
            let act = u.get_trigger_index().clamp(0, 5) as usize;
            let src = u.get_input_name();
            let badge = NAMES
                .iter()
                .position(|s| *s == src.as_str())
                .map_or(src.as_str(), |i| glyph(u.get_mode(), i));
            let trigger = if act == 0 {
                "常规按压"
            } else {
                edit::LABELS[act]
            };
            let label = u
                .get_rows()
                .row_data(row)
                .map(|r| output(&r.output))
                .unwrap_or_default();
            f.text(
                x + 17,
                y + 32,
                311,
                19,
                format!("{badge} · {trigger} · {label}"),
                12,
                CYAN,
            );
            let detail = if raw.starts_with("controller_action") {
                u.get_rows()
                    .row_data(row)
                    .map(|r| r.output.to_string())
                    .unwrap_or_default()
            } else {
                raw
            };
            f.text(x + 17, y + 48, 300, 18, detail, 11, MUTED);
            f.tile(x, y + 75, width, 1, EDGE);
            f.tile(x, y + 76, width, 34, BASE);
            f.text(x + 15, y + 76, 300, 34, "快捷操作", 11, DIM);
            f.tile(x, y + 110, width, 192, ROW);
            for (i, (top, s, id)) in [
                (110, "更改指令", "picker"),
                (196, "＋  添加额外指令 (Extra Command)", "extra"),
                (232, "↳  添加子指令 (Sub Command)", "macro"),
                (267, "移除指令", "clear"),
            ]
            .iter()
            .enumerate()
            {
                let a = f.btn(x + 1, y + top, width - 9, 35, format!("    {s}"), id, ROW);
                a.align = 0;
                a.font = 12;
                a.ink = col(if i == 3 {
                    0xe65544
                } else if i == 0 {
                    CYAN
                } else {
                    INK
                });
                f.tile(x + 2, y + top + 35, width - 10, 1, EDGE);
            }
            f.text(x + 264, y + 110, 73, 35, "选择指令 ›", 11, MUTED)
                .align = 2;
            f.text(x + 15, y + 150, 52, 42, "重命名", 12, DIM);
            if self.edit.is_empty() {
                f.field(x + 61, y + 157, 223, 28);
                if let Some(field) = f.v.last_mut() {
                    field.edge = col(EDGE);
                }
            }
            f.btn(x + 292, y + 157, 45, 28, "保存", "savelabel", KEY);
            f.tile(x, y + 302, width, 36, BASE);
            f.text(x + 15, y + 305, 315, 30, "激活方式", 11, DIM);
            f.tile(x, y + 338, width, 54, ROW);
            let a = f.btn(
                x + 16,
                y + 350,
                321,
                30,
                format!(
                    "  {} ({})",
                    if act == 0 {
                        "常规按压"
                    } else {
                        edit::LABELS[act]
                    },
                    edit::TRIGGERS[act]
                ),
                "actkind",
                KEY,
            );
            a.align = 0;
            a.font = 12;
            f.icon(x + 305, y + 350, 27, 30, "\u{e70d}", "actkind", DIM)
                .font = 10;
            f.tile(x, y + 393, width, 36, BASE);
            f.text(x + 15, y + 393, 300, 36, "行为与连发", 11, DIM);
            if act == 5 {
                f.btn(
                    x + 159,
                    y + 396,
                    173,
                    30,
                    format!("修饰键 · {}", CHORD[self.modifier].1),
                    "chord",
                    KEY,
                );
            }
            let repeat = p.read_setting(set, row, "", "hold_repeats").as_deref() == Some("1");
            let timing_count = 2 + i32::from(repeat) + i32::from(matches!(act, 1 | 2));
            let max = (y + 429 + 255 + 36 + timing_count * 54 + 42 + 12 - (f.h - 29)).max(0);
            let mut yy = y + 429 - self.menu_scroll.clamp(0, max);
            let from = f.v.len();
            for (label, key) in [
                ("按住以重复 (连发)", "hold_repeats"),
                ("切换模式 (Toggle)", "toggle"),
                ("指令循环 (Cycle)", "cycle"),
                ("可中断 (Interruptable)", "interruptable"),
                ("反转输入 (Invert)", "invert"),
            ] {
                if yy + 51 > y + 429 && yy < f.h - 29 {
                    f.tile(x, yy, width - 7, 50, ROW);
                    f.tile(x, yy + 50, width - 7, 1, EDGE);
                    f.text(x + 15, yy + 6, 255, 21, label, 13, INK);
                    let help = match key {
                        "hold_repeats" => "按住按键时按固定间隔连续触发",
                        "toggle" => "按一次保持按下，再按一次释放",
                        "cycle" => "每次按下依次触发下一条额外指令",
                        "interruptable" => "允许其他触发方式中断当前指令",
                        _ => "未按下时保持输出，按下时释放",
                    };
                    f.text(x + 15, yy + 24, 270, 18, help, 11, MUTED);
                    f.toggle(
                        x + 298,
                        yy + 15,
                        p.read_setting(set, row, "", key).as_deref() == Some("1"),
                        &format!("flag:{key}"),
                    );
                }
                yy += 51;
            }
            if yy + 35 > y + 429 && yy < f.h - 29 {
                f.tile(x, yy, width - 7, 35, BASE);
                f.text(x + 15, yy, 302, 35, "延迟与触感反馈", 11, DIM);
            }
            yy += 36;
            for (label, key) in [
                ("开始延迟", "delay_start"),
                ("结束延迟", "delay_end"),
                ("重复间隔", "repeat_rate"),
                ("长按时间", "long_press_time"),
                ("双击时间", "double_tap_time"),
            ] {
                if key == "long_press_time" && act != 2
                    || key == "double_tap_time" && act != 1
                    || key == "repeat_rate" && !repeat
                {
                    continue;
                }
                if yy + 54 > y + 429 && yy < f.h - 29 {
                    let (lo, hi, default) = advanced::bounds(key);
                    let val = p
                        .read_setting(set, row, "", key)
                        .and_then(|v| v.parse::<i32>().ok())
                        .unwrap_or(default);
                    f.tile(x, yy, width - 7, 54, ROW);
                    let a = f.btn(
                        x + 14,
                        yy + 4,
                        332,
                        29,
                        format!(" {label}"),
                        format!("timing:{key}"),
                        ROW,
                    );
                    a.align = 0;
                    a.ink = col(DIM);
                    a.font = 12;
                    f.text(x + 222, yy + 4, 112, 29, format!("{val} ms"), 11, CYAN)
                        .align = 2;
                    f.tile(x + 22, yy + 38, 314, 4, KEY);
                    let range = (i64::from(hi) - i64::from(lo)).max(1);
                    let v = ((i64::from(val.clamp(lo, hi)) - i64::from(lo)) * 314 / range) as i32;
                    if v > 0 {
                        f.tile(x + 22, yy + 38, v, 4, BLUE);
                    }
                    f.tile(x + 15 + v, yy + 33, 14, 14, BLUE).radius = 7;
                    f.tile(x + 16 + v, yy + 34, 12, 12, WHITE).radius = 6;
                    // The pointer only has 314 logical pixels. Keep both endpoints reachable,
                    // even when the VDF allows more distinct values than the track can show.
                    let step = if matches!(key, "long_press_time" | "double_tap_time") {
                        25
                    } else {
                        10
                    };
                    let ticks = ((range + step - 1) / step).clamp(1, 314);
                    for m in 0..=ticks {
                        let left = if m == 0 {
                            -7
                        } else {
                            ((2 * m - 1) * 314 / (2 * ticks)) as i32
                        };
                        let right = if m == ticks {
                            321
                        } else {
                            ((2 * m + 1) * 314 / (2 * ticks)) as i32
                        };
                        let value = i64::from(lo) + (range * m + ticks / 2) / ticks;
                        f.tile(x + 22 + left, yy + 30, right - left, 20, 0).action =
                            format!("rawtime:{key}:{value}").into();
                    }
                }
                yy += 54;
            }
            if yy + 42 > y + 429 && yy < f.h - 29 {
                let idx = p
                    .read_setting(set, row, "", "haptic_intensity")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(1)
                    .min(3);
                f.tile(x, yy, width - 7, 42, ROW);
                f.text(x + 16, yy, 192, 39, "触感强度", 12, INK);
                f.btn(
                    x + 223,
                    yy + 5,
                    112,
                    28,
                    format!("{} ({idx})    ▼", group_values("haptic_intensity")[idx]),
                    "vibration",
                    KEY,
                );
            }
            let bottom = f.h - 29;
            clip(f, from, y + 429, bottom);
            thumb(f, y + 77, max);
        } else {
            f.tile(x, y + 99, width, f.h - y - 128, SIDE);
            f.btn(x + 18, y + 13, 110, 28, "    返回编辑布局", "dismiss", KEY)
                .font = 12;
            f.icon(x + 23, y + 13, 22, 28, "\u{e72b}", "dismiss", INK)
                .font = 12;
            f.btn(x + 323, y + 13, 86, 28, "    恢复默认", "resetgroup", KEY)
                .font = 12;
            f.icon(x + 327, y + 13, 22, 28, "\u{e7a7}", "resetgroup", INK)
                .font = 12;

            let (gid, mode) = p
                .describe_group(set, &self.group)
                .unwrap_or_else(|| ("—".into(), "未启用".into()));
            let title = match mode.as_str() {
                "four_buttons" => "面键",
                "switches" => "背键 / 侧键",
                "joystick_move" => "摇杆",
                "dpad" => "十字键",
                "trigger" => "扳机",
                "single_button" => "单键",
                _ => &self.group,
            };
            f.text(
                x + 17,
                y + 49,
                280,
                26,
                format!("{title} · 组设置"),
                15,
                WHITE,
            )
            .bold = true;
            f.text(x + 17, y + 70, 300, 20, format!("Group  #{gid}"), 11, MUTED);
            let mw = 17 + mode.chars().count() as i32 * 6;

            let badge = f.btn(x + 444 - mw, y + 58, mw, 21, &mode, "", 0x14354d);
            badge.font = 11;
            badge.ink = col(CYAN);
            badge.edge = col(BLUE);
            f.tile(x, y + 98, 460, 1, EDGE);
            let category = category(&self.group);
            let rows = crate::advanced::controls(&self.group);
            let row_height = |key: &str, limit: i32| {
                if matches!(key, "deadzone_shape" | "haptic_intensity") {
                    69
                } else if !group_values(key).is_empty() || limit == 1 {
                    50
                } else {
                    63
                }
            };
            let preview = match category {
                2 | 4 => 169,
                3 => 119,
                _ => 0,
            };
            let sections = if preview == 0 { 23 } else { 23 + 34 };
            let content = preview
                + sections
                + rows
                    .iter()
                    .map(|&(_, key, _, limit)| row_height(key, limit) + 6)
                    .sum::<i32>();
            let max = (y + 113 + content + 9 - (f.h - 29)).max(0);
            let gutter = if max > 0 { 8 } else { 0 };
            let mut yy =
                y + 113 - self.menu_scroll.clamp(0, max) - if preview == 0 { 3 } else { 0 };
            let from = f.v.len();
            let read = |key: &str, d: i32| {
                p.read_setting(set, row, &self.group, key)
                    .and_then(|s| s.parse::<i32>().ok())
                    .unwrap_or(d)
            };
            if category == 2 || category == 4 {
                if yy + 158 > y + 99 {
                    f.boxy(x + 17, yy, 427 - gutter, 158, SURF).radius = 6;
                    f.boxy(x + 32, yy + 13, 132, 132, INPUT);
                    let a = read("deadzone_inner_radius", 6553).clamp(0, 32767);
                    let b = read("deadzone_outer_radius", 32767).clamp(0, 32767);
                    let c = read("edge_binding_radius", 24995).clamp(0, 32767);
                    let shape = read("deadzone_shape", 0).clamp(0, 2);
                    for (j, (label, value)) in [
                        ("内圈死区", a),
                        ("外圈上限", b),
                        ("外环绑定", c),
                        ("死区形状", shape),
                    ]
                    .iter()
                    .enumerate()
                    {
                        let color = [0xf05e35, CYAN, 0xffbc36, INK][j];
                        let top = yy + 50 + j as i32 * 21;
                        f.text(x + 178, top, 131, 19, label, 12, DIM);
                        let name = if j == 3 {
                            ["十字", "圆形", "方形"][shape as usize].into()
                        } else {
                            format!("{}%", (*value * 100 + 16000) / 32767)
                        };
                        f.text(x + 334 - gutter, top, 95, 19, name, 11, color).align = 2;
                    }
                    f.text(
                        x + 178,
                        yy + 21,
                        242 - gutter,
                        28,
                        "死区与外环预览",
                        13,
                        WHITE,
                    )
                    .bold = true;
                    for (index, (val, colr, fill)) in [
                        (b, BLUE, 0x153145),
                        (c, 0xe7a434, 0),
                        (a, 0xe85a37, 0x331306),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let r = (val * 56 + 16383) / 32767;
                        if r <= 0 {
                            continue;
                        }
                        if index == 1 && shape != 2 {
                            for segment in 0..36 {
                                let angle = std::f64::consts::TAU * segment as f64 / 36.;
                                for j in 0..4 {
                                    let step = angle + j as f64 / r.max(1) as f64;
                                    let dx = (r as f64 * step.cos()).round() as i32;
                                    let dy = (r as f64 * step.sin()).round() as i32;
                                    f.tile(x + 98 + dx, yy + 79 + dy, 1, 1, colr);
                                }
                            }
                        } else if shape == 0 && index == 2 {
                            let fill = 0x331306;
                            f.tile(x + 98 - r / 2, yy + 23, r, 112, fill).edge = col(colr);
                            f.tile(x + 42, yy + 79 - r / 2, 112, r, fill).edge = col(colr);
                            f.tile(x + 98 - r / 2, yy + 79 - r / 2, r, r, fill);
                        } else {
                            let t = f.tile(x + 98 - r, yy + 79 - r, 2 * r, 2 * r, fill);
                            t.radius = if shape == 2 { 2 } else { r };
                            t.edge = col(colr);
                        }
                    }
                }
                yy += 169;
            } else if category == 3 {
                if yy + 108 > y + 99 {
                    let a = read("deadzone_inner_radius", 0).clamp(0, 32767);
                    let b = read("deadzone_outer_radius", 32767).clamp(0, 32767);
                    f.boxy(x + 17, yy, 427 - gutter, 108, SURF);
                    f.text(x + 32, yy + 8, 214, 26, "扳机模拟行程预览", 13, WHITE)
                        .bold = true;
                    f.text(
                        x + 213 - gutter,
                        yy + 8,
                        216,
                        26,
                        format!(
                            "{}% – {}% · {}",
                            a * 100 / 32767,
                            b * 100 / 32767,
                            group_values("adaptive_threshold")
                                .get(read("adaptive_threshold", 0).max(0) as usize)
                                .unwrap_or(&"默认")
                                .split(" (")
                                .next()
                                .unwrap_or("默认")
                        ),
                        11,
                        CYAN,
                    )
                    .align = 2;
                    f.boxy(x + 32, yy + 38, 397 - gutter, 38, INPUT);
                    let start = x + 34 + a * (393 - gutter) / 32767;
                    let end = x + 34 + b * (393 - gutter) / 32767;
                    f.tile(start.min(end), yy + 44, (end - start).abs(), 26, 0x143348)
                        .edge = col(if end < start { 0xf05e35 } else { BLUE });
                    for dx in [start, end] {
                        f.tile(dx, yy + 41, 2, 32, 0xfea831);
                    }
                    f.text(x + 32, yy + 78, 90, 21, "0% 松开", 11, DIM);
                    f.text(
                        x + 32,
                        yy + 78,
                        396 - gutter,
                        21,
                        "模拟行程区间 (起止点)",
                        11,
                        0xffbc36,
                    )
                    .align = 1;
                    f.text(x + 330 - gutter, yy + 78, 98, 21, "100% 全按", 11, DIM)
                        .align = 2;
                }
                yy += 119;
            }
            for (j, &(label, key, def, limit)) in rows.iter().enumerate() {
                let sub = match (category, j, key) {
                    (2, 0, _) => "方向键布局",
                    (3, 0, _) => "模拟输出与扳机行为",
                    (4, 0, _) => "输出与死区",
                    (_, 0, _) => "通用设置",
                    (2, _, "deadzone_inner_radius") => "死区与重叠",
                    (3, _, "deadzone_inner_radius") => "模拟行程与响应",
                    (4, _, "curve_exponent") => "响应曲线与反死区",
                    _ => "",
                };
                if !sub.is_empty() {
                    if j != 0 {
                        yy += 11;
                    }
                    if yy >= y + 99 && yy + 22 <= f.h - 29 {
                        f.text(x + 17, yy, 407, 22, sub, 11, DIM).bold = true;
                    }
                    yy += 23;
                }
                let entries = group_values(key);
                let segment = matches!(key, "deadzone_shape" | "haptic_intensity");
                let toggle = limit == 1;
                let hh = row_height(key, limit);
                if yy + hh > y + 99 && yy < f.h - 29 {
                    let value = read(key, def).clamp(0, limit);
                    f.boxy(x + 17, yy, 427 - gutter, hh, ROW);
                    if segment {
                        f.text(x + 30, yy + 4, 306, 24, label, 12, WHITE);
                        let cell = (405 - gutter) / entries.len() as i32;
                        for (j, title) in entries.iter().enumerate() {
                            let a = f.btn(
                                x + 30 + cell * j as i32,
                                yy + 31,
                                cell - 3,
                                28,
                                title,
                                format!("slide:{key}:{j}"),
                                if value == j as i32 { BLUE } else { ROW },
                            );
                            a.font = 12;
                            if value != j as i32 {
                                a.edge = col(EDGE);
                                a.ink = col(DIM);
                            }
                        }
                    } else if !entries.is_empty() {
                        f.text(x + 30, yy, 200, hh, label, 12, INK);
                        let a = f.btn(
                            x + 237 - gutter,
                            yy + 10,
                            194,
                            29,
                            format!("   {}", entries.get(value as usize).unwrap_or(&"默认")),
                            format!("option:{key}"),
                            KEY,
                        );
                        a.font = 12;
                        a.align = 0;
                        a.edge = col(EDGE);
                        f.icon(
                            x + 402 - gutter,
                            yy + 10,
                            27,
                            29,
                            "\u{e70d}",
                            &format!("option:{key}"),
                            DIM,
                        )
                        .font = 10;
                    } else if toggle {
                        f.text(x + 30, yy, 310, hh, label, 12, INK);
                        f.toggle(
                            x + 391 - gutter,
                            yy + 15,
                            value == 1,
                            &format!("slide:{key}:{}", 1 - value),
                        );
                    } else {
                        f.text(x + 30, yy + 4, 251, 26, label, 12, WHITE);
                        let val = if limit == 32767 {
                            format!("{}%", (value * 100 + 16383) / 32767)
                        } else if key == "hip_fire_timeout" {
                            format!("{value} ms")
                        } else if key == "custom_curve_exponent" {
                            format!("{:.2}", value as f64 / 100.)
                        } else {
                            value.to_string()
                        };
                        let t = f.btn(
                            x + 296 - gutter,
                            yy + 4,
                            134,
                            26,
                            &val,
                            format!("numeric:{key}"),
                            ROW,
                        );
                        t.ink = col(CYAN);
                        t.align = 2;
                        t.font = 11;
                        let track = 387 - gutter;
                        let v = (track * value + limit / 2) / limit;
                        f.tile(x + 30, yy + 40, track + 14, 4, KEY);
                        f.tile(x + 30, yy + 40, v + 7, 4, BLUE);
                        f.tile(x + 30 + v, yy + 35, 14, 14, BLUE).radius = 7;
                        f.tile(x + 31 + v, yy + 36, 12, 12, WHITE).radius = 6;
                        for j in 0..=50 {
                            let left = if j == 0 {
                                -7
                            } else {
                                track * (2 * j - 1) / 100
                            };
                            let right = if j == 50 {
                                track + 7
                            } else {
                                track * (2 * j + 1) / 100
                            };
                            f.tile(x + 37 + left, yy + 30, right - left, 24, 0).action =
                                format!("slide:{key}:{}", limit * j / 50).into();
                        }
                    }
                }
                yy += hh + 6;
            }
            let bottom = f.h - 29;
            clip(f, from, y + 99, bottom);
            thumb(f, y + 100, max);
        }
        f.icon(f.w - 48, y + 10, 35, 32, "\u{e711}", "dismiss", DIM)
            .font = if props { 13 } else { 11 };
    }
    fn overlays(&self, f: &mut Frame, u: &Studio, p: &Profile) {
        if u.get_timeline() {
            self.macro_view(f, u, &self.timeline.borrow());
        }
        match self.popup.as_str() {
            "" => {}
            "props" | "group" => self.drawer(f, u, p),
            "picker" => self.picker(f, u),
            "cursor" => {
                let (x, y) = ((f.w - 558) / 2, (f.h - 263) / 2);
                f.tile(0, 0, f.w, f.h, 0x88000000).action = "dismiss".into();
                f.tile(x, y, 558, 263, ROW).action = "block".into();
                f.text(x + 22, y + 17, 424, 33, "全局操作集选项", 19, WHITE)
                    .bold = true;
                f.text(
                    x + 22,
                    y + 52,
                    516,
                    21,
                    "游戏显示或隐藏鼠标光标时，Steam 可自动切换操作集。",
                    12,
                    INK,
                );
                f.text(
                    x + 22,
                    y + 69,
                    513,
                    21,
                    "此设置适用于当前布局的所有操作集。",
                    12,
                    INK,
                );
                for (i, n) in self.showing.iter().enumerate() {
                    let top = y + 104 + i as i32 * 44;
                    f.text(
                        x + 22,
                        top,
                        218,
                        34,
                        if i == 0 {
                            "光标显示时切换到"
                        } else {
                            "光标隐藏时切换到"
                        },
                        12,
                        INK,
                    );
                    f.btn(
                        x + 240,
                        top,
                        295,
                        34,
                        format!(
                            "  {}",
                            u.get_targets().row_data(*n as usize).unwrap_or_default()
                        ),
                        format!("target:{i}"),
                        KEY,
                    )
                    .align = 0;
                    f.icon(x + 511, top, 21, 34, "\u{e70d}", "", DIM).font = 10;
                }
                f.btn(x + 25, y + 204, 252, 34, "确认", "cursorok", BLUE);
                f.btn(x + 281, y + 204, 252, 34, "取消", "dismiss", KEY);
            }
            kind => {
                let mut entries = Vec::new();
                let mut add = |s: &str, id: &str| entries.push((s.to_owned(), id.to_owned()));
                let mut x = self.menu_xy.0;
                let mut y = self.menu_xy.1;
                let mut width = 227;
                match kind {
                    "files" => {
                        width = 411;
                        add("在 Steam 中选择布局…", "native");
                        add("打开本地布局文件…", "open");
                        add("创建默认手柄映射…", "create");
                        for (i, s) in u.get_catalog().iter().enumerate() {
                            if !u.get_game_mode() && !s.starts_with("SteamInput Studio") {
                                continue;
                            }
                            add(&s, &format!("pick:{i}"));
                        }
                        add("查看全部配置…", "nav:2");
                    }
                    "more" => {
                        for (s, id) in [
                            ("打开本地布局文件…", "open"),
                            ("另存副本", "save"),
                            ("应用改动   Ctrl+S", "apply"),
                            ("在 Steam 中编辑", "native"),
                            ("恢复上次保存的布局", "revert"),
                            ("控制器设置", "manage:4"),
                            ("通过 Steam 启动本应用…", "register"),
                        ] {
                            add(s, id);
                        }
                    }
                    "mode" => {
                        add("全局模式", "global");
                        add("游戏模式", "game");
                    }
                    "sets" | "pair" | "target" | "fromset" => {
                        if kind == "target" {
                            add("无", "choosecursor:0");
                        }
                        for (i, n) in u.get_sets().iter().enumerate() {
                            if matches!(kind, "pair" | "fromset") && i == u.get_set_index() as usize
                            {
                                continue;
                            }
                            let id = match kind {
                                "pair" => format!("pairto:{i}"),
                                "target" => format!("choosecursor:{}", i + 1),
                                "fromset" => format!("copyfrom:{i}"),
                                _ => format!("set:{i}"),
                            };
                            if kind == "sets" {
                                add(&format!("{n}  ·  #{}", p.sets[i].id), &id)
                            } else {
                                add(&n, &id)
                            }
                        }
                        if kind == "sets" {
                            width = 209;
                            add(
                                &format!(
                                    "操作集  ·  {}  ·  #{}",
                                    p.sets[u.get_set_index() as usize].title,
                                    p.sets[u.get_set_index() as usize].id
                                ),
                                "setmenu",
                            );
                            for (s, id) in [
                                ("重命名操作集", "rename"),
                                ("＋ 新建空白操作集", "newset"),
                                ("复制为新操作集", "cloneset"),
                                ("从其他操作集复制到此操作集", "fromset"),
                                ("清空操作集映射", "clearset"),
                                ("删除操作集", "delset"),
                            ] {
                                add(s, id);
                            }
                        }
                        if kind == "pair" {
                            width = 405;
                            if u.get_sets().row_count() < 2 {
                                add("请先新建操作集", "newset")
                            } else {
                                add("取消按住切换", "unpair");
                            }
                        }
                    }
                    "setmenu" => {
                        width = 209;
                        add(
                            &format!(
                                "操作集  ·  {}  ·  #{}",
                                p.sets[u.get_set_index() as usize].title,
                                p.sets[u.get_set_index() as usize].id
                            ),
                            "dismiss",
                        );
                        for (s, id) in [
                            ("重命名操作集", "rename"),
                            ("＋ 新建空白操作集", "newset"),
                            ("复制为新操作集", "cloneset"),
                            ("从其他操作集复制到此操作集", "fromset"),
                            ("清空操作集映射", "clearset"),
                            ("删除操作集", "delset"),
                        ] {
                            add(s, id);
                        }
                    }
                    "gyroopts" => {
                        for (n, l) in ["关闭", "陀螺仪转鼠标", "陀螺仪转摇杆", "陀螺仪转视角"]
                            .iter()
                            .enumerate()
                        {
                            add(l, &format!("gmode:{n}"));
                        }
                    }
                    "groupmode" => {
                        width = 189;
                        for (j, (_, s)) in advanced::MODES.iter().enumerate() {
                            add(s, &format!("groupvalue:{j}"));
                        }
                    }
                    "vibration" => {
                        width = 124;
                        for (j, s) in group_values("haptic_intensity").iter().enumerate() {
                            add(s, &format!("vibrate:{j}"));
                        }
                    }
                    "option" => {
                        for (j, s) in group_values(&self.option).iter().enumerate() {
                            add(s, &format!("option_to:{j}"));
                        }
                    }
                    "chord" => {
                        for (j, (_, s)) in CHORD.iter().enumerate() {
                            add(s, &format!("modifier:{j}"));
                        }
                    }
                    "actkind" => {
                        for (n, l) in edit::LABELS.iter().enumerate() {
                            add(l, &format!("changeact:{n}"));
                        }
                    }
                    "onefile" => {
                        add("仅还原此布局", "restoreone");
                    }
                    "copy" => {
                        add("复制配置", "copyfile");
                        add("打开所在目录", "reveal");
                    }
                    "paste" => {
                        add("粘贴到此游戏", "pastefile");
                    }
                    "layers" => {
                        for (id, name) in p.layers(&p.sets[u.get_set_index() as usize].id) {
                            add(&name, &format!("use_layer:{id}"));
                        }
                        if p.layers(&p.sets[u.get_set_index() as usize].id).is_empty() {
                            add("请先创建操作集层", "section:7");
                        }
                    }
                    "vmbind" => {
                        for (s, g) in [
                            ("左摇杆", "joystick"),
                            ("右摇杆", "right_joystick"),
                            ("左触控板", "left_trackpad"),
                            ("右触控板", "right_trackpad"),
                        ] {
                            add(s, &format!("vmto:{g}"));
                        }
                    }
                    _ => {}
                }
                if !entries.is_empty() {
                    if kind == "setmenu" && self.menu_xy.0 < 1 {
                        x = 524;
                        y = 85;
                    }
                    let n = entries.len().min(((f.h - 140) / 30) as usize);
                    let height = match kind {
                        "sets" => n as i32 * 30 - 1,
                        "setmenu" => 206,
                        _ => n as i32 * 30 + 8,
                    };
                    let rh = (height - 8) / n as i32;
                    x = x.clamp(1, f.w - width - 2);
                    y = y.clamp(1, f.h - height - 2);
                    f.tile(0, 0, f.w, f.h, 0).action = "dismiss".into();
                    f.boxy(x, y, width, height, SURF).edge = col(0x444b57);
                    for (i, (s, id)) in entries
                        .iter()
                        .skip((self.menu_scroll / 30).max(0) as usize)
                        .take(n)
                        .enumerate()
                    {
                        let gap = kind == "sets"
                            && i + (self.menu_scroll / 30).max(0) as usize
                                >= entries.len().saturating_sub(7);
                        let top = y + if matches!(kind, "sets" | "setmenu") {
                            let position = if gap {
                                i.saturating_add((self.menu_scroll / 30).max(0) as usize)
                                    .saturating_sub(entries.len() - 7)
                            } else {
                                i
                            };
                            let adjust =
                                if (gap && position > 0) || (kind == "setmenu" && position > 1) {
                                    1
                                } else {
                                    0
                                };
                            5 + i as i32 * 28 + (if gap { 5 } else { 0 }) - adjust
                        } else {
                            4 + i as i32 * rh
                        };
                        let header = id == "setmenu";
                        if header {
                            f.tile(x + 35, top - 3, width - 40, 1, 0xb3bac1);
                        }
                        let disabled = header
                            || id == "dismiss"
                            || (id == "delset" && p.sets[u.get_set_index() as usize].id == "0")
                            || (id == "fromset" && u.get_sets().row_count() < 2)
                            || (kind == "pair" && id == "newset");
                        let a = f.btn(
                            x + 3,
                            top,
                            width - 6,
                            if matches!(kind, "sets" | "setmenu") {
                                28
                            } else {
                                rh
                            },
                            format!("   {s}"),
                            if disabled { "block" } else { id.as_str() },
                            SURF,
                        );
                        a.align = 0;
                        if matches!(kind, "sets" | "setmenu") {
                            a.font = 13;
                            a.kind = 8;
                        }
                        a.font = 13;
                        if disabled {
                            a.ink = col(0x58616e);
                        }
                    }
                }
            }
        }
        if !self.edit.is_empty() {
            if matches!(self.edit_cmd.as_str(), "ms" | "delaybase") {
                let (x, y) = ((f.w - 300) / 2, (f.h - 86) / 2);
                f.tile(0, 0, f.w, f.h, 0x66000000).action = "dismiss".into();
                f.tile(x, y, 300, 86, BG).action = "block".into();
                f.field(x + 14, y + 14, 88, 36);
                if let Some(t) = f.v.last_mut() {
                    t.font = 15;
                    t.align = 1;
                    t.edge = col(0x2b3139);
                }
                f.btn(x + 114, y + 16, 70, 32, "确定", "ok", BLUE);
                f.btn(x + 189, y + 16, 70, 32, "取消", "cancelentry", KEY);
                f.text(x + 14, y + 52, 265, 21, "延迟范围 0–1000 ms", 12, INK);
            } else if matches!(
                self.edit_cmd.as_str(),
                "rename" | "newset" | "cloneset" | "addlayer"
            ) {
                let (x, y) = ((f.w - 360) / 2, (f.h - 134) / 2);
                f.tile(0, 0, f.w, f.h, 0x66000000).action = "dismiss".into();
                f.tile(x, y, 360, 134, BASE).action = "block".into();
                f.text(
                    x + 18,
                    y + 8,
                    298,
                    28,
                    if self.edit_cmd == "rename" {
                        "输入新名称"
                    } else {
                        &self.edit
                    },
                    12,
                    DIM,
                );
                f.field(x + 18, y + 38, 324, 38);
                f.btn(x + 221, y + 91, 57, 28, "确定", "ok", BLUE);
                f.btn(x + 288, y + 91, 53, 28, "取消", "cancelentry", KEY);
            } else {
                let (x, y) = f.dialog(406, 166, &self.edit);
                f.field(x + 16, y + 48, 374, 36);
                f.btn(x + 16, y + 108, 181, 34, "确定", "ok", BLUE);
                f.btn(x + 207, y + 108, 183, 34, "取消", "cancelentry", KEY);
            }
        }
    }
    fn paint(&mut self, u: &Studio, p: &Profile) {
        let mut f = Frame {
            w: u.get_frame_w().max(1120),
            h: u.get_frame_h().max(720),
            v: vec![],
        };
        self.shell(&mut f, u);
        if u.get_page() == 0 {
            self.toolbar(&mut f, u);
            if self.advanced {
                self.advanced(&mut f, u, p)
            } else {
                self.overview(&mut f, u, p)
            }
        } else {
            self.maintenance(&mut f, u);
        }
        self.overlays(&mut f, u, p);
        u.set_modal(!self.popup.is_empty() || !self.edit.is_empty());
        u.set_tiles(ModelRc::from(f.v.as_slice()));
    }
}

fn group_values(k: &str) -> &'static [&'static str] {
    match k {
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
        "触控板" | "右触控板触摸" => "右触控板 (Right Trackpad)",
        "左肩键" | "右肩键" => "肩键 (Bumpers)",
        "返回" | "菜单" | "主键" => "系统与功能键",
        "左背键" | "右背键" => "背键 (Back Grip)",
        "左触控板" | "左触控板触摸" => "左触控板 (Left Trackpad)",
        _ => match category(n) {
            2 => "十字键 (D-Pad)",
            3 => "扳机 (Triggers)",
            4 => "摇杆 (Joysticks)",
            5 => "触控板 (Trackpad)",
            _ => "四按钮",
        },
    }
}
fn names_for_category(tab: usize) -> Vec<String> {
    [0, 1, 2, 3, 9, 10, 4, 6, 11, 12, 13, 14, 15, 16, 7, 8, 17]
        .into_iter()
        .map(|i| NAMES[i].to_owned())
        .filter(|s| tab == 0 || category(s) == tab)
        .collect()
}
#[derive(Default)]
struct Preferences {
    steam: String,
    dir: String,
    keep: i32,
    shield: bool,
    confirm: bool,
    log: String,
    shield_msg: String,
}
pub fn prefs() -> serde_json::Value {
    fs::read_to_string(root().join("Data/settings.json"))
        .ok()
        .and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_else(|| serde_json::json!({}))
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
            shield: false,
            shield_msg: "可在 HidHide 设置中查看实体手柄和允许访问的应用。".into(),
            ..Default::default()
        }
    }
    fn save(&self) -> Result<(), String> {
        let mut j = prefs();
        j["SteamDir"] = self.steam.clone().into();
        j["BackupDirectory"] = self.dir.clone().into();
        j["Retention"] = self.keep.into();
        j["Confirm"] = self.confirm.into();
        let dir = root().join("Data");
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        fs::write(dir.join("settings.tmp"), j.to_string())
            .and_then(|_| fs::rename(dir.join("settings.tmp"), dir.join("settings.json")))
            .map_err(|e| e.to_string())
    }
    fn backup(&self) -> PathBuf {
        PathBuf::from(&self.dir)
    }
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetActiveWindow() -> *mut std::ffi::c_void;
    fn ReleaseCapture() -> i32;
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
    std::process::Command::new("explorer.exe")
        .arg(p)
        .spawn()
        .map(drop)
        .map_err(|e| e.to_string())
}
fn children(path: &Path) -> Vec<PathBuf> {
    let mut list: Vec<_> = fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| !t.is_symlink()))
        .map(|e| e.path())
        .collect();
    list.sort();
    list
}
type State = Rc<RefCell<Editor>>;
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
        let drivers = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:/Windows".into()))
            .join("System32/drivers");
        self.flags = vec![
            steam.join("steam.exe").exists(),
            ["sisrcore.dll", "StudioPads.dll", "SDL3.dll"]
                .iter()
                .all(|s| engine::verified(&format!("Engine/{s}")).is_ok()),
            drivers.join("mausbip.sys").exists() || drivers.join("usbip2.sys").exists(),
            drivers.join("HidHide.sys").exists(),
            steam.join(".cef-enable-remote-debugging").exists(),
        ];
        self.settings.log = format!(
            "检测完成，已有 {} 项就绪",
            self.flags.iter().filter(|b| **b).count()
        );
    }
    fn snapshots(&mut self) {
        self.snap = -1;
        self.snap_scroll = 0;
        self.snapshots = children(&self.settings.backup())
            .into_iter()
            .rev()
            .filter(|p| {
                p.is_dir()
                    && p.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .parse::<u128>()
                        .is_ok()
            })
            .collect();
        self.snapshot_files.clear()
    }
    fn prompt(&mut self, u: &Studio, cmd: &str, title: &str, value: &str) {
        self.edit_cmd = cmd.into();
        self.edit = title.into();
        u.set_entry(value.into())
    }
    fn assign(&mut self, u: &Studio, state: &State, label: &str, cmd: &str) -> Result<(), String> {
        let set = u.get_set_index() as usize;
        let row = u.get_selected();
        let name = u.get_input_name();
        let trig = u.get_trigger_index();
        if u.get_timeline() {
            let mut t = self.timeline.borrow_mut();
            if self.key_mode == 1 || self.key_mode == 2 {
                t.modify(u, label, cmd, if self.key_mode == 2 { 1 } else { 0 })?
            } else {
                t.key(u, label.into(), cmd.into())
            }
        } else if self.key_mode == 3 {
            apply_change(u, state, set, |p| {
                p.virtual_edit(set, self.selected_menu, self.selected_item, "vmpick", cmd)
            })?
        } else {
            let display = u.get_entry().to_string();
            let rename = self.popup == "picker" && !display.trim().is_empty();
            let mut idx = row;
            apply_change(u, state, set, |p| {
                let next = if row >= 0 {
                    if let Some(next) = p.editable_group(set, &name)? {
                        next.replace(set, row as usize, cmd)?
                    } else {
                        p.replace(set, row as usize, cmd)?
                    }
                } else {
                    let next = p.add(set, &name, trig as usize, cmd)?;
                    idx = next.sets[set]
                        .rows
                        .iter()
                        .rposition(|b| {
                            b.source == name.as_str()
                                && Some(&b.trigger.as_str()) == edit::LABELS.get(trig as usize)
                        })
                        .map_or(-1, |n| n as i32);
                    next
                };
                let next = if trig == 5 && row < 0 {
                    next.write_setting(
                        set,
                        idx as usize,
                        "",
                        "chord_button",
                        CHORD[self.modifier].0,
                    )?
                } else {
                    next
                };
                if rename {
                    next.update_cmd(set, idx as usize, "renamecmd", display.trim())
                } else {
                    Ok(next)
                }
            })?;
            if idx >= 0 {
                u.invoke_select_row(idx)
            }
        }
        self.key_mode = 0;
        self.listen = false;
        self.popup.clear();
        self.filter.clear();
        Ok(())
    }
    fn action(&mut self, u: &Studio, state: &State, id: &str, mouse: i32) -> Result<(), String> {
        if u.get_busy() {
            return Ok(());
        }
        let (k, v) = id.split_once(':').unwrap_or((id, ""));
        let n = v.parse::<i32>().unwrap_or_default();
        let j = n as usize;
        let row = u.get_selected() as usize;
        if mouse == 2 && k != "block" {
            return Ok(());
        }
        if mouse == 1
            && !matches!(
                k,
                "folder" | "layout" | "set" | "sets" | "pad" | "row" | "bind"
            )
        {
            return Ok(());
        }
        if !self.edit.is_empty() && !matches!(k, "ok" | "escape" | "cancelentry" | "dismiss") {
            return Ok(());
        }
        if matches!(k, "rename" | "cloneset") && !v.is_empty() {
            u.invoke_change_set(n);
        }
        let i = u.get_set_index() as usize;
        let old = self.popup.clone();
        if !matches!(
            k,
            "ok" | "cancelentry"
                | "dismiss"
                | "escape"
                | "picktab"
                | "picksearch"
                | "key"
                | "single"
                | "special"
                | "flag"
                | "numeric"
                | "slide"
                | "resetgroup"
                | "timing"
                | "renamecmd"
                | "savelabel"
        ) {
            self.popup.clear()
        }
        if let Some(t) = u.get_tiles().iter().find(|t| t.action == id) {
            self.menu_xy = (t.x, t.y + t.h)
        }
        let mut menu = String::new();
        match k {
            "min" => u.window().set_minimized(true),
            "max" => u.window().set_maximized(!u.window().is_maximized()),
            "quit" => unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                    GetActiveWindow(),
                    0x10,
                    0,
                    0,
                );
            },
            "escape" | "dismiss" | "cancelentry" => {
                if !self.edit.is_empty() {
                    self.edit.clear();
                    u.set_entry("".into())
                } else if self.listen {
                    self.listen = false
                } else if !self.popup.is_empty() {
                    self.popup.clear();
                    self.filter.clear();
                    self.key_mode = 0;
                } else if u.get_timeline() {
                    u.invoke_macro_action(1, 0);
                    self.scroll = 0
                } else {
                    u.set_input_name("".into());
                    u.set_selected(-1);
                }
            }
            "output"
                if !u.get_running()
                    && !u.get_game_mode()
                    && !["SteamAppId", "SteamGameId"]
                        .iter()
                        .any(|k| std::env::var(k).is_ok_and(|v| !v.is_empty())) =>
            {
                shortcut::start(u)?
            }
            "register" => shortcut::start(u)?,
            "output" => u.invoke_toggle(),
            "skin" => u.invoke_change_mode(n),
            "nav" => {
                u.set_page(n);
                self.scroll = 0;
                if n == 1 && !self.settings.shield {
                    self.settings.shield_msg = hid::report()
                }
                if n == 2 {
                    u.invoke_refresh();
                    self.snapshots()
                }
                if n == 4 {
                    self.detect()
                }
            }
            "refresh" => {
                self.detect();
                u.invoke_refresh();
                self.snapshots()
            }
            "view" => {
                if n == 0 && state.borrow().profile.layer.is_some() {
                    u.invoke_change_set(0)
                }
                self.advanced = n == 1;
                self.scroll = 0;
                self.tab = 0;
                self.filter.clear()
            }
            "files" => {
                u.invoke_refresh();
                menu = k.into()
            }
            "mode" | "more" | "gyroopts" | "actkind" | "vmbind" | "pair" | "fromset" => {
                menu = k.into()
            }
            "sets" => menu = if mouse == 1 { "setmenu" } else { "sets" }.into(),
            "game" | "global" => {
                if u.get_dirty() {
                    return Err("请先保存或撤销布局修改".into());
                }
                if k == "game" && u.get_running() {
                    u.invoke_toggle()
                }
                u.set_game_mode(k == "game");
                u.invoke_refresh();
                let game = k == "game";
                let next = if let Some(path) = catalog::preferred(game) {
                    Editor::load(&path)?
                } else {
                    catalog::template(u.get_mode())?
                };
                let mut e = state.borrow_mut();
                *e = next;
                u.set_syncing(false);
                e.draw(u, 0);
                self.live.borrow_mut().follow();
                u.set_status(
                    if e.path.is_none() {
                        "暂无可用布局，请新建或选择布局"
                    } else {
                        "已切换至当前模式的布局"
                    }
                    .into(),
                );
            }
            "create" => {
                if u.get_dirty() {
                    return Err("请先另存或撤销现有修改".into());
                }
                let doc = catalog::create(u.get_game_mode(), u.get_mode())?;
                u.invoke_refresh();
                if let Some(path) = &doc.path {
                    self.live.borrow_mut().send(u, path, doc.version)
                }
                let mut e = state.borrow_mut();
                *e = doc;
                e.draw(u, 0);
                u.set_status("已根据 Steam 手柄模板创建布局".into());
            }
            "undo" => {
                if !u.get_timeline() && !state.borrow().history.is_empty() {
                    u.invoke_undo()
                }
            }
            "redo" => {
                if !u.get_timeline() {
                    let mut e = state.borrow_mut();
                    if let Some(text) = e.redo.pop() {
                        let stack = std::mem::take(&mut e.redo);
                        e.apply(u, i, Profile::parse(text), "已重做");
                        e.redo = stack
                    }
                }
            }
            "sync" => u.invoke_sync_toggle(),
            "open" => u.invoke_open_file(),
            "pick" => {
                u.invoke_pick(n);
                self.scroll = 0
            }
            "save" => u.invoke_save(),
            "apply" => {
                if u.get_timeline() {
                    u.invoke_macro_action(2, 0)
                } else if state.borrow().path.is_none() {
                    u.invoke_save()
                } else {
                    let mut e = state.borrow_mut();
                    if !self.settings.confirm
                        || ask(&format!(
                            "是否将更改保存到 {}？首次保存前将自动备份原文件。",
                            e.file
                        ))
                    {
                        e.sync(true, &self.settings.backup().join("session"))?;
                        u.set_status("布局已保存并验证".into());
                        if let Some(p) = &e.path {
                            self.live.borrow_mut().send(u, p, e.version)
                        }
                        e.draw(u, i);
                    }
                }
            }
            "reload" | "revert" => {
                let mut e = state.borrow_mut();
                if !u.get_dirty() || ask("是否重新加载布局？尚未保存的更改将丢失。")
                {
                    if let Some(path) = e.path.as_ref() {
                        *e = Editor::load(path)?
                    } else {
                        e.profile = Profile::parse(e.saved.clone())?;
                        e.history.clear();
                        e.redo.clear();
                        e.version = version();
                    }
                    e.draw(u, i);
                    u.set_status("已重新加载布局".into());
                }
            }
            "native" => {
                let app = if u.get_game_mode() {
                    catalog::active().to_string()
                } else {
                    crate::desktop::shortcut_id()
                        .ok_or("未在 Steam 库中找到「SteamInput Studio」快捷方式")?
                };
                if app == "0" {
                    return Err("请先启动需要配置的 Steam 游戏".into());
                }
                launch(Path::new(&format!("steam://controllerconfig/{app}")))?;
            }
            "pad" => {
                u.invoke_hot(NAMES[j].into());
                if mouse == 1 {
                    menu = "picker".into();
                }
            }
            "source" | "newcmd" => {
                u.invoke_hot(v.into());
                if k == "newcmd" {
                    u.set_selected(-1);
                    menu = "picker".into()
                } else {
                    self.advanced = false
                }
            }
            "row" | "props" | "bind" => {
                u.invoke_select_row(n);
                if mouse == 1 || k == "props" {
                    menu = "props".into()
                } else if k == "bind" {
                    menu = "picker".into()
                }
            }
            "chord" => menu = k.into(),
            "modifier" => {
                self.modifier = j;
                if u.get_trigger_index() == 5 && u.get_selected() >= 0 {
                    apply_change(u, state, i, |p| {
                        p.write_setting(i, row, "", "chord_button", CHORD[j].0)
                    })?;
                    u.invoke_select_row(row as i32)
                }
            }
            "trig" => {
                u.invoke_choose_trigger(n);
                if n == 5 {
                    self.modifier = state
                        .borrow()
                        .profile
                        .read_setting(i, u.get_selected() as usize, "", "chord_button")
                        .and_then(|s| CHORD.iter().position(|c| s == c.0))
                        .unwrap_or(if u.get_input_name() == "左肩键" {
                            1
                        } else {
                            0
                        });
                }
            }
            "keys" => u.invoke_switch_tab(n),
            "listen" => self.listen = !self.listen,
            "closequick" => {
                u.set_input_name("".into());
                u.set_selected(-1);
                self.listen = false
            }
            "clear" => {
                let name = u.get_input_name();
                let trigger = u.get_trigger_index();
                u.invoke_clear();
                u.set_input_name(name);
                u.invoke_choose_trigger(trigger.clamp(0, 5))
            }
            "extra" => {
                if u.get_input_name().is_empty() {
                    return Err("请先选择按键".into());
                }
                u.set_selected(-1);
                menu = "picker".into()
            }
            "picker" => menu = k.into(),
            "picktab" => {
                self.sub = j;
                self.filter.clear()
            }
            "picksearch" | "search" => self.prompt(u, k, "搜索按键或指令", &self.filter.clone()),
            "key" => {
                let (label, cmd) = all_choices(u.get_mode())
                    .get(j)
                    .cloned()
                    .ok_or("无效指令")?;
                self.assign(u, state, &label, &cmd)?
            }
            "special" => {
                let (label, cmd, ..) = picker::TABS[self.sub][j];
                match (self.sub, j) {
                    (3, 7 | 8) => self.prompt(u, cmd, "坐标 X, Y", "0, 0"),
                    (4, 0..=3) => {
                        let target = state
                            .borrow()
                            .profile
                            .sets
                            .get(j)
                            .ok_or("请先创建对应的操作集")?
                            .id
                            .parse::<u32>()
                            .map_err(|_| "操作集编号无效")?
                            .checked_add(1)
                            .ok_or("编号溢出")?;
                        self.assign(
                            u,
                            state,
                            label,
                            &format!("controller_action CHANGE_PRESET {target} 1 1"),
                        )?
                    }
                    (4, 4..=6) => {
                        self.active = j;
                        menu = "layers".into()
                    }
                    _ => self.assign(u, state, label, cmd)?,
                }
            }
            "use_layer" => {
                let (label, cmd, ..) = picker::TABS[4][self.active];
                let target = n.checked_add(1).ok_or("编号溢出")?;
                self.assign(u, state, label, &format!("{cmd} {target}"))?
            }
            "single" => {
                let target = state.borrow().profile.sets[j]
                    .id
                    .parse::<u32>()
                    .map_err(|_| "操作集编号无效")?
                    .checked_add(1)
                    .ok_or("编号超出范围")?;
                self.assign(
                    u,
                    state,
                    "切换操作集",
                    &format!("controller_action CHANGE_PRESET {target} 0 0"),
                )?
            }

            "quickgyro" => {
                u.set_input_name("陀螺仪".into());
                u.set_selected(-1);
            }
            "gyro" => {
                self.advanced = true;
                self.tab = 5;
                self.scroll = 0;
                self.filter.clear();
                self.bound = false
            }
            "sensor" => u.set_passthrough(!u.get_passthrough()),
            "gmode" => {
                let quick = !self.advanced && u.get_input_name() == "陀螺仪";
                u.invoke_gyro_mode(n);
                if quick {
                    u.set_input_name("陀螺仪".into());
                    u.set_selected(-1);
                }
            }
            "section" => {
                self.tab = j;
                self.scroll = 0;
                self.filter.clear()
            }
            "bound" => {
                self.bound = !self.bound;
                self.scroll = 0
            }
            "cursor" => {
                self.showing = [u.get_shown(), u.get_hidden()];
                menu = k.into()
            }
            "target" => {
                self.inline_cursor = old.is_empty();
                if self.inline_cursor {
                    self.showing = [u.get_shown(), u.get_hidden()];
                }
                self.active = j;
                menu = k.into()
            }
            "choosecursor" => {
                self.showing[self.active] = n;
                if self.inline_cursor {
                    u.invoke_cursor(self.active as i32, n);
                } else {
                    menu = "cursor".into()
                }
            }
            "cursorok" => apply_change(u, state, i, |p| {
                p.set_cursor(0, self.showing[0] as usize)?
                    .set_cursor(1, self.showing[1] as usize)
            })?,
            "pairto" => u.invoke_pair(n),
            "unpair" => apply_change(u, state, i, |p| p.unpair(i, &u.get_input_name()))?,
            "layer" => {
                let mut e = state.borrow_mut();
                e.profile = Profile::parse_selected(e.profile.text.clone(), Some(v))?;
                e.draw(u, e.profile.sets.len() - 1);
                self.tab = 0;
                self.scroll = 0;
                u.set_status("正在编辑操作集层".into())
            }
            "set" | "setmenu" => {
                if !v.is_empty() {
                    u.invoke_change_set(n)
                }
                if mouse == 1 || k == "setmenu" {
                    menu = "setmenu".into()
                }
                self.scroll = 0;
            }
            "rename" => self.prompt(u, k, "重命名操作集", &state.borrow().profile.sets[i].title),
            "newset" | "cloneset" | "addlayer" => {
                if state.borrow().profile.layer.is_some() {
                    return Err("请先选择主操作集".into());
                }
                if k == "addlayer" {
                    u.invoke_change_set(n)
                }
                self.prompt(
                    u,
                    k,
                    match k {
                        "cloneset" => "复制为新操作集",
                        "addlayer" => "添加操作集层",
                        _ => "新建空白操作集",
                    },
                    "",
                )
            }
            "clearset" => {
                if ask("是否清空当前操作集的所有按键映射？") {
                    apply_change(u, state, i, |p| p.clear_set(i))?
                }
            }
            "copyfrom" => {
                if ask("是否将所选操作集的映射复制到当前操作集？") {
                    apply_change(u, state, i, |p| p.copy_into(i, j))?
                }
            }
            "editset" => {
                u.invoke_change_set(n);
                self.advanced = true;
                self.tab = 0;
                self.scroll = 0;
                self.filter.clear();
                self.bound = false
            }
            "delset" => {
                if ask("是否删除此操作集？") {
                    if !v.is_empty() {
                        u.invoke_change_set(n);
                    }
                    u.invoke_set_options(2, "".into())
                }
            }
            "option" => {
                self.option = v.into();
                menu = k.into()
            }
            "groupmode" => {
                self.group = v.to_owned();
                menu = k.into()
            }
            "groupvalue" => {
                let (mode, _) = advanced::MODES.get(j).ok_or("不支持所选模式")?;
                apply_change(u, state, i, |p| {
                    p.write_setting(i, row, &self.group, "mode", mode)
                })?
            }
            "vibration" => menu = k.into(),
            "vibrate" => {
                apply_change(u, state, i, |p| {
                    p.write_setting(i, row, "", "haptic_intensity", v)
                })?;
                u.invoke_select_row(row as i32);
                menu = "props".into()
            }
            "option_to" => {
                apply_change(u, state, i, |p| {
                    p.write_setting(i, row, &self.group, &self.option, v)
                })?;
                menu = "group".into()
            }
            "group" => {
                self.group = v.to_owned();
                menu = k.into()
            }
            "resetgroup" => apply_change(u, state, i, |p| {
                let mut q = Profile::parse(p.text.clone())?;
                for &(_, key, def, _) in advanced::controls(&self.group) {
                    q = q.write_setting(i, row, &self.group, key, &def.to_string())?
                }
                Ok(q)
            })?,
            "flag" => {
                let val = state.borrow().profile.read_setting(i, row, "", v);
                apply_change(u, state, i, |p| {
                    p.write_setting(
                        i,
                        row,
                        "",
                        v,
                        if val.as_deref() == Some("1") {
                            "0"
                        } else {
                            "1"
                        },
                    )
                })?;
                u.invoke_select_row(row as i32)
            }
            "rawtime" => {
                let (key, val) = v.split_once(':').ok_or("时间参数无效")?;
                apply_change(u, state, i, |p| p.write_setting(i, row, "", key, val))?;
                u.invoke_select_row(row as i32);
                self.popup = "props".into()
            }
            "slide" => {
                let (name, val) = v.split_once(':').ok_or("无效参数")?;
                apply_change(u, state, i, |p| {
                    p.write_setting(i, row, &self.group, name, val)
                })?
            }
            "timing" | "numeric" => {
                let val = state.borrow().profile.read_setting(
                    i,
                    row,
                    if k == "timing" { "" } else { &self.group },
                    v,
                );
                self.prompt(
                    u,
                    id,
                    "修改设置",
                    &val.unwrap_or_else(|| advanced::bounds(v).2.to_string()),
                )
            }
            "changeact" => {
                apply_change(u, state, i, |p| {
                    let q = p.update_cmd(i, row, k, v)?;
                    if j == 5 {
                        q.write_setting(i, row, "", "chord_button", CHORD[self.modifier].0)
                    } else {
                        Ok(q)
                    }
                })?;
                u.invoke_select_row(row as i32);
                menu = "props".into()
            }
            "savelabel" | "ok" if self.edit.is_empty() && self.popup == "props" => {
                let value = u.get_entry();
                apply_change(u, state, i, |p| {
                    p.update_cmd(i, row, "renamecmd", value.trim())
                })?;
                u.invoke_select_row(row as i32)
            }
            "renamecmd" => self.prompt(u, k, "重命名指令", ""),
            "macro" => {
                self.scroll = 0;
                u.invoke_macro_action(0, 0)
            }
            "macroadd" => menu = "picker".into(),
            "delayadd" => u.invoke_macro_action(3, 0),
            "delaybase" => self.prompt(u, k, "默认延迟（毫秒）", &u.get_delay()),
            "ma" => {
                u.invoke_macro_action(n, 0);
                if n == 2 {
                    self.scroll = 0
                }
            }
            "prev" | "next" => {
                u.invoke_macro_action(8, u.get_block() + if k == "prev" { -1 } else { 1 })
            }
            "lane" => u.invoke_macro_action(7, n),
            "preview" => self.preview = Some(Instant::now()),
            "block" if mouse == 2 => {
                if let Some(s) = u.get_blocks().row_data(u.get_block() as usize) {
                    if let Some(ms) = s.strip_suffix(" ms") {
                        self.prompt(u, "ms", "修改延迟（毫秒）", ms)
                    } else {
                        self.key_mode = 1;
                        menu = "picker".into()
                    }
                }
            }
            "simul" => {
                self.key_mode = 2;
                menu = "picker".into()
            }
            "newmenu" => {
                self.active = j;
                self.prompt(u, k, "新建虚拟菜单", ["径向菜单", "触摸菜单", "快捷栏"][j])
            }
            "menu" => self.selected_menu = j,
            "vmrename" => self.prompt(u, k, "重命名虚拟菜单", ""),
            "vmpick" => {
                self.key_mode = 3;
                self.selected_item = j;
                menu = "picker".into()
            }
            "vmdel" | "vmadd" | "vmremove" | "vmup" | "vmdown" | "vmto" => {
                if k != "vmdel" || ask("是否删除此菜单及其所有绑定？") {
                    apply_change(u, state, i, |p| {
                        p.virtual_edit(i, self.selected_menu, j, k, v)
                    })?;
                    if k == "vmdel" {
                        self.selected_menu = 0
                    }
                }
            }

            "folder" => {
                self.folder = n;
                self.snap = -1;
                self.file_scroll = 0;
                if mouse == 1 {
                    menu = "paste".into()
                }
            }
            "layout" if self.snap < 0 => {
                if mouse == 1 {
                    self.copied = Some(j);
                    menu = "copy".into()
                } else {
                    u.invoke_pick(n)
                }
            }
            "layout" if mouse == 1 => {
                self.copied = Some(j);
                menu = "onefile".into()
            }
            "layout" => {
                let path = self.snapshot_files.get(j).ok_or("快照不可用")?;
                if u.get_dirty() {
                    return Err("请先保存草稿".into());
                } else {
                    let mut e = state.borrow_mut();
                    *e = Editor::load(path)?;
                    e.path = None;
                    e.draw(u, 0);
                    u.set_syncing(false);
                    u.set_page(0);
                    u.set_status("已打开备份副本，可另存为新布局".into())
                }
            }
            "copyfile" => {
                if let Some(j) = self.copied {
                    u.set_copy_index(j as i32);
                    u.set_status("已复制布局。请右键单击目标游戏并选择「粘贴到此游戏」。".into())
                }
            }
            "pastefile" => {
                if u.get_copy_index() < 0 {
                    return Err("请先复制配置".into());
                }
                u.invoke_duplicate(u.get_copy_index(), self.folder)
            }
            "reveal" => {
                let name = u
                    .get_folders()
                    .row_data(self.folder as usize)
                    .ok_or("请选择目录")?;
                if let Some((_, p)) = catalog::destinations()
                    .into_iter()
                    .find(|(n, _)| *n == name.as_str())
                {
                    open(&p)?
                }
            }
            "backup" => {
                u.invoke_manage(2);
                self.snapshots()
            }
            "snap" => {
                self.snap = n;
                self.file_scroll = 0;
                self.snapshot_files = children(&self.snapshots[j])
                    .into_iter()
                    .filter(|p| p.is_dir())
                    .flat_map(|p| children(&p))
                    .filter(|p| {
                        p.extension().is_some_and(|e| e.eq_ignore_ascii_case("vdf"))
                            && Editor::load(p).is_ok()
                    })
                    .collect()
            }
            "delsnap" => {
                if let Some(p) = self.snapshots.get(self.snap as usize) {
                    if ask("是否归档此快照？文件将移至备份目录下的 Archive 文件夹。")
                    {
                        let dest = self.settings.backup().join("Archive");
                        fs::create_dir_all(&dest)
                            .and_then(|_| fs::rename(p, dest.join(p.file_name().unwrap())))
                            .map_err(|e| e.to_string())?;
                        self.snapshots()
                    }
                }
            }
            "restore" | "restoreone" => {
                if !self.snapshot_files.is_empty()
                    && self.snap >= 0
                    && ask(if k == "restoreone" {
                        "是否还原此布局？还原前将备份当前配置。"
                    } else {
                        "是否还原所选快照？还原前将备份当前配置，随后覆盖同名布局文件。"
                    })
                {
                    if u.get_dirty() {
                        return Err("请先保存当前配置".into());
                    }
                    let snap = self.snapshots.get(self.snap as usize).ok_or("快照已改变")?;
                    let dest = catalog::apps().ok_or("无法识别当前 Steam 账号")?;
                    let meta = fs::read_to_string(snap.join("meta.json"))
                        .ok()
                        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                        .ok_or("未找到有效快照清单")?;
                    let account = dest
                        .parent()
                        .and_then(Path::file_name)
                        .and_then(|s| s.to_str())
                        .ok_or("无法确认账号")?;
                    if meta["source"] != "SteamInputStudio-Rust"
                        || meta["account"] != account
                        || meta["files"] != self.snapshot_files.len()
                    {
                        return Err("快照不完整或属于其他账号，未还原".into());
                    }
                    // Stage before the pre-restore backup can rotate the selected snapshot into Archive.
                    let files = if k == "restoreone" {
                        std::slice::from_ref(
                            self.snapshot_files
                                .get(self.copied.ok_or("请选择一份布局")?)
                                .ok_or("快照已改变")?,
                        )
                    } else {
                        self.snapshot_files.as_slice()
                    };
                    let batch = catalog::stage_restore(snap, files, &dest)?;
                    catalog::backup()?;
                    let n = batch.len();
                    for (path, profile) in batch {
                        catalog::restore_file(
                            &path,
                            profile,
                            &self.settings.backup().join("session"),
                        )?
                    }
                    self.snapshots();
                    u.invoke_refresh();
                    u.set_status(format!("已还原 {n} 份布局").into())
                }
            }
            "manage" => {
                u.invoke_manage(n);
                self.settings.log = u.get_status().to_string()
            }
            "saveprefs" => {
                self.settings.save()?;
                self.detect();
                u.invoke_refresh();
                u.set_status("设置已保存".into())
            }
            "detect" => {
                self.settings.steam = catalog::detected()
                    .unwrap_or_default()
                    .display()
                    .to_string();
                self.detect()
            }
            "browse" => {
                if let Some(path) = browse() {
                    if v == "steamdir" {
                        if !Path::new(&path).join("steam.exe").is_file() {
                            return Err("未找到 Steam 客户端".into());
                        }
                        self.settings.steam = path
                    } else {
                        self.settings.dir = path
                    }
                }
            }
            "steamdir" | "backupdir" => {
                let a = k;
                self.prompt(
                    u,
                    a,
                    "输入目录路径",
                    &if a == "steamdir" {
                        self.settings.steam.clone()
                    } else {
                        self.settings.dir.clone()
                    },
                )
            }
            "retention" => self.prompt(u, k, "保留快照份数", &self.settings.keep.to_string()),
            "keep" => self.settings.keep = n,
            "confirm" => self.settings.confirm = !self.settings.confirm,
            "steamfolder" => open(Path::new(&self.settings.steam))?,
            "clearlog" => self.settings.log.clear(),
            "cef" => {
                if !self.flags[4]
                    && ask(
                        "是否为布局同步启用 Steam 远程调试？本应用将在 Steam 目录中创建调试标记文件。重启 Steam 后生效。",
                    )
                {
                    let dir = catalog::steam().ok_or("没有找到 Steam")?;
                    fs::File::create_new(dir.join(".cef-enable-remote-debugging"))
                        .map_err(|e| e.to_string())?;
                    self.detect()
                }
            }
            "install" | "installall" => {
                for j in 2..4 {
                    if !self.flags[j] || k == "installall" {
                        u.invoke_manage(j as i32 + 4);
                        self.settings.log = u.get_status().to_string()
                    }
                }
            }
            "shield" => {
                if self.settings.shield {
                    self.access.restore()?;
                    self.settings.shield = false;
                    self.settings.shield_msg = hid::report()
                } else if ask(
                    "是否仅允许 Steam 和本应用访问当前连接的实体手柄？其他应用仍可使用虚拟手柄。正常退出后将恢复原有权限。",
                ) {
                    match self.access.enable() {
                        Ok(s) => {
                            self.settings.shield_msg = s;
                            self.settings.shield = true
                        }
                        Err(e) => self.settings.shield_msg = e,
                    }
                }
            }
            "ok" if !self.edit.is_empty() => {
                let cmd = self.edit_cmd.clone();
                let raw = u.get_entry();
                let value = raw.trim();
                let (cmd, param) = cmd.split_once(':').unwrap_or((&cmd, ""));
                if value.is_empty() && !matches!(cmd, "renamecmd" | "picksearch" | "search") {
                    return Err("请输入内容".into());
                }
                let num = || {
                    value
                        .parse::<i32>()
                        .ok()
                        .filter(|n| *n >= 0)
                        .ok_or("请输入非负整数")
                };
                match cmd {
                    "controller_action MOUSE_POSITION" | "controller_action mouse_delta" => {
                        let (a, b) = value
                            .split_once(',')
                            .ok_or("请用英文逗号分隔 X 和 Y 坐标")?;
                        let x = a.trim().parse::<i32>().map_err(|_| "请输入有效的 X 坐标")?;
                        let y = b.trim().parse::<i32>().map_err(|_| "请输入有效的 Y 坐标")?;
                        u.set_entry("".into());
                        self.assign(u, state, "鼠标移动", &format!("{cmd} {x} {y}"))?
                    }
                    "rename" => apply_change(u, state, i, |p| p.manage_set(i, 0, value))?,
                    "newset" | "cloneset" => {
                        let target = state.borrow().profile.sets.len();
                        apply_change(u, state, target, |p| {
                            let q = p.manage_set(i, 1, value)?;
                            if cmd == "newset" {
                                q.clear_set(target)
                            } else {
                                Ok(q)
                            }
                        })?
                    }
                    "addlayer" => apply_change(u, state, i, |p| p.add_layer(i, value))?,
                    "timing" | "numeric" => {
                        let g = if cmd == "timing" { "" } else { &self.group };
                        let (min, max, _) = if g.is_empty() {
                            advanced::bounds(param)
                        } else {
                            (
                                0,
                                advanced::controls(g)
                                    .iter()
                                    .find(|(_, k, _, _)| *k == param)
                                    .map_or(1000, |c| c.3),
                                0,
                            )
                        };
                        if !(min..=max).contains(&num()?) {
                            return Err(format!("请输入 {min}–{max} 之间的整数"));
                        }
                        apply_change(u, state, i, |p| p.write_setting(i, row, g, param, value))?;
                        if g.is_empty() {
                            u.invoke_select_row(row as i32)
                        }
                    }
                    "renamecmd" => {
                        apply_change(u, state, i, |p| p.update_cmd(i, row, cmd, value))?;
                        u.invoke_select_row(row as i32)
                    }
                    "search" | "picksearch" => {
                        self.filter = value.into();
                        self.scroll = 0
                    }
                    "ms" | "delaybase" => {
                        let t = num()?;
                        if t > 1000 {
                            return Err("请输入 0–1000 毫秒".into());
                        }
                        if cmd == "ms" {
                            u.invoke_macro_action(9, t)
                        } else {
                            u.set_delay(value.into())
                        }
                    }
                    "newmenu" | "vmrename" => {
                        let idx = if cmd == "newmenu" {
                            self.active
                        } else {
                            self.selected_menu
                        };
                        apply_change(u, state, i, |p| p.virtual_edit(i, idx, 0, cmd, value))?;
                        if cmd == "newmenu" {
                            self.selected_menu =
                                state.borrow().profile.menus().len().saturating_sub(1)
                        }
                    }
                    "retention" => self.settings.keep = num()?.clamp(1, 100),
                    "steamdir" => {
                        if !Path::new(value).join("steam.exe").is_file() {
                            return Err("所选目录中未找到 Steam.exe".into());
                        }
                        self.settings.steam = value.into()
                    }
                    "backupdir" => {
                        if !Path::new(value).is_absolute() {
                            return Err("请输入完整的文件夹路径".into());
                        }
                        self.settings.dir = value.into()
                    }
                    _ => {}
                }
                self.edit.clear();
                u.set_entry("".into())
            }
            _ => {}
        }
        if (menu == "props" || self.popup == "props")
            && self.edit.is_empty()
            && u.get_selected() >= 0
        {
            let e = state.borrow();
            let (_, label) = e.profile.command_label(i, u.get_selected() as usize);
            u.set_entry(label.into())
        }
        if !menu.is_empty() {
            if menu == "picker" {
                self.sub = 0;
                self.filter.clear();
                u.set_entry("".into())
            }
            self.popup = menu;
            self.menu_scroll = 0
        }
        if old == "picker" && self.popup.is_empty() {
            self.key_mode = 0
        }
        Ok(())
    }
    pub fn paint_now(&mut self, u: &Studio, p: &Profile) {
        self.paint(u, p)
    }
}
pub fn shortcut_id() -> Option<String> {
    shortcut::id().map(|n| n.to_string())
}
fn signature(u: &Studio) -> String {
    format!(
        "{:?}{:?}{}{}{}{}{}",
        (
            u.get_frame_w(),
            u.get_frame_h(),
            u.get_page(),
            u.get_mode(),
            u.get_set_index(),
            u.get_selected(),
            u.get_gyro()
        ),
        (
            u.get_dirty(),
            u.get_running(),
            u.get_output_active(),
            u.get_syncing(),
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
pub fn wire(
    w: &Studio,
    state: State,
    timeline: Rc<RefCell<timeline::Timeline>>,
    live: Rc<RefCell<steam::Sync>>,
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
        live,
        art,
        settings: Preferences::load(),
        timeline,
        snap: -1,
        ..Desk::default()
    };
    d.detect();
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
            u.set_status(e.into())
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
    w.on_scrolled(move |x, y, dy| {
        if let Some(u) = weak.upgrade() {
            let mut d = d.borrow_mut();
            if !d.edit.is_empty() {
                return;
            }
            if !d.popup.is_empty() {
                let max = match d.popup.as_str() {
                    "props" => (1300 - u.get_frame_h()).max(0),
                    "group" => (advanced::controls(&d.group).len() as i32 * 74 + 510
                        - u.get_frame_h())
                    .max(0),
                    "sets" | "pair" | "target" | "fromset" => {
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
                    "files" => {
                        (u.get_catalog()
                            .iter()
                            .filter(|s| u.get_game_mode() || s.starts_with("SteamInput Studio"))
                            .count() as i32
                            + 3
                            - (u.get_frame_h() - 140) / 30)
                            .max(0)
                            * 30
                    }
                    _ => 0,
                };

                d.menu_scroll = (d.menu_scroll + dy * 30).clamp(0, max);
            } else if u.get_page() == 2 {
                let mid = (u.get_frame_h() - 178) / 2 + 117;
                if x < 589 && y > mid {
                    d.snap_scroll = (d.snap_scroll + dy * 2).clamp(
                        0,
                        (d.snapshots.len() as i32 - ((u.get_frame_h() - mid - 94) / 31).max(1))
                            .max(0),
                    )
                } else if x < 589 {
                    d.folder_scroll = (d.folder_scroll + dy * 2)
                        .clamp(0, (u.get_folders().row_count() as i32 - 1).max(0))
                } else {
                    d.file_scroll = (d.file_scroll + dy * 2).clamp(
                        0,
                        (u.get_catalog().row_count().max(d.snapshot_files.len()) as i32 - 1).max(0),
                    )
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
    w.on_title_drag(|| unsafe {
        let win = GetActiveWindow();
        ReleaseCapture();
        windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(win, 0xa1, 2, 0);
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
            let Ok(mut d) = d.try_borrow_mut() else {
                return;
            };
            let sig = signature(&u);
            let Ok(e) = state.try_borrow() else { return };
            if (painted != e.version || d.last != sig || d.preview.is_some())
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

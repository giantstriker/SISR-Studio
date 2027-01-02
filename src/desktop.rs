//! Native view models. Coordinates are logical pixels, also used for pointer hit-testing.
mod access;
mod actions;
mod associations;
mod backup_lists;
mod behavior;
mod components;
pub(crate) use components::{require_usbip, usbip_installed};
mod command_panel;
mod controller_view;
mod physical_picker;
mod document;
mod guidance;
mod hints;
mod focus;
mod clipboard;
mod credits;
mod drawer_view;
mod flick_fields;
pub(crate) mod game_panel;
mod gyro;
mod gyro_extra;
mod gyro_fields;
mod layout_actions;
pub(crate) mod layout_editor;
pub(crate) mod library;
mod mapping_keys;
mod macro_view;
mod maintenance_view;
mod motion;
mod motion_view;
mod ms_gyro_ui;
mod overlay_view;
mod pad_fields;
mod palette;
mod ps_model;
pub(crate) use ps_model::with_replay_model;
mod quick_view;
mod hold_menu;
mod region_fields;
mod region_guide;
mod region_pixels;
mod rumble;
mod shell_view;
mod shift_view;
mod snapshot_panes;
mod stick_fields;
mod system_view;
mod templates;
mod tiles;
mod backdrop;
pub(crate) mod theme;
use theme::Theme;

pub(crate) use components::drivers_ready;
pub(crate) use mapping_keys::{choices, key_index, macro_caption};
use mapping_keys::{all_choices, captured_key, mapping_caption};
use components::{
    HIDHIDE_INSTALLER, USBIP_INSTALLER, hidhide_installed, install_hidhide, install_usbip,
    restart_steam_and_studio,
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
fn leader_rows(rows: Vec<i32>, spacing: i32, height: i32, top: i32) -> Vec<i32> {
    spaced_positions(rows, spacing, top, height - 149)
}
fn spaced_positions(mut rows: Vec<i32>, spacing: i32, top: i32, bottom:i32) -> Vec<i32> {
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
        let lanes = leader_rows(vec![400; 14], 6, h, 157);
        assert!(lanes.windows(2).all(|a| a[1] - a[0] >= 6));
        let labels = leader_rows(lanes, 33, h, 157);
        assert!(labels[0] >= 157 && labels[13] <= h - 149);
        assert!(labels.windows(2).all(|a| a[1] - a[0] >= 33.min((h - 306) / 13)));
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
    physical_page: Option<(u64, usize)>,
    physical_prompt: Option<physical_picker::Prompt>,
    layout: Option<Box<layout_editor::Layout>>,
    menu_panel: Option<Box<layout_editor::Layout>>,
    menu_text: String,
    summary: Option<Box<layout_editor::Overview>>,
    shifts: shift_view::Panel,
    inline: layout_editor::Inline,
    hold_picker: Option<hold_menu::Picker>,
    pages: library::Pages,
    reader: library::Reader,
    pub(crate) background_scan: bool,
    pub(crate) fixture_settings: Option<PathBuf>,
    tiles: Rc<tiles::Tiles>,
    spare_tiles: Vec<Tile>,
    travel_range: std::cell::Cell<Option<(usize, usize, i32, i32)>>,
    travel_reading: std::cell::Cell<Option<crate::detection::Reading>>,
    travel_tiles: Vec<Tile>,
    scope: Option<Box<motion_view::Monitor>>,
    scope_owner: std::rc::Weak<RefCell<Desk>>,
    // Render-only fixture label. All backup operations still use settings.backup().
    pub(crate) snapshot_backup_label: Option<PathBuf>,
    pub(crate) snapshot_native_connected: Option<bool>,
    pub(crate) bindings: serde_json::Value,
    group_exe: String,
    group_scroll: i32,
    overlay_exe: String,
    custom_return: Option<(String, PathBuf, PathBuf)>,
    pub(crate) custom_games: Vec<String>,
    custom_first: usize,
    links: associations::Picker,
    pub(crate) polling: steam::polling::Controller,
    installer: Option<std::thread::JoinHandle<Result<bool, String>>>,
    removal: Option<Removal>,
    timeline: Rc<RefCell<timeline::Timeline>>,
    edit_cmd: String,
    mouse_restore: Option<bool>,
    copied: Option<usize>,
    clipboard: Option<CopiedLayout>,
    selected_backup: Option<PathBuf>,
    selected_current: Option<PathBuf>,
    context_set: Option<usize>,
    pending_mode: Rc<std::cell::Cell<Option<(i32,u64)>>>,
    live: Rc<RefCell<steam::Sync>>,
    access: access::Panel,
    scroll: i32,
    motion_choice: String,
    motion_advanced: bool,
    ms_selected_pt: usize,
    ms_calib_open: bool,
    ms_reset: Option<crate::motion_ms::ResetTarget>,
    guide: region_guide::Guide,
    menu_scroll: i32,
    popup: String,
    // For child dialogs outside the layout editor, keep the original menu anchor and scroll.
    popup_parents: Vec<(String, String, (i32, i32), i32)>,
    edit: String,
    active: usize,
    sub: usize,
    command_page: usize,
    command_name: String,
    filter: String,
    group: String,
    folder: i32,
    snap: i32,
    backup_lists: backup_lists::Lists,
    file_scroll: i32,
    current_scroll: i32,
    folder_scroll: i32,
    art: [Image; 4],
    scaled: RefCell<Vec<(usize, u32, Image)>>,
    backdrop: backdrop::Backdrop,
    last: String,
    // Steam, bundled components, installed drivers and Steam debug mode.
    // A fresh editor must also have a complete set of status flags.
    flags: [bool; 4],
    driver_states: [crate::driver_status::State; 2],
    driver_checked: Option<Instant>,
    installing_index: usize,
    install_log: String,
    settings: Preferences,
    snapshots: Vec<catalog::snapshot::Snapshot>,
    files: LayoutFiles,
    destinations: LayoutFiles,
    visible_files: RefCell<LayoutFilter>,
    running_games: Vec<(u32, String)>,
    // A display-only fixture used by --smoke. Never feeds input or Steam routing.
    pub(crate) replay_relay: Option<crate::controller::Controller>,
    // Read-only UI fixture. Never dispatch a fixture click to real hardware.
    pub(crate) replay_inputs: Option<Vec<(String, String, bool)>>,
    guide_tab: u8,
    guide_first: usize,
    return_after_apply: Option<game_panel::PendingReturn>,
    templates: templates::Dialog,
    snapshot_groups: Vec<(String,String,Vec<usize>)>,
    snapshot_group: usize,
    snapshot_files: Vec<std::path::PathBuf>,
    option: String,
    modifier: usize,
    key_mode: i32,
    preview: Option<macro_view::Preview>,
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
        let g = if i == 6 && mode == 1 { "Options" } else { glyph(mode, i) };
        return match i {
            0..=4 | 6 => format!("{g} 键"),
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
        if u.get_stale_mapping() || u.get_page()!=0 || !u.get_layout_loaded() {
            self.shifts.clear();
            if self.popup=="shift" {self.popup.clear();}
        } else if self.popup!="shift" {
            self.shifts.clear();
        }
        if self.popup == "overview" {
            if u.get_stale_mapping() || u.get_page() != 0 || !u.get_layout_loaded() || self.summary.is_none() {
                self.popup.clear();
            } else if let Some(view) = &mut self.summary {
                view.resize(u.get_frame_w());
            }
        }
        if self.popup != "overview" { self.summary = None; }
        if self.layout.is_some() && (u.get_page()!=0 || !(self.popup=="layoutedit" || self.key_mode==4 && self.popup=="picker")) {
            self.layout=None;
            if self.key_mode==4{
                self.key_mode=0;
                self.listen=false;
            }
            if self.popup=="layoutedit"{self.popup.clear();}
        }
        if let Some(editor)=self.layout.as_mut(){editor.collect_icons();}
        if u.get_stale_mapping() {
            self.menu_panel = None;
            if self.layout.is_some() { self.clear_layout(u); }
            self.popup.clear();
            self.filter.clear();
            self.motion_choice.clear();
            self.context_set = None;
            self.key_mode = 0;
            self.listen = false;
            if self.ms_calib_open {
                crate::motion_ms::cancel_manual_calibration();
                self.ms_calib_open = false;
            }
            u.set_stale_mapping(false);
        }
        let mut f = Frame {
            w: u.get_frame_w().max(1120),
            h: u.get_frame_h().max(720),
            v: std::mem::take(&mut self.spare_tiles),
        };
        self.sync_menu_panel(u, p);
        self.prepare_board_icons();
        self.travel_range.set(None);
        u.set_show_signals(u.get_page() == 0);
        if u.get_page() != motion_view::PAGE && self.scope.is_some() {
            self.leave_motion(u);
        }
        let theme = Theme::current(u);
        if theme == Theme::Mist {
            let (w, h) = (f.w, f.h);
            let glass = f.tile(0, 0, w, h, 0);
            glass.kind = 2;
            glass.photo = self.backdrop.image(w, h, theme);
        }
        self.inline.prepare(u, p, self.ms_selected_pt);
        if !self.edit.is_empty() && self.edit_cmd.starts_with("inumber:") && self.inline_number().is_none() {
            self.edit.clear();
            u.set_entry("".into());
        }
        self.shell(&mut f, u);
        if u.get_page() == 0 {
            self.toolbar(&mut f, u);
            self.overview(&mut f, u, p)
        } else if u.get_page() == motion_view::PAGE {
            self.scope.get_or_insert_with(Default::default).panel(&mut f, u);
        } else if u.get_page() == credits::PAGE {
            credits::panel(&mut f);
        } else {
            self.maintenance(&mut f, u);
        }
        if self.guide.enabled {
            self.guide.values = if self.popup == "group" && self.motion_advanced && u.get_page()==0 {
                motion::region_values(p, u.get_set_index() as usize, &self.group)
            } else if self.popup.is_empty() && self.inline.region() {
                motion::region_values(p, u.get_set_index() as usize, self.inline.group())
            } else { None };
            if self.guide.values.is_none() { self.guide.enabled=false; }
            self.guide.refresh(u);
        }
        if !u.get_layout_loaded() && matches!(self.popup.as_str(), "sets"|"setmenu"|"pickdelete"|"fromset") {
            self.popup.clear();
            self.context_set = None;
        }
        if u.get_timeline() {
            self.scroll = self.scroll.clamp(0, macro_view::scroll_limit(&self.timeline.borrow(), f.w));
        } else {
            self.preview = None;
        }
        if self.ms_reset.is_some() && ((self.popup != "group" || self.group != "gyro")
            && !(self.popup.is_empty() && self.inline.ms())
            || !matches!(u.get_gyro(), 1 | 2 | 3 | 5) || !crate::motion_ms::enabled())
        {
            self.ms_reset = None;
        }
        self.overlays(&mut f, u, p);
        if self.popup.is_empty() && let Some(target) = &self.ms_reset {
            ms_gyro_ui::draw_reset_modal(&mut f, target);
        }
        if self.ms_calib_open {
            let (w, h) = (f.w, f.h);
            ms_gyro_ui::draw_calib_modal(&mut f, w, h);
        }
        if let Some(prompt) = &self.physical_prompt {
            prompt.draw(&mut f);
        }
        if u.get_panel_prompt() != 0 { game_panel::prompt(&mut f, u); }
        u.set_choosing_command(self.commands_open());
        u.set_modal(self.physical_prompt.is_some() || self.ms_calib_open || self.ms_reset.is_some() || (!self.popup.is_empty() && !self.commands_open() && self.popup!="shift" && !self.shift_docked()) || !self.edit.is_empty());
        u.set_block_sync(self.physical_prompt.is_some() || self.ms_calib_open || self.ms_reset.is_some()
            || (self.key_mode == 4 && !self.layout.as_ref().is_some_and(|e| e.is_shift() || e.menu_picker()))
            || (self.commands_open() && ((self.sub == 5 && self.key_mode != 4) || self.key_mode == 3))
            || popup_blocks_live_sync(&self.popup, &self.edit));
        u.set_vscroll_top(0);
        if self.popup == "group" && !self.ms_calib_open && self.ms_reset.is_none() && self.edit.is_empty()
            && let Some(max) = self.motion_max(p, u)
            && max > 0
        {
            u.set_vscroll_max(max);
            u.set_vscroll_pos(self.menu_scroll.clamp(0, max));
            u.set_vscroll_view((u.get_frame_h() - 80).max(200));
        } else if self.inline_scrollable(u) {
            let (top, view, max) = self.inline.viewport();
            u.set_vscroll_top(top);
            u.set_vscroll_view(view);
            u.set_vscroll_max(max);
            u.set_vscroll_pos(self.inline.pos());
        } else {
            u.set_vscroll_max(0);
            u.set_vscroll_pos(0);
        }
        focus::validate(u, &f);
        theme.finish(&mut f.v);
        self.spare_tiles = self.tiles.submit(f.v);
        let model = ModelRc::from(self.tiles.clone());
        if u.get_tiles() != model {
            u.set_tiles(model);
        }
    }
}

pub(crate) fn popup_blocks_live_sync(popup: &str, edit: &str) -> bool {
    !edit.is_empty()
        || matches!(
            popup,
            "newlayout"
                | "confirmremove"
                | "files" | "linked" | "linkadd" | "linkremove"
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
// The VDF key refers to the physical position. Labels may change when
// the player picks up another controller, but the recorded key must not.
const CHORD: [(&str, usize); 17] = [
    ("left_bumper", 9),
    ("right_bumper", 10),
    ("left_trigger", 15),
    ("right_trigger", 16),
    ("left_stick_click", 7),
    ("right_stick_click", 8),
    ("button_a", 0),
    ("button_b", 1),
    ("button_x", 2),
    ("button_y", 3),
    ("dpad_north", 11),
    ("dpad_south", 12),
    ("dpad_west", 13),
    ("dpad_east", 14),
    ("button_back", 4),
    ("button_start", 6),
    ("button_guide", 5),
];

fn chord_key(p: &Profile, set: usize, row: usize) -> Option<&str> {
    let b = p.sets.get(set)?.rows.get(row)?;
    let key = b.chord_button.as_deref();
    if let Some(mask) = b.chord_mask.or_else(|| key.and_then(modifier_mask)) {
        return CHORD.iter().find_map(|(k, _)| (modifier_mask(k) == Some(mask)).then_some(*k));
    }
    key
}

use crate::advanced::layout::modifier_mask;

fn current_modifier(u: &Studio, p: &Profile, draft: usize) -> String {
    let mode = input_mode(u);
    if let Some(mask) = p.sets.get(u.get_set_index() as usize)
        .and_then(|s| s.rows.get(u.get_selected() as usize))
        .and_then(|b| b.chord_mask)
    {
        if let Some(j) = CHORD.iter().position(|(k, _)| modifier_mask(k) == Some(mask)) {
            return modifier_label(mode, j).into();
        }
        return crate::i18n::tr(match mask.count_ones() {
            0 => "无", 1 => "其他修饰键", _ => "多个修饰键",
        });
    }
    let Some(key) = chord_key(p, u.get_set_index() as usize, u.get_selected() as usize) else {
        return modifier_label(mode, draft).into();
    };
    // Steam can use modifiers not present in the quick menu. Preserve the key.
    CHORD.iter()
        .position(|(name, _)| name.eq_ignore_ascii_case(key))
        .map_or(key, |j| modifier_label(mode, j)).into()
}

fn modifier_label(mode: i32, modifier: usize) -> &'static str {
    match CHORD[modifier].1 {
        5 if mode == 0 => "Guide",
        5 if mode == 2 => "Home",
        6 if mode == 1 => "Options",
        11 => "十字上",
        12 => "十字下",
        13 => "十字左",
        14 => "十字右",
        index => glyph(mode, index),
    }
}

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
    let title = crate::i18n::wide("选择目录");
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
        "左扳机" | "左扳机软拉" => "左扳机 (Left Trigger)",
        "右扳机" | "右扳机软拉" => "右扳机 (Right Trigger)",
        key if key.starts_with("陀螺仪") => "陀螺仪",
        "触控板" => "右触控板 (Right Trackpad)",
        key if key.starts_with("右触控板") => "右触控板 (Right Trackpad)",
        "左肩键" | "右肩键" => "肩键 (Bumpers)",
        "返回" | "菜单" | "主键" | "截屏键" => "系统与功能键",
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
    committed: Option<(String, String, i32, bool)>,
    steam: String,
    dir: String,
    keep: i32,
    confirm: bool,
    log: String,
}
static PREFS_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(crate) fn extends_sequences(prefs: &serde_json::Value) -> bool {
    prefs["ExtendedSequences"].as_bool().unwrap_or(false)
}

pub fn prefs() -> serde_json::Value {
    let _g = PREFS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    crate::editor_files::settings(&crate::editor_files::root().join("Data"), &root().join("Data"))
        .ok()
        .and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_else(|| serde_json::json!({}))
}
fn write_preferences(dir: &Path, value: &serde_json::Value) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("settings-{}-{}.tmp", std::process::id(), crate::version()));
    crate::sync::write_file(&tmp, &value.to_string())?;
    fs::rename(&tmp, dir.join("settings.json")).map_err(|e| {
        let _ = fs::remove_file(tmp);
        e.to_string()
    })
}

fn update_flag(dir: &Path, key: &str, enabled: bool) -> Result<(), String> {
    update_setting(dir,key,enabled.into())
}
pub(super) fn save_rumble(v: serde_json::Value) -> Result<(), String> {
    update_setting(&root().join("Data"),"Rumble",v)
}
pub(crate) fn update_setting(dir: &Path, key: &str, enabled: serde_json::Value) -> Result<(), String> {
    update_settings(dir, |value| value[key] = enabled)
}

// Hold one lock across read, merge and atomic replace, including related legacy keys.
pub(crate) fn update_settings(
    dir: &Path,
    edit: impl FnOnce(&mut serde_json::Value),
) -> Result<(), String> {
    let _g = PREFS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let user_dir = crate::editor_files::root().join("Data");
    let target = if dir == root().join("Data") { user_dir.as_path() } else { dir };
    let mut j = match crate::editor_files::settings(target, dir) {
        Ok(text) => serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}'))
            .map_err(|e| e.to_string())?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::json!({}),
        Err(e) => return Err(e.to_string()),
    };
    if !j.is_object() {
        return Err("设置文件格式错误，已保留原文件".into());
    }
    edit(&mut j);
    write_preferences(target, &j)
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
    crate::editor_files::backups(&root(), crate::editor_files::root(), prefs()["BackupDirectory"].as_str())
}
impl Preferences {
    fn load() -> Self {
        let j = prefs();
        let mut value = Self {
            steam: catalog::steam().unwrap_or_default().display().to_string(),
            dir: backup_dir().display().to_string(),
            keep: j["Retention"].as_i64().unwrap_or(30).clamp(1, 100) as i32,
            confirm: j["Confirm"].as_bool().unwrap_or(true),
            ..Default::default()
        };
        value.mark_committed();
        value
    }
    fn mark_committed(&mut self) {
        self.committed = Some((self.steam.clone(), self.dir.clone(), self.keep, self.confirm));
    }
    fn changed(&self) -> bool {
        self.committed.as_ref().is_some_and(|(steam, dir, keep, confirm)| {
            steam != &self.steam || dir != &self.dir || *keep != self.keep || *confirm != self.confirm
        })
    }
    fn save(&mut self) -> Result<(), String> {
        update_settings(&root().join("Data"), |j| {
            j["SteamDir"] = self.steam.clone().into();
            j["BackupDirectory"] = self.dir.clone().into();
            j["Retention"] = self.keep.into();
            j["Confirm"] = self.confirm.into();
        })?;
        self.mark_committed();
        Ok(())
    }
    // Settings fields are a draft. Mapping, backup and component actions
    // must all use the same committed preferences until save() succeeds.
    fn backup(&self) -> PathBuf {
        PathBuf::from(self.committed.as_ref().map_or(&self.dir, |v| &v.1))
    }
    fn active_steam(&self) -> &str {
        self.committed.as_ref().map_or(&self.steam, |v| &v.0)
    }
    fn confirm_before_save(&self) -> bool {
        self.committed.as_ref().map_or(self.confirm, |v| v.3)
    }
    fn discard_edits(&mut self) {
        if let Some((steam, dir, keep, confirm)) = &self.committed {
            self.steam.clone_from(steam);
            self.dir.clone_from(dir);
            self.keep = *keep;
            self.confirm = *confirm;
        }
    }
}

#[test]
fn unsaved_settings_do_not_redirect_backups_or_disable_confirmation() {
    let mut p = Preferences { steam:"live".into(), dir:"saved".into(), keep:30, confirm:true, ..Default::default() };
    p.mark_committed();
    p.steam = "trial".into();
    p.dir = "other".into();
    p.keep = 1;
    p.confirm = false;
    assert!(p.changed() && p.confirm_before_save());
    assert_eq!(p.active_steam(),"live");
    assert_eq!(p.backup(),Path::new("saved"));
    p.discard_edits();
    assert!(!p.changed() && p.confirm && p.keep==30);
    p.confirm=false;
    p.dir="new".into();
    p.mark_committed();
    assert!(!p.confirm_before_save());
    assert_eq!(p.backup(),Path::new("new"));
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
    let m = crate::i18n::wide(msg);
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
    if let Some(source) = doc.path.take() {
        doc.origin = Origin::Preview(source);
    }
    doc.file.push_str("（仅预览）");
    doc
}

#[test]
fn preview_detaches_the_writable_path_but_keeps_the_original_mapping() {
    let file = Path::new("examples/demo.vdf");
    let original = Editor::load(file).unwrap();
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
    fn refresh_drivers(&mut self) {
        use crate::driver_status::{self, State};
        self.driver_checked = Some(Instant::now());
        let states = [driver_status::usbip(), driver_status::hidhide()];
        self.flags[2] = states == [State::Ready; 2];
        if states != self.driver_states {
            self.driver_states = states;
            self.last.clear();
        }
    }

    fn detect(&mut self) {
        self.refresh_drivers();
        let steam = Path::new(self.settings.active_steam());
        self.flags = [
            steam.join("steam.exe").exists(),
            [
                "Engine/sisrcore.dll",
                "Engine/StudioPads.dll",
                "GIH.Mapped.exe",
                "GIH.Switch.exe",
                "Engine/SDL3.dll",
                "Engine/vcruntime140.dll",
                "Engine/vcruntime140_1.dll",
                USBIP_INSTALLER,
                HIDHIDE_INSTALLER,
            ]
            .iter()
            .all(|s| engine::verified(s).is_ok()),
            self.flags[2],
            steam.join(".cef-enable-remote-debugging").exists(),
        ];
        if self.installer.is_none() {
            self.settings.log = self.install_log.clone();
        }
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
// No physical controller (or several ambiguous ones) keeps the existing
// offline editor preview. Never change the actual output to draw an input.
fn editor_pad(live: Option<crate::controller::Controller>, saved: i32, game: bool) -> Option<crate::controller::Controller> {
    live.or_else(|| {
        if game { return None; }
        crate::controller::Controller::ALL.get(usize::try_from(saved).ok()?).copied()
    })
}

// Only the editor may use the last layout. Connection badges and hardware
// routing must still reflect the actual reader.
fn input_controller(u: &Studio) -> Option<crate::controller::Controller> {
    editor_pad(crate::pads::detected_controller(u), u.get_paused_input(), u.get_game_mode())
}

fn is_gordon(u: &Studio) -> bool {
    u.get_physical_count() == 1 && u.get_physical_model() == crate::hid::gordon::NAME
}

fn input_mode(u: &Studio) -> i32 {
    if is_gordon(u) { return 0; }
    input_controller(u).map(|pad| pad.family()).unwrap_or_else(|| output_mode(u))
}

fn output_mode(u: &Studio) -> i32 {
    if u.get_game_mode() {
        return crate::pads::detected_physical_mode(u).unwrap_or_else(|| u.get_mode());
    }
    match u.get_target_mode() {
        n @ 0..=2 => n,
        _ => crate::ps::family_of(u.get_paused_device()).unwrap_or_else(|| u.get_mode()),
    }
}

/// Shared normalized (0..1000, 0..pad_art_height) anchor coordinates used by both
/// the main simple-layout controller diagram (`overview`) and the embedded command palette.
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

/// Computes `(artwork_rect, 16_button_rects)` in controller art coordinates (relative to its origin `(x, y)`),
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
    if !u.get_game_mode() && u.get_target_mode() < 0 && crate::ps::family_of(u.get_paused_device()).is_some() {
        return u.get_paused_device() + 1;
    }
    crate::ps::wanted(output_mode(u)) + 1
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
            (u.get_gyro(), u.get_gyro_available()),
            (u.get_panel_enabled(), u.get_panel_conflict(), u.get_panel_app(), u.get_panel_prompt())
        ),
        (
            u.get_dirty(),
            u.get_running(),
            (
                u.get_output_active(),
                u.get_output_stage(),
                u.get_virtual_model(),
                u.get_virtual_readback(),
                (u.get_physical_count(), u.get_physical_model(), crate::physical::revision()),
                (u.get_paused(), u.get_paused_input(), u.get_paused_device(), u.get_stop_recording(), (actions::PAUSE.get(), actions::MAPPING_REQUESTED.get()), game_panel::emergency_key(), crate::hid::winusb::input_stopped(), crate::hid::mapped::started()),
                u.get_stopping(),
                (
                    crate::hid::mapped::source_bridge(),
                    crate::hid::mapped::source_generation(),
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
            (u.get_syncing(), u.get_sync_result(), u.get_steam_editor_busy(), u.get_document_changed(), u.get_document_kind(), u.get_theme_index()),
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
    let art = [("x360", "xbox"), ("ps4", "ps"), ("switch_pro", "switch"), ("gordon", "")]
        .map(|(model, alt)| {
            if model == "gordon" {
                return Image::load_from_path(&base.join("cropped_controller_config_controller.png"))
                    .unwrap_or_default();
            }
            Image::load_from_path(&base.join(format!("controller_config_controller_{model}.png")))
                .or_else(|_| Image::load_from_path(&root().join(format!("assets/{alt}.png"))))
                .unwrap_or_default()
        });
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
    if !w.get_first_visit() && !w.get_game_mode() && !d.flags[2] {
        notify(
            w,
            0,
            if d.driver_states[0] == crate::driver_status::State::Restart {
                components::REBOOT_USBIP
            } else {
                "当前可以编辑布局。需要全局输出时，请在「组件管理」检查所需驱动。"
            },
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
    desk.borrow_mut().scope_owner = Rc::downgrade(&desk);
    let d = desk.clone();
    let st = state.clone();
    let weak = w.as_weak();
    focus::wire(w);
    hints::wire(w, &desk);
    let target=Rc::downgrade(&desk);
    w.on_board_hit(move |x,y|target.upgrade().and_then(|d|d.try_borrow().ok().map(|v|v.board_hit(x,y))).unwrap_or(0));
    w.on_operate(move |id, mouse| {
        let Some(u) = weak.upgrade() else { return };
        let Ok(mut desk) = d.try_borrow_mut() else {
            return;
        };

        if id.as_str() != "mappingtoggle" && u.get_stale_mapping() {
            desk.paint(&u, &st.borrow().profile);
            u.set_status("布局已由外部更新，请重新选择指令".into());
            return;
        }
        if let Err(e) = desk.action(&u, &st, id.as_str(), mouse) {
            let action = id.split(':').next().unwrap_or_default();
            match action {
                "physicalpick" | "physicalpage" | "physicalconfirm" | "mappingtoggle" | "stopkey" | "panelkey" | "paneldefault" | "savechanges" | "apply" | "applyreturn" | "guide" | "guidegame" | "theme" | "copyinfo" | "retrylayout" | "revert" | "rumb" | "psmodel" | "gyrokey" | "gyrobehavior" | "msbtn" => notify(&u, -1, e),
                a if a.starts_with('q') || a.starts_with("access") => {
                    notify(&u, -1, e)
                }
                "delset" => notify(&u, -1, format!("无法删除操作集 · {e}")),
                "trash" | "confirmdelete" => notify(&u, -1, format!("删除失败 · {e}")),
                "shift" | "overview" | "layoutedit" | "le" | "openlayoutdir" | "reveal" | "revealbackup" => notify(&u, -1, e),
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
    macro_view::wire_gestures(w, desk.clone(), state.clone());
    w.on_drag(move |lane, seq, dest| {
        if let Some(u) = weak.upgrade() {
            d.borrow_mut().cancel_block_choice();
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
            if d.inline_scrollable(&u) {
                if let Ok(e) = st.try_borrow() && d.inline.scroll_to(pos) {
                    u.set_hover_slot(-1);
                    d.paint(&u, &e.profile);
                }
            } else if d.popup == "group" && !d.ms_calib_open && d.ms_reset.is_none() && d.edit.is_empty() {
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
            u.set_hover_slot(-1);
            if u.get_panel_prompt() != 0 { return; }
            let mut d = d.borrow_mut();
            if d.physical_prompt.is_some() || !d.edit.is_empty() || d.ms_calib_open || d.ms_reset.is_some() {
                return;
            }
            if d.inline_scrollable(&u) && x >= u.get_frame_w() - 435 && y >= 97 && y < u.get_frame_h() - 65 {
                let next = d.inline.pos().saturating_add(dy.saturating_mul(54));
                if let Ok(e) = st.try_borrow() && d.inline.scroll_to(next) {
                    d.paint(&u, &e.profile);
                }
                return;
            }
            if d.popup == "overview" {
                if let Some(view) = &mut d.summary { view.scroll(&u,dy); }
            } else if d.commands_open() && d.layout.as_ref().is_some_and(|e| e.menu_picker())
                && (189..u.get_frame_w()-435).contains(&x) && (141..u.get_frame_h()-167).contains(&y) {
                if let Some(panel) = &mut d.layout { panel.scroll(&u,dy); }
            } else if d.popup.is_empty() && d.menu_panel.is_some() && x >= 189
                && (u.get_input_name().is_empty() || x < u.get_frame_w()-435)
                && (141..u.get_frame_h()-167).contains(&y) {
                if let Some(panel) = &mut d.menu_panel { panel.scroll(&u,dy); }
            } else if d.popup == "layoutedit" {
                if d.shift_docked() && (x < u.get_frame_w() - 435 || y < 97 || y >= u.get_frame_h() - 65) {
                    return;
                }
                if let Some(editor) = &mut d.layout { editor.scroll(&u,dy); }
            } else if d.popup == "associations" {
                d.links.scroll(dy as isize);
            } else if d.popup == "customgames" {
                let max = d.custom_games.len().saturating_sub(game_panel::PAGE_SIZE);
                d.custom_first = d.custom_first.saturating_add_signed(dy as isize).min(max);
            } else if !d.popup.is_empty() {
                let step = match d.popup.as_str() {
                    "group" | "props" => 100,
                    _ => 30,
                };
                let max = match d.popup.as_str() {
                    "languages" => (crate::i18n::count() - (u.get_frame_h()-140)/30).max(0)*30,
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
                        (behavior::compatible(&st.borrow().profile,&d.group).len() as i32 - (u.get_frame_h() - 140) / 30)
                            .max(0)
                            * 30
                    }
                    "mode" => (d.running_games.len() as i32 + 2 - (u.get_frame_h() - 140) / 30)
                        .max(0)
                        * 30,
                    "files" | "linked" | "linkadd" | "linkremove" => {
                        (d.pages.count.get() - (u.get_frame_h() - 140) / 30).max(0)*30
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
                    u.get_macro_max()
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
            if u.get_pointer_owner() != 1 || u.get_panel_app() != 0 {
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
            d.poll_files(&u);
            d.poll_associations();
            if d.polling.tick() && u.get_page() == 3 {
                d.last.clear();
            }
            if d.guide.enabled { d.guide.refresh(&u); }
            if u.get_page() == 4 && d.installer.is_none()
                && d.driver_checked.is_none_or(|t| t.elapsed().as_secs() >= 3)
            {
                d.refresh_drivers();
            }
            if d.installer.as_ref().is_some_and(|t| t.is_finished()) {
                let result = d
                    .installer
                    .take()
                    .unwrap()
                    .join()
                    .unwrap_or_else(|_| Err("安装任务异常退出".into()));
                d.detect();
                let ok_done = matches!(result, Ok(false)) && d.flags[1..3].iter().all(|&b| b);
                let name = ["USB/IP", "HidHide"][d.installing_index];
                let state = d.driver_states[d.installing_index];
                let msg = match result {
                    Err(e) => e,
                    Ok(true) => "请保存工作并重启 Windows，之后重新检测手柄驱动。".into(),
                    Ok(false) if state == crate::driver_status::State::Ready => {
                        "组件安装完成，检测通过。".into()
                    }
                    Ok(false) => format!("安装结束 · {}", components::state_label(state)),
                };
                let pending = ok_done && crate::hid::switcher::recovery_pending();
                let msg = if pending { "驱动已就绪，请到「手柄访问」重试「恢复直接访问」。".to_string() } else { msg };
                u.set_status(msg.clone().into());
                d.install_log = format!("{name} · {msg}");
                d.settings.log = d.install_log.clone();
                d.last.clear();
                if ok_done && !pending && u.window().is_visible()
                    && ask(
                        "驱动已就绪。若 Steam 未识别手柄，可在保存进度后重启。现在重启 Steam 和 Studio 吗？",
                    )
                {
                    // The ordinary close callback owns unsaved edits, keyboard
                    // recovery and the controller lease. A veto cancels restart.
                    drop(d);
                    if u.window().dispatch_event_with_result(slint::platform::WindowEvent::CloseRequested).is_ok()
                        && !u.window().is_visible()
                    {
                        restart_steam_and_studio();
                    }
                    return;
                }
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
                    if !u.get_game_mode() && actions::MAPPING_REQUESTED.get() && !crate::hid::winusb::input_stopped() && !matches!(actions::PAUSE.get(), actions::PauseStatus::Resuming(_)) {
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
                        && actions::MAPPING_REQUESTED.get()
                        && !crate::hid::winusb::input_stopped()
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
            d.poll_resume(&u, &state);
            let mut sig = signature(&u);
            if u.get_page() == rumble::PAGE { sig.push_str(&crate::rumble::status()); }
            if crate::motion_ms::enabled() &&
                (u.get_page() == motion_view::PAGE || u.get_page() == 3 || u.get_input_name() == "陀螺仪")
            {
                sig.push(if crate::motion_ms::relay_passes_through() { 'D' } else { 'M' });
            }
            if u.get_page() == motion_view::PAGE || u.get_input_name() == "陀螺仪" || u.get_page() == 3 {
                sig.push(if crate::motion_ms::idle_bias_active() { 'A' }
                    else if crate::motion_ms::output_bias_active() { 'C' } else { '-' });
            }
            if d.ms_calib_open {
                sig.push_str(&format!("|mscal:{}", crate::motion_ms::calib_tick()));
            }
            let Ok(e) = state.try_borrow() else { return };
            let preview_changed = macro_view::Preview::tick(&mut d.preview);
            let icons_ready = d.layout.as_mut().is_some_and(|editor| editor.collect_icons());
            if (painted != e.version || d.last != sig || preview_changed || icons_ready || u.get_stale_mapping())
                && d.edit.is_empty()
                && (d.popup != "picker" || u.get_stale_mapping())
            {
                if d.popup == "shift" && d.shifts.stale(&u, e.version) {d.popup.clear();}
                if d.popup == "overview" && d.summary.as_ref().is_some_and(|s| !s.valid(&u, e.version)) {
                    d.popup.clear();
                }
                d.last = sig;
                painted = e.version;
                d.paint(&u, &e.profile)
            }
        },
    );
    (desk, timer)
}

use super::*;
mod drag;
#[cfg(test)]
mod drag_tests;

const ROW_HEIGHT: i32 = 67;
const TRACK_HEIGHT: i32 = 264;
const BLOCK_TOP: i32 = 13;
const GAP: i32 = 6;
const SELECTED: u32 = 0x12608b;
const ACTIVE_EDGE: u32 = 0x63daff;

// Tick only when an event enters/leaves the highlight interval. A long idle
// delay should not rebuild the palette and reparse every activator 11 times/s.
pub(super) struct Preview {
    started: Instant,
    changes: Vec<u32>,
    cursor: usize,
}
impl Preview {
    pub(super) fn start(t: &timeline::Timeline) -> Result<Self, String> {
        let changes = t.preview_boundaries()?;
        if changes.is_empty() {
            return Err("请先添加按键".into());
        }
        Ok(Self {
            started: Instant::now(),
            changes,
            cursor: 0,
        })
    }
    fn active(&self, time: u32) -> bool {
        let ms = self.started.elapsed().as_millis();
        (time as u128..time as u128 + 160).contains(&ms)
    }
    pub(super) fn tick(preview: &mut Option<Self>) -> bool {
        let Some(p) = preview else { return false };
        let elapsed = p.started.elapsed().as_millis();
        let next = p.changes.partition_point(|&time| (time as u128) <= elapsed);
        let dirty = p.cursor != next;
        p.cursor = next;
        if next == p.changes.len() {
            *preview = None;
        }
        dirty
    }
}

const FIRST_BLOCK: i32 = 275;
const RIGHT_INSET: i32 = 24;
const TRACK_TOP: i32 = 141;

fn dialog_width(frame_width: i32) -> i32 {
    (frame_width - 24).clamp(1096, 1280)
}

fn track_width(frame_width: i32) -> i32 {
    dialog_width(frame_width) - FIRST_BLOCK - RIGHT_INSET
}

fn toolbar(f: &mut Frame, u: &Studio, d: &timeline::Timeline, x: i32, y: i32, w: i32) {
    let left = x + 68;
    let right = x + w - 18;
    let rows = [y + 41, y + 74, y + 107];
    for (row, label) in rows.into_iter().zip(["按键", "序列", "编辑"]) {
        f.text(x + 20, row, 44, 27, label, 12, CYAN);
    }
    for (row, column, label, id) in [
        (
            0,
            0,
            if d.composing() {
                "完成多键"
            } else {
                "添加同时按下"
            },
            "ma:15",
        ),
        (0, 1, "追加到组", "simul"),
        (0, 2, "移除最后一个按键", "ma:13"),
        (1, 0, "新建序列", "ma:4"),
        (1, 1, "删除空序列", "ma:11"),
        (2, 0, "复制", "ma:10"),
        (2, 1, "粘贴", "ma:14"),
        (2, 2, "删除", "ma:5"),
    ] {
        let disabled = id == "ma:14" && !d.can_paste();
        let b = f.btn(
            left + column * 110,
            rows[row],
            if column == 2 { 122 } else { 103 },
            27,
            label,
            if disabled { "block" } else { id },
            if disabled {
                ROW
            } else if id == "ma:15" && d.composing() {
                BLUE
            } else {
                KEY
            },
        );
        b.font = 12;
        if disabled {
            b.ink = col(MUTED);
        }
    }
    let t = rows[0];
    f.tile(left + 355, t + 4, 1, 19, 0x364453);
    let delay = f.btn(left + 369, t, 71, 27, "延迟", "delayadd", KEY);
    delay.clock = true;
    delay.font = 12;
    let input = f.btn(left + 447, t, 58, 27, u.get_delay(), "delaybase", INPUT);
    input.edge = col(0x42576c);
    input.font = 12;
    f.text(left + 511, t, 24, 27, "ms", 12, INK).action = "delaybase".into();
    f.btn(left + 546, t, 72, 27, "预览", "preview", KEY).font = 12;
    f.text(
        left + 638,
        t,
        right - left - 638,
        27,
        if d.composing() {
            "连续选键加入同一组，点「完成多键」结束。"
        } else {
            "点选下方按键，自动添加按下和抬起动作。"
        },
        12,
        if d.composing() { CYAN } else { DIM },
    );
    f.text(
        left + 233,
        rows[1],
        if d.recoverable() { 112 } else if d.extended() { 247 } else { 325 },
        27,
        if d.recoverable() {
            "延迟可能已回退"
        } else {
            "各行同时开始，行内按顺序执行。"
        },
        12,
        DIM,
    );
    if d.extended() {
        f.text(
            left + 488,
            rows[1],
            right - left - 488 - if u.get_lane_count() > 4 { 174 } else { 0 },
            27,
            if u.get_syncing() {
                "上限 60000 ms · 保存后防回退，Steam 可能不执行"
            } else {
                "上限 60000 ms · 实时同步关闭，自动保护暂停"
            },
            12,
            0xffbf67,
        );
    }
    if d.recoverable() {
        f.btn(left + 354, rows[1], 119, 27, "恢复原延迟", "ma:17", BLUE)
            .font = 12;
    }
    let hint = "在空白处拖动框选，拖动按键块可跨序列移动，双击编辑。";
    f.text(
        left + 362,
        rows[2],
        right - left - 362,
        27,
        if d.can_paste() {
            let (row, at) = d.paste_position();
            format!(
                "已选 {} 块    ·    粘贴起点  序列 {}  第 {} 格    ·    Ctrl+C 复制    Ctrl+V 粘贴",
                d.selected_count().max(usize::from(u.get_block() >= 0)), row + 1, at + 1
            )
        } else if d.selected_count() > 0 {
            format!(
                "已选 {} 块    ·    拖动可跨序列移动    ·    Ctrl+C 复制    Ctrl+V 粘贴",
                d.selected_count()
            )
        } else {
            format!("{hint}    Ctrl+C 复制    Ctrl+V 粘贴")
        },
        12,
        if d.selected_count() > 0 { CYAN } else { DIM },
    );
}

fn palettes(desk: &Desk, f: &mut Frame, mode: i32, x: i32, y: i32, w: i32, h: i32) {
    let gap = 16;
    let available = w - 36 - gap * 3;
    let pad = available * 24 / 100;
    let mouse = available * 15 / 100;
    let numpad = available * 11 / 100;
    let keyboard = available - pad - mouse - numpad;
    let mut left = x + 18;
    let top = y + 478;
    let height = h - 478 - 74;
    for (tab, title, width) in [
        (2, "手柄", pad),
        (0, "键盘", keyboard),
        (3, "数字键盘", numpad),
        (1, "鼠标", mouse),
    ] {
        f.text(left, top - 27, width, 23, title, 12, CYAN).bold = true;
        palette::draw(
            f,
            mode,
            tab,
            (left, top, width, height),
            "",
            desk.art[mode as usize].clone(),
            palette::Surface::Macro,
        );
        left += width + gap;
    }
}

impl Desk {
    pub(super) fn macro_view(&self, f: &mut Frame, u: &Studio, d: &timeline::Timeline) {
        let (w, h) = (dialog_width(f.w), (f.h - 14).clamp(706, 786));
        let (x, y) = ((f.w - w) / 2, (f.h - h) / 2);
        let right = x + w - 18;
        let track = y + TRACK_TOP;
        let view = track_width(f.w);
        f.tile(0, 0, f.w, f.h, 0xaa080b11).action = "dismiss".into();
        let panel = f.boxy(x, y, w, h, BG);
        panel.radius = 9;
        panel.edge = col(0x34414e);
        panel.action = "block".into();
        let title = NAMES
            .iter()
            .position(|s| u.get_input_name() == *s)
            .filter(|&i| i < 4)
            .map(|i| glyph(input_mode(u), i).to_owned())
            .unwrap_or_else(|| u.get_input_name().to_string());
        f.text(
            x + 18,
            y + 4,
            w - 562,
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
        u.set_macro_left(x + FIRST_BLOCK);
        u.set_macro_top(track);
        u.set_macro_width(view);
        u.set_macro_pos(self.scroll);
        u.set_macro_max(limit(&lanes, view));
        let span = lanes.iter().map(|v| v.0).max().unwrap_or(0);
        f.text(
            right - 312,
            y + 8,
            312,
            27,
            format!(
                "{} 条序列    ·    {} 组    ·    预览 {span} ms",
                lanes.len(),
                d.count()
            ),
            12,
            CYAN,
        )
        .align = 2;
        let localized = u.get_language_revision() != 0;
        let sw = f.text(
            right - if localized { 525 } else { 506 },
            y + 8,
            if localized { 156 } else { 146 },
            27,
            "延长序列（不稳定）",
            13,
            if d.extended() { 0xffbf67 } else { INK },
        );
        sw.action = "ma:16".into();
        f.toggle(right - 365, y + 12, d.extended(), "ma:16");
        toolbar(f, u, d, x, y, w);
        f.boxy(x + 18, track, w - 36, 306, 0x192531);
        let start = u.get_lane().max(0) as usize / 4 * 4;
        if lanes.len() > 4 {
            if start > 0 {
                f.btn(
                    right - 168,
                    y + 74,
                    80,
                    27,
                    "上一页",
                    format!("lane:{}", start - 1),
                    KEY,
                );
            }
            if start + 4 < lanes.len() {
                f.btn(
                    right - 80,
                    y + 74,
                    80,
                    27,
                    "下一页",
                    format!("lane:{}", start + 4),
                    KEY,
                );
            }
        }
        for (n, (ms, items)) in lanes.iter().enumerate().skip(start).take(4) {
            let yy = track + BLOCK_TOP + (n - start) as i32 * ROW_HEIGHT;
            let top = yy - 11;
            let active = n == u.get_lane() as usize;
            let title = f.btn(
                x + 25,
                top,
                240,
                18,
                format!("序列 {}  ·  {ms} ms", n + 1),
                format!("lane:{n}"),
                if active { 0x185980 } else { KEY },
            );
            title.font = 11;
            title.ink = col(if active { WHITE } else { CYAN });
            let states = d.lane_flags(n);
            for (j, (label, key)) in timeline::FLAGS.iter().enumerate() {
                let value = states[j];
                let left = x + 25 + (j as i32 % 2) * 121;
                let y = top + 19 + (j as i32 / 2) * 22;
                let id = if value == "空" {
                    String::new()
                } else {
                    format!("laneflag:{n}:{key}")
                };
                f.tile(left, y, 119, 21, ROW).action = id.clone().into();
                f.text(
                    left + 6,
                    y,
                    68,
                    21,
                    *label,
                    if localized && !matches!(value, "开" | "关" | "空") { 10 } else { 11 },
                    if value == "空" { MUTED } else { WHITE },
                )
                .action = id.clone().into();
                if matches!(value, "开" | "关") {
                    f.toggle(left + 75, y, value == "开", &id);
                } else if value == "空" {
                    f.text(left + 87, y, 24, 21, "—", 11, MUTED);
                } else {
                    // An omitted Steam field is not an explicit zero.
                    f.text(
                        left + if localized && value == "未设" { 58 } else { 53 },
                        y,
                        if localized && value == "未设" { 17 } else { 24 },
                        21,
                        value,
                        10,
                        if value == "未设" { DIM } else { 0xffbc55 },
                    );
                    for (dx, label, v) in [(76, "关", 0), (97, "开", 1)] {
                        f.btn(left + dx, y + 1, 20, 19, label, format!("{id}:{v}"), KEY)
                            .font = 11;
                    }
                }
            }
            if items.is_empty() {
                let msg = if active { "选一个键添加按下与抬起" } else { "拖动按键块到此行" };
                f.text(x + FIRST_BLOCK + 14, yy, view - 28, 34, msg, 13, DIM);
            }
            let mut warned = false;
            let mut left = x + FIRST_BLOCK - self.scroll;
            for (i, (s, tm)) in items.iter().enumerate() {
                if left >= x + FIRST_BLOCK + view { break; }
                let ww = block_width(s);
                let x1 = left.max(x + FIRST_BLOCK);
                let x2 = (left + ww).min(x + FIRST_BLOCK + view);
                if x2 > x1 {
                    let a = f.btn(
                        x1,
                        yy,
                        x2 - x1,
                        34,
                        if x2 - x1 < 28 {
                            String::new()
                        } else {
                            s.clone()
                        },
                        format!("block:{n}:{i}"),
                        block_color(s),
                    );
                    a.kind = 6;
                    a.clock = s.ends_with("ms") && x2 - x1 >= 72;
                    a.lane = n as i32;
                    a.seq = i as i32;
                    a.font = 12;
                    if d.selected(n, i) {
                        a.bg = col(SELECTED);
                        a.edge = col(ACTIVE_EDGE);
                        a.ink = col(WHITE);
                    } else if (n == u.get_lane() as usize && i == u.get_block() as usize)
                        || self.preview.as_ref().is_some_and(|p| p.active(*tm))
                    {
                        a.edge = col(0xffdc27);
                    }
                    if d.long_delay(n, i) {
                        if !d.selected(n, i) { a.ink = col(0xffcf85); }
                        if !warned {
                            let tx = x1.min(x + FIRST_BLOCK + view - 250);
                            f.text(tx, yy + 34, 250, 16, "Steam 可能忽略此延迟", 11, 0xffbf67);
                            warned = true;
                        }
                    }
                }
                left += ww + GAP;
            }
        }
        if d.overlaps() {
            f.text(
                x + FIRST_BLOCK,
                track + 266,
                view,
                18,
                "多条序列在同一时段按住同一按键，Steam 可能合并这些输入。",
                12,
                0xffbc55,
            );
        }
        palettes(self, f, output_mode(u), x, y, w, h);
        f.text(
            x + 18, y + h - 70, w - 36, 23,
            "未设 = Steam 未写入此项    ·    旧值 = 旧版字段未生效，请选关或开    ·    混合 = 本行设置不同    ·    修改仅影响本序列。",
            12, DIM,
        );
        let status = u.get_status();
        f.text(
            x + 18,
            y + h - 41,
            w - 305,
            29,
            if status.ends_with("份配置 · 点击打开") || status.is_empty() {
                format!("开始延迟与按住时长各限 {} 毫秒。", d.limit()).into()
            } else {
                status
            },
            12,
            DIM,
        );
        f.btn(right - 258, y + h - 43, 86, 32, "取消", "dismiss", KEY);
        f.btn(right - 164, y + h - 43, 164, 32, "保存宏到布局", "ma:2", BLUE);
    }

    pub(super) fn picker(&self, f: &mut Frame, u: &Studio) {
        let (x, y) = f.dialog(940, 640, "选择指令");
        f.tile(x + 1, y + 1, 938, 89, BASE);
        f.text(x + 19, y + 7, 215, 37, "选择指令", 16, WHITE).bold = true;
        let value = u
            .get_rows()
            .row_data(u.get_selected() as usize)
            .map_or("未绑定".to_string(), |b| {
                mapping_caption(output_mode(u), &b.output)
            });
        let selected_input = u.get_input_name();
        let key = NAMES
            .iter()
            .position(|n| *n == selected_input.as_str())
            .map_or_else(
                || if selected_input.is_empty() { "按键" } else { selected_input.as_str() },
                |i| glyph(input_mode(u), i),
            );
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
        for (i, s) in ["手柄", "键盘", "数字键盘", "鼠标", "操作集", "系统 / 视角"]
            .iter()
            .enumerate()
        {
            let width = if u.get_language_revision() != 0 {
                [85, 85, 85, 75, 96, 118][i]
            } else {
                [54, 54, 80, 54, 67, 106][i]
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
        btn.verbatim = !self.filter.is_empty();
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
        let mode = output_mode(u);
        if !self.filter.is_empty() {
            let filter = self.filter.to_lowercase();
            let choices = all_choices(mode);
            let keys = choices
                .iter()
                .enumerate()
                .map(|(n, (label, cmd))| (label.as_str(), cmd.as_str(), format!("key:{n}")));
            let special = picker::system_view()
                .enumerate()
                .map(|(n, (label, cmd))| (label, cmd, format!("syscmd:{n}")));
            for (index, (label, _, action)) in keys
                .chain(special)
                .filter(|(label, cmd, _)| format!("{label} {cmd}").to_lowercase().contains(&filter))
                .take(60)
                .enumerate()
            {
                let i = index as i32;
                f.btn(
                    x + 18 + i % 6 * 151,
                    y + 164 + i / 6 * 38,
                    146,
                    33,
                    label,
                    action,
                    KEY,
                );
            }
        } else {
            match self.sub {
                0 => {
                    let ((ax, ay, aw, ah), rects) = picker_pad_layout(mode);
                    let t = f.tile(x + ax, y + ay, aw, ah, 0);
                    t.kind = 1;
                    t.photo = self.artwork(
                        mode as usize,
                        (aw as f32 * u.window().scale_factor()).round() as u32,
                    );
                    let choices = all_choices(mode);
                    for (i, (bx, by, ww, hh)) in rects.into_iter().enumerate() {
                        let a = f.btn(
                            x + bx,
                            y + by,
                            ww,
                            hh,
                            &choices[key_index(2, i)].0,
                            format!("key:{}", key_index(2, i)),
                            ROW,
                        );
                        a.radius = if ww >= 70 || i >= 12 { 4 } else { hh / 2 };
                        a.edge = col(0x465361);
                        a.font = if (10..12).contains(&i) { 11 } else { 12 };
                        a.bold = true;
                    }
                }
                5 => system_view::grid(f, x + 38, y + 195, 864, ""),
                _ => {
                    if self.sub == 1 {
                        f.boxy(x + 38, y + 220, 864, 295, SURF).edge = col(KEY);
                    } else if self.sub == 2 {
                        f.boxy(x + 221, y + 215, 498, 302, SURF).edge = col(KEY);
                    } else if self.sub == 3 {
                        palette::mouse_art(f, x + 331, y + 207, 170);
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
}

type Lanes = [(u32, Vec<(String, u32)>)];
fn block_color(s: &str) -> u32 {
    if s.ends_with('↑') {
        0x655480
    } else if s.ends_with('↓') {
        0x185980
    } else {
        0x324052
    }
}

fn block_width(s: &str) -> i32 {
    if s.ends_with("ms") {
        if s.len() >= 8 { 96 } else { 81 }
    } else {
        (crate::i18n::tr(s).chars().count() as i32 * 10 + 7).clamp(38, 142)
    }
}
fn limit(lanes: &Lanes, view: i32) -> i32 {
    lanes
        .iter()
        .map(|(_, v)| v.iter().map(|(s, _)| block_width(s) + GAP).sum::<i32>())
        .max()
        .unwrap_or(0)
        .saturating_sub(view)
        .max(0)
}
pub(super) fn scroll_limit(t: &timeline::Timeline, frame_width: i32) -> i32 {
    limit(&t.view(), track_width(frame_width))
}
fn hit(u: &Studio, x: i32, y: i32) -> Option<Tile> {
    let (x, y) = (x + u.get_macro_left(), y + u.get_macro_top());
    u.get_tiles()
        .iter()
        .find(|v| v.kind == 6 && (v.x..v.x + v.w).contains(&x) && (v.y..v.y + v.h).contains(&y))
}
pub(super) fn wire_gestures(w: &Studio, desk: Rc<RefCell<Desk>>, state: State) {
    let session = drag::wire(w, desk.borrow().timeline.clone());
    let weak = w.as_weak();
    let d = desk.clone();
    let st = state.clone();
    w.on_macro_scroll(move |pos| {
        let Some(u) = weak.upgrade() else { return };
        if !u.get_timeline() || u.get_modal() {
            return;
        }
        let mut desk = d.borrow_mut();
        let pos = pos.clamp(0, u.get_macro_max());
        if pos != desk.scroll {
            desk.scroll = pos;
            desk.paint(&u, &st.borrow().profile);
        }
    });
    let weak = w.as_weak();
    w.on_macro_hit(move |x, y| {
        let Some(u) = weak.upgrade() else {
            return "".into();
        };
        hit(&u, x, y)
            .map(|t| {
                if t.label.is_empty() {
                    "移动".into()
                } else {
                    t.label
                }
            })
            .unwrap_or_default()
    });
    let weak = w.as_weak();
    w.on_macro_gesture(move |sx, sy, ex, ey| {
        let Some(u) = weak.upgrade() else { return };
        if !u.get_timeline() || u.get_modal() {
            return;
        }
        let click = (sx - ex).abs() < 4 && (sy - ey).abs() < 4;
        let active = session.borrow_mut().take();
        if click && active.is_some() {
            return;
        }
        let origin = hit(&u, sx, sy);
        if let Some(ref a) = origin
            && click
        {
            u.invoke_drag(a.lane, a.seq, a.seq);
            return;
        }
        let mut d = desk.borrow_mut();
        let mut moved = false;
        {
            let mut t = d.timeline.borrow_mut();
            if active.is_some() || origin.is_some() {
                // Release can arrive before a move event (fast flick or coalesced input).
                let Some(drag) =
                    active.or_else(|| origin.and_then(|tile| drag::Drag::start(&u, &t, &tile, sx)))
                else {
                    return;
                };
                match drag.commit(&u, &mut t, ex, ey) {
                    Err(e) => u.set_status(e.into()),
                    Ok(false) => return,
                    Ok(true) => {
                        moved = true;
                        u.set_status("已移动宏块".into());
                    }
                }
            } else {
                let (x, y) = (u.get_macro_left(), u.get_macro_top());
                let cells = u
                    .get_tiles()
                    .iter()
                    .filter(|v| {
                        !click
                            && v.kind == 6
                            && v.x < x + sx.max(ex)
                            && v.x + v.w > x + sx.min(ex)
                            && v.y < y + sy.max(ey)
                            && v.y + v.h > y + sy.min(ey)
                    })
                    .map(|v| (v.lane as usize, v.seq as usize))
                    .collect();
                t.mark(cells);
            }
            t.draw(&u);
        }
        if moved {
            d.preview = None;
        }
        d.paint(&u, &state.borrow().profile);
    });
}
#[test]
fn scroll_covers_longest_row_with_native_widths() {
    let v = vec![
        (0, vec![("F2 ↓".to_string(), 0)]),
        (0, vec![("100 ms".to_string(), 0); 15]),
    ];
    for window in [1120, 1240, 1400, 1920] {
        let view = track_width(window);
        assert_eq!(limit(&v, view), 15 * 87 - view);
    }
    assert_eq!(block_width("空格 ↑"), 47);
    assert_eq!(block_width("2000 ms"), 81);
    assert_eq!(block_width("60000 ms"), 96);
}

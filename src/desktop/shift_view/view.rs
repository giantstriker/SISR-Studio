use super::*;
use layout_editor::{mode_name, name_of};

pub(super) const PAGE: usize = 12;
const BAR: i32 = 38;
pub(in crate::desktop) fn modifier(pad: i32, key: &str) -> String {
    match key {
        "触控板" => tr("右触控板"),
        "左扳机软拉" | "右扳机软拉" => {
            let id = if key == "左扳机软拉" { 15 } else { 16 };
            format!("{} {}", glyph(pad, id), tr("软拉"))
        }
        "左摇杆按下" => "L3".into(),
        "右摇杆按下" => "R3".into(),
        _ => NAMES
            .iter()
            .position(|&b| b == key)
            .filter(|&i| i <= 16)
            .map(|i| glyph(pad, i).to_owned())
            .unwrap_or_else(|| tr(key)),
    }
}

pub(in crate::desktop) fn badge(pad: i32, s: &Shift) -> String {
    if s.modifiers.is_empty() {
        tr("缺少激活键")
    } else {
        s.modifiers
            .iter()
            .map(|key| modifier(pad, key))
            .collect::<Vec<_>>()
            .join(" / ")
    }
}

fn caption(s: &Shift) -> String {
    s.menu
        .clone()
        .unwrap_or_else(|| mode_name(&s.source, &s.mode))
}

// Draw a recognizable control shape using the same surfaces and gyroscope
// icon as the main gamepad. The entire card is one hit target.
fn emblem(f: &mut Frame, x: i32, y: i32, source: &str, active: bool, pad: i32) {
    let accent = if active { CYAN } else { INK };
    match source {
        "button_diamond" | "dpad" => {
            for (dx, dy) in [(0, 10), (10, 0), (10, 20), (20, 10)] {
                f.tile(x + dx, y + dy, 9, 9, accent).radius = if source == "dpad" { 2 } else { 5 };
            }
            if source == "dpad" {
                f.tile(x + 9, y + 9, 11, 11, accent);
            }
        }
        "left_trigger" | "right_trigger" => {
            let t = f.btn(
                x - 2,
                y + 3,
                35,
                24,
                glyph(pad, if source == "left_trigger" { 15 } else { 16 }),
                "",
                INPUT,
            );
            t.edge = col(accent);
            t.ink = col(accent);
            t.font = 11;
        }
        "gyro" | "left_gyro" => {
            let t = f.tile(x, y, 30, 30, INPUT);
            t.kind = 7;
            t.radius = 15;
            t.edge = col(accent);
        }
        "joystick" | "right_joystick" => {
            let t = f.tile(x, y, 30, 30, INPUT);
            t.radius = 15;
            t.edge = col(accent);
            let t = f.tile(x + 5, y + 5, 20, 20, KEY);
            t.radius = 10;
            t.edge = col(DIM);
            let t = f.text(
                x,
                y,
                30,
                29,
                if source == "joystick" { "L" } else { "R" },
                11,
                accent,
            );
            t.align = 1;
            t.bold = true;
        }
        _ => {
            let t = f.tile(x, y + 4, 31, 22, INPUT);
            t.radius = 4;
            t.edge = col(accent);
            let (left, w) = match source {
                "left_trackpad" => (3, 12),
                "right_trackpad" => (16, 12),
                _ => (3, 25),
            };
            f.tile(x + left, y + 7, w, 16, accent).radius = 2;
        }
    }
}

impl Choice {
    fn label(&self) -> String {
        match self {
            Choice::Mode(_, label) => tr(label),
            Choice::Create(_, name) | Choice::Menu(_, name) => name.clone(),
        }
    }
}

pub(in crate::desktop) fn short_label(name: &str, value: Option<String>, limit: usize) -> String {
    let prefix = tr(name);
    let Some(value) = value else { return prefix };
    let full = format!("{prefix} · {value}");
    if full
        .chars()
        .map(|c| if c.is_ascii() { 1 } else { 2 })
        .sum::<usize>()
        <= limit
    {
        full
    } else {
        value
    }
}

fn bar(f: &mut Frame, u: &Studio, p: &Profile, source: &str, draft: Option<&Draft>) {
    let x = f.w - 422;
    let on = enabled(u, p).iter().find(|s| s.source == source);
    let is_on = on.is_some() || draft.is_some_and(|d| matches!(d.pane, Pane::Key | Pane::Mode));
    f.tile(x - 13, 97, 435, BAR, SURF);
    f.tile(x - 13, 97, 1, BAR, EDGE);
    f.tile(x - 13, 97 + BAR - 1, 435, 1, EDGE);
    let id = format!("shift:toggle:{source}");
    let t = f.text(x + 287, 102, 76, 28, "模式切换", 12, INK);
    t.align = 1;
    t.action = id.as_str().into();
    f.toggle(x + 367, 106, is_on, &id);
    if !is_on {
        return;
    }
    let key = draft
        .and_then(|d| d.key)
        .map(|s| modifier(input_mode(u), s))
        .or_else(|| on.map(|s| badge(input_mode(u), s)));
    let mode = draft
        .and_then(|d| d.mode.and_then(|i| d.options.get(i)))
        .map(Choice::label)
        .or_else(|| on.map(caption));
    for (dx, w, op, label, tab) in [
        (0, 119, "key", short_label("激活键", key, 17), Pane::Key),
        (
            125,
            158,
            "mode",
            short_label("目标模式", mode, 23),
            Pane::Mode,
        ),
    ] {
        let active = draft.is_some_and(|d| d.pane == tab);
        let t = f.btn(
            x + dx,
            102,
            w,
            28,
            label,
            format!("shift:{op}:{source}"),
            if active { BLUE } else { KEY },
        );
        t.font = 12;
        t.verbatim = true;
        if !active && on.is_some() {
            t.ink = col(CYAN);
        }
    }
}

impl Desk {
    // The two command surfaces use the same right edge. Reserve the strip
    // before laying out their content so palette sizing and hit testing agree.
    pub(in crate::desktop) fn mapping_panel(
        &self,
        f: &mut Frame,
        u: &Studio,
        p: &Profile,
        content: fn(&Desk, &mut Frame, &Studio, &Profile),
    ) {
        let Some(source) = self.current_area(u).filter(|_| {
            u.get_layout_loaded()
                && (u.get_set_index() as usize) < p.base_set_count()
                && !self.inline_entry(u)
                && !(self.commands_open() && self.key_mode == 3)
        }) else {
            return content(self, f, u, p);
        };
        bar(f, u, p, source, None);
        let first = f.v.len();
        f.h -= BAR;
        content(self, f, u, p);
        f.h += BAR;
        for tile in &mut f.v[first..] {
            tile.y += BAR;
        }
    }
}

impl Panel {
    pub(in crate::desktop) fn draw(&self, f: &mut Frame, u: &Studio, p: &Profile) {
        let Some(d) = self.pending.as_ref() else {
            return;
        };
        let x = f.w - 422;
        let bottom = f.h - 65;
        f.tile(x - 13, 97, 435, bottom - 97, SURF).action = "block".into();
        f.tile(x - 13, 97, 1, bottom - 97, EDGE);
        let list = enabled(u, p);
        let pad = input_mode(u);
        if d.pane == Pane::Sources {
            f.text(x, 103, 358, 30, "选择切换区域", 16, WHITE).bold = true;
            let pitch = ((bottom - 149) / 6).clamp(53, 77);
            for (i, (source, _)) in areas().enumerate() {
                let left = x + 207 * (i % 2) as i32;
                let top = 144 + pitch * (i / 2) as i32;
                let on = list.iter().find(|s| s.source == source);
                let selected = layout::source_key(&u.get_input_name()) == source;
                let b = f.boxy(
                    left,
                    top,
                    201,
                    pitch - 6,
                    if selected { 0x2a435c } else { ROW },
                );
                b.action = format!("shift:area:{source}").into();
                b.edge = col(if selected { CYAN } else { EDGE });
                emblem(f, left + 10, top + (pitch - 36) / 2, source, selected, pad);
                let mid = top + (pitch - 6) / 2;
                f.text(left + 49, mid - 23, 147, 23, name_of(source), 13, WHITE)
                    .verbatim = true;
                let sub = on.map_or_else(
                    || tr("未开启"),
                    |s| format!("{} · {}", badge(pad, s), caption(s)),
                );
                f.text(
                    left + 49,
                    mid,
                    147,
                    21,
                    sub,
                    11,
                    if on.is_some() { CYAN } else { DIM },
                )
                .verbatim = true;
            }
            f.icon(x + 376, 103, 32, 28, "\u{e711}", "shift:cancel", DIM)
                .font = 11;
            return;
        }
        bar(f, u, p, d.source, Some(d));
        let title = if d.pane == Pane::Remove {
            tr("关闭模式切换")
        } else {
            tr("模式切换")
        };
        let title = f.text(
            x,
            139,
            303,
            28,
            format!("{} · {title}", name_of(d.source)),
            15,
            WHITE,
        );
        title.bold = true;
        title.verbatim = true;
        f.btn(x + 317, 139, 90, 27, "取消", "shift:cancel", KEY)
            .font = 12;
        if d.pane == Pane::Remove {
            f.text(
                x,
                188,
                406,
                28,
                "将移除此区域的第二套映射，普通映射保留。",
                13,
                INK,
            );
            f.text(x, 218, 406, 24, "可在映射页撤销这次关闭。", 12, DIM);
            f.btn(x, 262, 200, 32, "确认关闭", "shift:remove", KEY).ink = col(0xffac8c);
            return;
        }
        if d.pane == Pane::Ready {
            f.text(x, 174, 405, 26, "先打开右上角的「模式切换」。", 12, DIM);
            return;
        }
        let existing = list.iter().any(|s| s.source == d.source);
        let hint = match (existing, d.pane, d.key, d.mode) {
            (true, Pane::Key, ..) => "选择新的激活键。切换后的映射保持不变。",
            (true, ..) => "选择新模式，激活键保持不变。",
            (false, Pane::Key, Some(_), _) => "已选激活键。点上方「目标模式」选择按住时的用法。",
            (false, Pane::Key, ..) => "点选要按住的键，也可以直接点左侧手柄。",
            (false, Pane::Mode, None, Some(_)) => {
                "已选模式。点上方「激活键」，或直接点左侧手柄上的按键。"
            }
            _ => "选择按住激活键时要使用的模式。",
        };
        f.text(x, 170, 407, 23, hint, 12, DIM);
        let pitch = 42;
        let y = 221;
        if d.pane == Pane::Key {
            f.text(x, 196, 405, 23, "激活键", 13, CYAN).bold = true;
            let order = [
                [2, 3, 4, 5],
                [14, 15, 16, 17],
                [0, 1, 8, 9],
                [6, 7, 13, 12],
                [10, 11, 18, 19],
                [20, 22, 21, usize::MAX],
                [23, 25, 24, usize::MAX],
            ];
            for (i, row) in order.into_iter().enumerate() {
                let top = y + i as i32 * pitch;
                let width = if row[3] == usize::MAX { 138 } else { 103 };
                for (col, idx) in row.into_iter().enumerate() {
                    let Some(&key) = layout::MODIFIERS.get(idx) else {
                        continue;
                    };
                    let hit = d.key == Some(key);
                    let b = f.btn(
                        x + col as i32 * width,
                        top,
                        width - 6,
                        pitch - 4,
                        modifier(pad, key),
                        format!("shift:button:{key}"),
                        if hit { BLUE } else { KEY },
                    );
                    b.font = if idx > 19 { 11 } else { 12 };
                    b.verbatim = true;
                }
            }
        } else if d.pane == Pane::Mode {
            f.text(x, 196, 215, 23, "目标模式", 13, CYAN).bold = true;
            if d.options.len() > PAGE {
                for (dx, valid, label, id) in [
                    (216, d.first > 0, "上一页", "shift:up"),
                    (
                        315,
                        d.first + PAGE < d.options.len(),
                        "下一页",
                        "shift:down",
                    ),
                ] {
                    let b = f.btn(
                        x + dx,
                        196,
                        92,
                        22,
                        label,
                        if valid { id } else { "" },
                        if valid { KEY } else { ROW },
                    );
                    b.font = 11;
                    if !valid {
                        b.ink = col(MUTED);
                    }
                }
            }
            for (idx, c) in d.options.iter().enumerate().skip(d.first).take(PAGE) {
                let n = idx - d.first;
                let left = x + 207 * (n % 2) as i32;
                let top = y + pitch * (n / 2) as i32;
                let label = match c {
                    Choice::Menu(_, name) => name.clone(),
                    _ => c.label(),
                };
                let b = f.btn(
                    left,
                    top,
                    201,
                    pitch - 4,
                    label,
                    format!("shift:choose:{idx}"),
                    if d.mode == Some(idx) { BLUE } else { KEY },
                );
                b.font = 12;
                b.verbatim = true;
            }
        }
    }
}

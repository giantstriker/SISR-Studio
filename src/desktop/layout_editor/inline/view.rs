use super::*;

const WIDTH: i32 = 403;
const PAD: i32 = 8;
const ROW_GAP: i32 = 5;

fn short_label(s: &str) -> bool {
    s.chars()
        .map(|ch| if ch.is_ascii() { 1 } else { 2 })
        .sum::<usize>()
        <= 26
}

fn columns(items: &[&str]) -> i32 {
    if items.iter().all(|s| short_label(&tr(s))) {
        2
    } else {
        1
    }
}

fn height(r: &Row, open: bool) -> i32 {
    if r.legacy {
        return 65;
    }
    match r.field.kind {
        Kind::Section => 29,
        Kind::Picker => 0,
        Kind::MsGripToolbar => 48,
        Kind::MsStabButtons => 115,
        Kind::MsCurveCanvas => 300,
        Kind::MsBanner => 42,
        Kind::Choice(items) if open => {
            let cols = columns(items);
            67 + 33
                * (items.iter().filter(|s| !s.is_empty()).count() as i32 + cols - 1)
                    .div_euclid(cols)
        }
        Kind::Toggle if short_label(&tr(r.field.label)) => 43,
        _ => 65,
    }
}

fn render_field(f: &mut Frame, x: i32, y: i32, row: &Row, rev: u64, i: usize, open: bool) {
    let field = &row.field;
    let start = f.v.len();
    let raw = row.raw.as_deref();
    let label = if row.path.pos() == 0 {
        tr(field.label)
    } else {
        format!("{}  #{}", tr(field.label), row.path.pos() + 1)
    };
    let bg = f.tile(x, y, WIDTH, height(row, open), ROW);
    bg.radius = 5;
    let can_reset = !field.key.starts_with("ms_") && raw.is_some();
    let compact = matches!(field.kind, Kind::Toggle) && short_label(&tr(field.label));
    let t = f.text(
        x + PAD,
        if compact { y + 10 } else { y + 3 },
        if compact {
            201
        } else if can_reset && !matches!(field.kind, Kind::Toggle) {
            305
        } else {
            WIDTH - PAD * 2
        },
        23,
        label,
        if compact { 12 } else { 13 },
        WHITE,
    );
    t.verbatim = true;
    let id = |op: &str| format!("inline:{op}:{rev}:{i}");
    let cy = if compact { y + 7 } else { y + 29 };
    let left = x + PAD;
    let width = WIDTH - 2 * PAD;
    let current = fields::shown(field,raw);
    match field.kind {
        Kind::Slider(_, unit, _) => {
            if !can_reset && !field.key.starts_with("ms_") {
                let range = format!(
                    "{} – {} {}",
                    field.number(field.lo),
                    field.number(field.hi),
                    tr(unit)
                );
                let label = &mut f.v[start + 1];
                label.w = 255;
                let t = f.text(x + 267, y + 3, 128, 23, range, 11, DIM);
                t.verbatim = true;
                t.align = 2;
            }
            let bar = f.tile(left, cy, width - 99, 28, 0);
            bar.kind = 14;
            bar.seq = fields::slider_value(field,raw)
                .map_or(-1, |v| fraction(field, v));
            bar.action = id("slide").into();
            let t = f.btn(left + width - 95, cy, 95, 28, current, id("value"), KEY);
            t.font = 12;
            t.verbatim = true;
        }
        Kind::Toggle => {
            let yes = raw == Some("1");
            let no = raw == Some("0");
            let normal = yes || no || raw.is_none();
            let offset = if compact { left + 209 } else { left };
            let step = if compact { 60 } else { (width + 3) / 3 };
            if !field.key.starts_with("ms_") {
                let t = f.btn(
                    offset,
                    cy,
                    step - 3,
                    28,
                    if normal {
                        tr("未设置")
                    } else {
                        format!("{} {current}", tr("旧值"))
                    },
                    if can_reset {
                        id("unset")
                    } else {
                        String::new()
                    },
                    if raw.is_none() { INPUT } else { KEY },
                );
                t.ink = col(if raw.is_none() { CYAN } else { INK });
                t.font = 12;
                t.verbatim = true;
            }
            for (j, title) in ["关", "开启"].iter().enumerate() {
                let selected = if j == 0 { no } else { yes };
                f.btn(
                    offset + step * (j as i32 + 1),
                    cy,
                    step - 3,
                    28,
                    title,
                    format!("{}:{j}", id("set")),
                    if selected { BLUE } else { KEY },
                )
                .font = 12;
            }
        }
        Kind::Choice(items) => {
            let marker = if open { "▲" } else { "▼" };
            let t = f.btn(
                left,
                cy,
                width,
                28,
                format!("{current}   {marker}"),
                id("list"),
                if open { INPUT } else { KEY },
            );
            t.verbatim = true;
            t.font = 12;
            if open {
                let cols = columns(items);
                let step = (width + 5) / cols;
                for (j, (n, s)) in items
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| !s.is_empty())
                    .enumerate()
                {
                    let selected = raw.and_then(|s| s.parse::<usize>().ok()) == Some(n);
                    let t = f.btn(
                        left + (j as i32 % cols) * step,
                        cy + 34 + (j as i32 / cols) * 33,
                        step - 5,
                        28,
                        s,
                        format!("{}:{n}", id("set")),
                        if selected { BLUE } else { KEY },
                    );
                    t.font = 12;
                    if field.key == "ms_curve" {
                        t.help_key = format!("field:ms_curve_{n}").into();
                    }
                }
            }
        }
        _ if row.legacy => {
            f.btn(left, cy, width, 28, current, id("value"), KEY).font = 12;
        }
        _ => return,
    }
    if can_reset && !matches!(field.kind, Kind::Toggle) {
        let t = f.btn(
            x + WIDTH - 85,
            y + 3,
            77,
            23,
            "还原未设",
            id("unset"),
            INPUT,
        );
        t.font = 11;
        t.ink = col(INK);
    }
    let key = if row.legacy {
        row.path.key()
    } else {
        field.key
    };
    let help: slint::SharedString = format!("field:{key}").into();
    for t in &mut f.v[start..] {
        if t.help_key.is_empty() && (t.action != "" || !t.label.is_empty()) {
            t.help_key = help.clone();
        }
    }
}

// Transform just the body, leaving the source selector and mode-shift controls
// pinned. Keep partial controls at their original size and clip their hit area.
fn crop(body: &mut Vec<Tile>, first: usize, top: i32, bottom: i32, scroll: i32) {
    let mut dst = first;
    for src in first..body.len() {
        let tile = &mut body[src];
        tile.y -= scroll;
        if tile.y >= bottom || tile.y + tile.h <= top {
            continue;
        }
        tile.crop_top = (top - tile.y).max(0);
        tile.crop_bottom = (tile.y + tile.h - bottom).max(0);
        if dst != src {
            body.swap(dst, src);
        }
        dst += 1;
    }
    body.truncate(dst);
}

impl Desk {
    pub(in crate::desktop) fn draw_inline(
        &self,
        f: &mut Frame,
        u: &Studio,
        first: usize,
        top: i32,
        mut y: i32,
    ) {
        let panel = &self.inline;
        let x = f.w - 422;
        let bottom = f.h - 65;
        let visible = bottom - top;
        if visible <= 0 {
            return;
        }
        if panel.group == "gyro" && native_gyro::supports(&panel.mode) {
            if native_gyro::direct() {
                f.text(x, y, WIDTH, 26, "Steam 直连 · 防抖与加速", 14, CYAN).bold = true;
                y += 28;
                for (i, label) in native_gyro::LABELS.iter().enumerate() {
                    let button = f.btn(x + i as i32 * 102, y, 97, 28, *label,
                        format!("inline:nativegyro:{}:{i}", panel.revision), KEY);
                    button.font = 12;
                    button.help_key = "nativegyro".into();
                }
                y += 34;
            } else if !u.get_game_mode() && crate::hid::switcher::shield_mode().uses_relay() {
                f.btn(x, y, WIDTH, 29, "关闭屏蔽并切换到 Steam 直连", "gyro_direct", KEY);
                y += 35;
            }
        }
        if panel.mode == "mouse_region" {
            f.btn(
                x,
                y,
                151,
                29,
                if self.guide.enabled {
                    "关闭校正线"
                } else {
                    "显示校正线"
                },
                "region-guide",
                if self.guide.enabled { BLUE } else { KEY },
            );
            f.text(x + 161, y, 242, 29, "红线交点为主屏幕中心", 12, DIM);
            y += 35;
        }
        if panel.ms {
            f.text(x + 2, y, 245, 30, "MS 空间与曲线", 14, CYAN).bold = true;
            f.btn(
                x + 248,
                y,
                155,
                29,
                "恢复默认设置",
                "msbtn:reset_defaults",
                KEY,
            )
            .font = 12;
            y += 36;
        }
        if !panel.rows.is_empty() && !matches!(panel.rows[0].field.kind, Kind::Section) {
            f.text(x, y, WIDTH, 28, "行为参数", 13, CYAN).bold = true;
            y += 30;
        }
        let row_height = |(i, r): (usize, &Row)| height(r, panel.expanded == Some(i)) + ROW_GAP;
        let commands_y = y + panel.rows.iter().enumerate().map(row_height).sum::<i32>();
        let commands_height = if panel.commands.is_empty() {
            0
        } else {
            29 + panel.commands.len().div_ceil(2) as i32 * 35
        };
        let total = commands_y + commands_height + PAD;
        let max = (total - bottom).max(0);
        let editing = self.inline_number();
        let mut pos = panel.scroll.get().clamp(0, max);
        // A button at the edge can be clicked while only a part of its row
        // is visible. Reveal the resulting choices or number input in place.
        if let Some(i) = panel.reveal.take().or(editing)
            && let Some(row) = panel.rows.get(i)
        {
            let from = y - top
                + panel.rows[..i]
                    .iter()
                    .enumerate()
                    .map(row_height)
                    .sum::<i32>();
            let size = row_height((i, row)).min(visible);
            pos = pos.clamp(from + size - visible, from).clamp(0, max);
        }
        panel.scroll.set(pos);
        panel
            .viewport
            .set((top + u.get_frame_h().max(720) - f.h, visible, max));
        for (i, r) in panel.rows.iter().enumerate() {
            if y - pos >= bottom {
                break;
            }
            let h = row_height((i, r));
            if y + h - pos > top {
                match r.field.kind {
                    _ if editing == Some(i) => {
                        f.tile(x, y, WIDTH, 65, INPUT).radius = 5;
                        f.text(x + PAD, y + 3, WIDTH - 2 * PAD, 23, &self.edit, 12, CYAN)
                            .verbatim = true;
                        f.field(x + PAD, y + 28, 215, 30);
                        f.btn(x + 230, y + 28, 78, 30, "取消", "cancelentry", KEY)
                            .font = 12;
                        f.btn(x + 315, y + 28, 80, 30, "确定", "ok", BLUE).font = 12;
                    }
                    Kind::Section if !r.legacy => {
                        f.text(x + 1, y + 2, WIDTH - 2, 27, r.field.label, 13, CYAN)
                            .bold = true;
                    }
                    Kind::MsGripToolbar => ms_gyro_ui::draw_grip_toolbar(f, x, y, WIDTH),
                    Kind::MsStabButtons => {
                        ms_gyro_ui::draw_stab_buttons(f, &crate::motion_ms::config(), x, y, WIDTH)
                    }
                    Kind::MsCurveCanvas => ms_gyro_ui::draw_curve_canvas(
                        f,
                        &crate::motion_ms::config(),
                        self.ms_selected_pt,
                        x,
                        y,
                        WIDTH,
                    ),
                    Kind::MsBanner => {
                        f.text(
                            x + PAD,
                            y,
                            WIDTH - 2 * PAD,
                            36,
                            if crate::motion_ms::relay_passes_through() {
                                "MS 已开启 · 1∶1 直通"
                            } else {
                                "MS 已开启 · 仅处理转鼠标"
                            },
                            12,
                            INK,
                        );
                    }
                    _ => render_field(f, x, y, r, panel.revision, i, panel.expanded == Some(i)),
                }
            }
            y += h;
        }
        if commands_height > 0 && commands_y - pos < bottom {
            f.text(x + 1, commands_y, WIDTH - 2, 27, "更多指令", 13, CYAN)
                .bold = true;
            for (i, (label, _)) in panel.commands.iter().enumerate() {
                let y = commands_y + 29 + (i as i32 / 2) * 35;
                if y - pos >= bottom {
                    break;
                }
                if y - pos + 30 <= top {
                    continue;
                }
                let b = f.btn(
                    x + (i as i32 % 2) * 204,
                    y,
                    198,
                    30,
                    label,
                    format!("inline:binding:{}:{i}", panel.revision),
                    KEY,
                );
                b.font = 12;
                b.verbatim = true;
                b.help_key = "morebindings".into();
            }
        }
        crop(&mut f.v, first, top, bottom, pos);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clipping_keeps_header_and_bounds_both_edges_with_no_phantom_buttons() {
        let tile = |y, h| Tile {
            y,
            h,
            ..Default::default()
        };
        let mut tiles = vec![
            tile(40, 33),
            tile(100, 35),
            tile(140, 55),
            tile(220, 49),
            tile(270, 90),
            tile(390, 20),
        ];
        crop(&mut tiles, 1, 100, 240, 55);
        let bounds = tiles
            .iter()
            .map(|t| (t.y, t.h, t.crop_top, t.crop_bottom))
            .collect::<Vec<_>>();
        assert_eq!(
            bounds,
            vec![
                (40, 33, 0, 0),
                (85, 55, 15, 0),
                (165, 49, 0, 0),
                (215, 90, 0, 65)
            ]
        );
    }
}

use super::*;

impl Desk {
    pub(super) fn drawer(&self, f: &mut Frame, u: &Studio, p: &Profile) {
        let props = self.popup == "props";
        if !props
            && (self.motion_advanced || (self.group == "gyro" && crate::motion_ms::enabled()))
            && self.motion_draw(f, u, p)
        {
            return;
        }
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
                .map_or(src.as_str(), |i| glyph(input_mode(u), i));
            let trigger = if act == 0 {
                "常规按压"
            } else {
                edit::LABELS[act]
            };
            let label = u
                .get_rows()
                .row_data(row)
                .map(|r| mapping_keys::translated_mapping(output_mode(u), &r.output))
                .unwrap_or_default();
            f.text(
                x + 17,
                y + 32,
                311,
                19,
                format!("{} · {} · {label}", crate::i18n::tr(badge), crate::i18n::tr(trigger)),
                12,
                CYAN,
            ).verbatim = true;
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
                    format!("修饰键 · {}", current_modifier(u, p, self.modifier)),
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
                ("反转输入 (Invert)", crate::advanced::INVERT_INPUT),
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
                    f.text(x + 15, yy + 24, 234, 18, help, 11, MUTED);
                    if key != "hold_repeats" && p.read_setting(set, row, "", key).is_none() {
                        let old = key == crate::advanced::INVERT_INPUT
                            && p.read_setting(set, row, "", "invert").is_some();
                        f.text(
                            x + 252,
                            yy + 14,
                            26,
                            22,
                            if old { "旧值" } else { "未设" },
                            11,
                            DIM,
                        );
                        for (dx, label, v) in [(281, "关", 0), (313, "开", 1)] {
                            f.btn(
                                x + dx,
                                yy + 12,
                                30,
                                26,
                                label,
                                format!("flag:{key}:{v}"),
                                KEY,
                            );
                        }
                    } else {
                        f.toggle(
                            x + 298,
                            yy + 15,
                            p.command_flag(set, row, key),
                            &format!("flag:{key}"),
                        );
                    }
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
                    let (lo, hi, default) = advanced::timing_bounds(key, act == 1);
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
                _ if self.group == "gyro" => "陀螺仪",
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
                if key == advanced::GYRO_MASK {
                    gyro::HEIGHT
                } else if key == "gyro_button_invert" {
                    27
                } else if matches!(key, "deadzone_shape" | "haptic_intensity") {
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
                    if key == advanced::GYRO_MASK {
                        gyro::draw(f, p, set, gyro::source(u), x + 17, yy, 427 - gutter);
                        yy += hh + 6;
                        continue;
                    }
                    if key == "gyro_button_invert" {
                        gyro::draw_behavior(f, p, set, x + 17, yy, 427 - gutter);
                        yy += hh + 6;
                        continue;
                    }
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
}

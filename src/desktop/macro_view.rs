use super::*;

impl Desk {
    pub(super) fn macro_view(&self, f: &mut Frame, u: &Studio, d: &timeline::Timeline) {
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

    pub(super) fn picker(&self, f: &mut Frame, u: &Studio) {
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
        let mode = display_mode(u);
        if !self.filter.is_empty() {
            let mut i = 0;
            for (n, (label, cmd)) in all_choices(mode).iter().enumerate() {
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
}

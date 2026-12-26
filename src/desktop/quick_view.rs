use super::*;

impl Desk {
    pub(super) fn quick(&self, f: &mut Frame, u: &Studio, profile: &Profile) {
        let x = f.w - 422;
        let input = u.get_input_name();
        let mode = u.get_mode();
        f.tile(x - 12, 97, 435, f.h - 162, SURF);
        f.tile(x - 12, 97, 1, f.h - 162, EDGE);
        if let Some(g) = behavior::source(&input) {
            if behavior::header(f, u, profile, x, g) {
                return;
            }
        } else {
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
                if u.get_layout_loaded() {format!("{set}  ·  {}", group_label(&input))} else {group_label(&input).to_string()},
                11,
                DIM,
            );
        }
        if input == "陀螺仪" {
            let ms_on = crate::motion_ms::enabled();
            f.text(x + 3, 161, 130, 24, "陀螺仪行为", 13, WHITE).bold = true;
            let (msg, ink) = if ms_on {
                ("MS 曲线接管中转手柄 · 无损底座", CYAN)
            } else if u.get_gyro_available() {
                ("实体手柄陀螺仪可用", CYAN)
            } else {
                ("未检测到陀螺仪 · 仍可编辑", DIM)
            };
            f.text(x + 135, 161, 269, 24, msg, 12, ink).align = 2;
            for (i, title) in ["关闭", "陀螺仪转鼠标", "转摇杆视角", "转视角", "鼠标区域", "转摇杆偏移", "十字键", "方向性滑动"]
                .iter()
                .enumerate()
            {
                f.btn(
                    x + 3 + 204 * (i as i32 % 2),
                    190 + 36 * (i as i32 / 2),
                    199,
                    27,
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
                let set = u.get_set_index() as usize;
                gyro::draw(f, profile, set, mode, x + 3, 370, 403);
                let y = 376 + gyro::HEIGHT;
                gyro::draw_behavior(f, profile, set, x + 3, y, 403);
                let adv_label = if ms_on && matches!(u.get_gyro(), 1 | 2 | 3 | 5) {
                    "    MS 空间与曲线"
                } else {
                    "    高级设置"
                };
                f.btn(x + 3, y + 34, 198, 30, adv_label, "advanced:gyro", KEY);
                f.icon(x + 36, y + 34, 24, 30, "\u{e713}", "advanced:gyro", CYAN);
                f.btn(x + 207, y + 34, 199, 30, "Steam 进阶布局  ↗", "native", BLUE);
            } else {
                f.btn(x + 3, 413, 403, 30, "在 Steam 中打开进阶布局  ↗", "native", BLUE);
            }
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
            "在 Steam 中打开进阶布局  ↗",
            "native",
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
    pub(super) fn palette(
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
}

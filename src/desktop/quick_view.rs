use super::*;

impl Desk {
    pub(super) fn quick(&self, f: &mut Frame, u: &Studio, profile: &Profile) {
        let x = f.w - 422;
        let input = u.get_input_name();
        let mode = input_mode(u);
        f.tile(x - 12, 97, 435, f.h - 162, SURF);
        f.tile(x - 12, 97, 1, f.h - 162, EDGE);
        let mut offset = 0;
        if input.starts_with("陀螺仪") && input != "陀螺仪" {
            f.btn(x, 103, 370, 28, "‹ 陀螺仪  ·  十字键设置", "gyro", KEY);
            f.btn(x + 380, 103, 28, 28, "×", "closequick", ROW);
            for (j, d) in ["上", "下", "左", "右"].iter().enumerate() {
                f.btn(
                    x + j as i32 * 102,
                    135,
                    99,
                    25,
                    format!("向{d}"),
                    format!("gyrodir:{d}"),
                    if input.ends_with(*d) { BLUE } else { ROW },
                );
            }
            offset = 8;
        } else if u.get_layout_loaded() && let Some(g)=behavior::menu_input(&input).filter(|s|behavior::button_group(s)) {
            if behavior::header(self,f,u,profile,x,g){return;}
        } else if let Some(g) = behavior::source(&input) {
            offset = if g.contains("触控板") { 39 } else { 8 };
            if behavior::header(self, f, u, profile, x, g) {
                return;
            }
        } else {
            let trigger = matches!(input.as_str(), "左扳机" | "右扳机");
            f.text(x, 106, if trigger { 240 } else { 374 }, 29, input_title(mode, &input), 17, WHITE)
                .bold = true;
            // Trigger travel is a separate analog control, specific to LT/RT.
            if trigger {
                f.btn(x + 248, 106, 120, 28, "扳机指令", "layoutedit:trigger", KEY).font = 12;
            }
            f.icon(x + 381, 106, 30, 30, "\u{e711}", "closequick", DIM)
                .font = 10;
            let set = u
                .get_sets()
                .row_data(u.get_set_index() as usize)
                .unwrap_or_default();
            let menus = u.get_layout_loaded() && behavior::menu_input(&input).is_some();
            if menus {
                f.btn(x + 279, 135, 124, 24, "虚拟菜单  ▼", "qbehavior", KEY).font = 12;
            }
            f.text(
                x,
                134,
                if menus { 270 } else { 401 },
                20,
                if u.get_layout_loaded() {
                    format!("{}  ·  {}", crate::i18n::set_title(set.as_str()),crate::i18n::tr(group_label(&input)))
                } else {
                    group_label(&input).to_string()
                },
                11,
                DIM,
            ).verbatim=u.get_layout_loaded();
        }
        if input == "陀螺仪" && shift_view::has_settings(profile, u.get_set_index() as usize, "gyro") {
            f.btn(x + 93, 103, 106, 28, "切换后参数", "shift:open:gyro", KEY).font = 12;
        }
        if input == "陀螺仪" && crate::motion_ms::enabled() && matches!(u.get_gyro(), 1 | 2 | 3 | 5) {
            f.btn(x + 216, 103, 156, 28, "MS 曲线设置", "open_ms_gyro", BLUE).font = 12;
        }
        if input == "陀螺仪" && u.get_gyro() == 6 {
            f.btn(x + 204, 102, 170, 28, "编辑十字键方向指令", "gyrodir:上", BLUE);
        }
        let first = f.v.len();
        if input == "陀螺仪" {
            let ms_on = crate::motion_ms::enabled();
            f.text(x + 3, 161, 130, 24, "陀螺仪行为", 13, WHITE).bold = true;
            let calibrated = crate::motion_ms::output_bias_active();
            let (msg, ink) = if calibrated && crate::motion_ms::relay_passes_through() {
                if crate::motion_ms::idle_bias_active() {
                    ("闲置校准已生效 · 1∶1", GREEN)
                } else {
                    ("已校准 · 保持 1∶1 增益", GREEN)
                }
            } else if ms_on && crate::motion_ms::relay_passes_through() {
                ("MS 已开启 · 1∶1 直通", CYAN)
            } else if ms_on {
                ("MS 已开启 · 仅处理转鼠标", CYAN)
            } else if u.get_gyro_available() {
                ("实体手柄陀螺仪可用", CYAN)
            } else {
                ("未检测到陀螺仪 · 仍可编辑", DIM)
            };
            f.text(x + 135, 161, 269, 24, msg, 12, ink).align = 2;
            for (i, title) in [
                "关闭",
                "陀螺仪转鼠标",
                "转摇杆视角",
                "转视角",
                "鼠标区域",
                "转摇杆偏移",
                "十字键",
                "方向性滑动",
            ]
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
                246,
                23,
                "转发传感器数据（PS / NS，重启输出生效）",
                12,
                DIM,
            )
            .action = "sensor".into();
            let zero = f.btn(
                x + 278, 335, 128, 29,
                if calibrated { "管理输出校准" } else { "静止校准 · 3 秒" },
                "msbtn:open_calib", KEY,
            );
            zero.font = 12;
            zero.ink = col(if calibrated { GREEN } else { CYAN });
            if u.get_gyro() > 0 {
                let set = u.get_set_index() as usize;
                gyro::draw(f, profile, set, gyro::source(u), x + 3, 370, 403);
                let y = 376 + gyro::HEIGHT;
                gyro::draw_behavior(f, profile, set, x + 3, y, 403);
            }
            let y = if u.get_gyro() > 0 { 376 + gyro::HEIGHT + 35 } else { 373 };
            self.draw_inline(f, u, first, 156, y);
            return;
        }
        let mut populated = [false; 6];
        let mut slots = vec![];
        for (i, row) in u.get_rows().iter().enumerate().filter(|(_, r)| r.source==input) {
            if let Some(press) = edit::LABELS.iter().position(|&label| label == row.trigger.as_str()) {
                populated[press] = true;
                if press == u.get_trigger_index() as usize { slots.push((i, row)); }
            }
        }
        for (i, s) in edit::LABELS.iter().enumerate() {
            let a = f.btn(
                x + i as i32 % 3 * 136,
                156 + offset + i as i32 / 3 * 26,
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
            let selected = u.get_trigger_index()==i as i32;
            if !selected {
                a.ink = col(if populated[i] { INK } else { DIM });
            } else {
                a.edge = col(0x97daff);
            }
            if populated[i] {
                f.dot(x + i as i32 % 3 * 136 + 9,166 + offset + i as i32 / 3 * 26,
                    if selected { WHITE } else { CYAN });
            }
        }
        let many = slots.len() > 1;
        let dy = offset
            + if u.get_trigger_index() == 5 {
                f.btn(
                    x + 3,
                    215 + offset,
                    403,
                    28,
                    format!("组合键修饰键  ·  {}   ▼", current_modifier(u, profile, self.modifier)),
                    "chord",
                    KEY,
                );
                36
            } else {
                0
            };
        let target_mode = output_mode(u);
        let compact_slots = many && f.h < 810;
        if !compact_slots {
            f.boxy(x, 214 + dy, 411, if many { 84 } else { 44 }, BG);
            let press = edit::LABELS.get(u.get_trigger_index() as usize).copied().unwrap_or_default();
            let summary = format!("{}   ·   {}", crate::i18n::tr(&input_title(mode, &input)), crate::i18n::tr(press));
            f.text(x + 11, 215 + dy, 386, 20, summary, 12, DIM).verbatim = true;
            let current = u
                .get_rows()
                .row_data(u.get_selected() as usize)
                .map(|r| mapping_keys::translated_mapping(target_mode, &r.output))
                .unwrap_or_else(|| crate::i18n::tr("未绑定"));
            let caption = format!("→   {current}");
            let t = f.text(x + 11, 234 + dy, 388, 22, caption, 14, CYAN);
            t.bold = true;
            t.verbatim = true;
        }
        if many {
            for (n, (i, row)) in slots.iter().take(6).enumerate() {
                let slot = f.btn(
                    x + 11 + n as i32 * 65,
                    if compact_slots { 214 + dy } else { 263 + dy },
                    62,
                    27,
                    mapping_caption(target_mode, &row.output),
                    format!("row:{i}"),
                    if *i == u.get_selected() as usize {
                        BLUE
                    } else {
                        KEY
                    },
                );
                slot.font = 11;
                slot.verbatim = row.output.contains("  /  ");
            }
        }
        let y = dy
            + if compact_slots {
                246
            } else if many {
                306
            } else {
                266
            };
        for (i, (tab, name)) in palette::QUICK_TABS.into_iter().enumerate() {
            let left = i as i32 * 410 / 4;
            let right = (i as i32 + 1) * 410 / 4;
            f.btn(
                x + 2 + left,
                y,
                right - left - 4,
                28,
                name,
                format!("keys:{tab}"),
                if u.get_category() == tab { BLUE } else { KEY },
            );
        }
        let current = profile
            .command_label(u.get_set_index() as usize, u.get_selected() as usize)
            .0;
        let top = y + 38;
        // Leave room for action-set, record, macro and local layout controls
        // even with a chord modifier and the touchpad header at minimum size.
        let height = (f.h - 65 - top - 132).clamp(140, 208).min(f.h - 65 - top - 104);
        let area = (x + 2, top, 406, height);
        palette::draw(
            f, target_mode, u.get_category(), area, &current,
            self.art[target_mode as usize].clone(), palette::Surface::Quick,
        );
        let y = top + height + 2;
        let tight = y + 138 > f.h - 65;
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
                    "等待按键 · Esc 取消"
                } else {
                    "从键盘录入"
                },
                "listen",
            ),
            ("清除这条绑定", "clear"),
        ]
        .iter()
        .enumerate()
        {
            let enabled = i == 0 || u.get_selected() >= 0;
            let t = f.btn(
                x + 3 + (i as i32 % 2) * 204,
                y + if tight { 40 } else { 46 },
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
        let edit_y = y + if tight { 69 } else { 80 };
        f.btn(
            x + 3,
            edit_y,
            198,
            28,
            if many { "编辑宏 / 多重绑定" } else { "宏 / 多重绑定" },
            "macro",
            KEY,
        ).font = 12;
        f.btn(x + 207, edit_y, 198, 28, "系统 / 视角", "qsystem", KEY).font = 12;
        if !self.inline.group().is_empty() {
            self.draw_inline(f, u, first, 155 + offset, edit_y + 37);
            return;
        }
        if tight {
            return;
        }
        f.text(
            x + 2,
            y + 114,
            406,
            22,
            if document::copy_only(u) {
                "Ctrl+S 另存副本 · 原件不变"
            } else if u.get_syncing() {
                "自动保存并尝试应用到 Steam · Ctrl+Z 撤销"
            } else {
                "Ctrl+S 应用到 Steam · Ctrl+Z 撤销"
            },
            11,
            MUTED,
        );
    }
}

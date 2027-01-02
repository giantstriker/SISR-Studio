use super::{BLUE, CYAN, DIM, Desk, EDGE, Frame, INK, KEY, ROW, SURF, Studio, WHITE, col};
use crate::rumble::MAX_GAIN;

pub(super) const PAGE: i32 = 5;

// Slint sliders send a normalized position once on release.
const POSITION_STEP: u32 = 100_000 / MAX_GAIN as u32;
fn intensity(current: u16, value: &str) -> Result<u16, String> {
    match value {
        "inc" => Ok(current.saturating_add(1).min(MAX_GAIN)),
        "dec" => Ok(current.saturating_sub(1)),
        _ => value
            .parse::<u32>()
            .ok()
            .filter(|&v| v <= 100_000)
            .map(|v| ((v + POSITION_STEP / 2) / POSITION_STEP) as u16)
            .ok_or_else(|| "振动强度应在 0% 到 800% 之间".to_owned()),
    }
}

fn motor(f: &mut Frame, x: i32, y: i32, width: i32, label: &str, channel: &str, level: u16) {
    f.text(x + 17, y, 96, 30, label, 14, INK);
    let action = format!("rumb:{channel}");
    let slider = f.tile(x + 82, y + 1, width - 263, 28, 0);
    slider.kind = 14;
    slider.seq = i32::from(level) * POSITION_STEP as i32;
    slider.action = action.clone().into();
    // Use the same track inset as the Slint thumb, including at minimum width.
    let unity = x + 91 + (width - 281) * 100 / i32::from(MAX_GAIN);
    f.tile(unity, y + 22, 1, 5, CYAN);
    f.text(unity - 28, y + 27, 56, 15, "100%", 11, DIM).align = 1;
    for (offset, symbol, suffix, enabled) in [
        (width - 160, "调低", "dec", level > 0),
        (width - 57, "调高", "inc", level < MAX_GAIN),
    ] {
        let id = if enabled {
            format!("{action}:{suffix}")
        } else {
            String::new()
        };
        let t = f.btn(
            x + offset,
            y + 1,
            40,
            28,
            symbol,
            id,
            if enabled { KEY } else { ROW },
        );
        if !enabled {
            t.ink = col(DIM);
        }
    }
    let percent = f.text(x + width - 120, y, 63, 30, format!("{level}%"), 14, CYAN);
    percent.align = 1;
    percent.bold = true;
}

impl Desk {
    pub(super) fn rumble_panel(&self, f: &mut Frame, u: &Studio) {
        let cfg = crate::rumble::settings();
        let left = ((f.w + 189 - 1160) / 2).max(209);
        let width = (f.w - left - 20).min(1160);
        let half = (width - 12) / 2;
        let right = left + half + 12;
        f.text(left, 51, 260, 32, "手柄检测", 20, WHITE).bold = true;
        let result = crate::rumble::status();
        if matches!(
            result.as_str(),
            "虚拟反馈已返回，已写入实体手柄，请确认振感"
                | "振动已写入实体手柄"
                | "已发送实体手柄测试振动，请确认振感"
        ) {
            f.text(left + width - 480, 54, 134, 28, "感觉到振动了吗？", 12, INK)
                .align = 2;
            f.btn(left + width - 338, 54, 54, 28, "有", "rumb:felt", KEY);
            f.btn(left + width - 278, 54, 68, 28, "没有", "rumb:missed", KEY);
        }
        f.btn(
            left + width - 196,
            51,
            196,
            32,
            if u.get_game_mode() {
                "测试实体手柄"
            } else {
                "测试虚拟手柄回传"
            },
            "rumb:test",
            BLUE,
        );
        f.text(left, 85, width, 21, result, 12, CYAN);
        f.boxy(left, 112, half, 148, SURF);
        f.boxy(right, 112, half, 148, SURF);
        f.text(left + 14, 117, 150, 26, "振动来源", 14, WHITE).bold = true;
        f.text(left + half - 174, 117, 160, 26, "更改自动保存", 12, DIM)
            .align = 2;
        for (i, (name, detail, id, on)) in [
            (
                "游戏振动",
                if u.get_game_mode() {
                    "游戏模式由游戏控制"
                } else {
                    "将虚拟手柄振动传给实体手柄"
                },
                "rumb:game",
                cfg.game,
            ),
            ("切换操作集", "切换时振动提示", "rumb:sets", cfg.sets),
            (
                "按键反馈",
                "按下已映射的按键时振动",
                "rumb:buttons",
                cfg.buttons,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 145 + i as i32 * 37;
            f.tile(left + 1, y, half - 2, 36, SURF).action = id.into();
            f.tile(left + 14, y, half - 28, 1, EDGE);
            f.text(left + 14, y, 99, 36, name, 14, WHITE).bold = true;
            f.text(left + 115, y, half - 181, 36, detail, 13, DIM);
            f.toggle(left + half - 54, y + 8, on, id);
        }
        f.text(right + 14, 117, 110, 26, "马达强度", 14, WHITE).bold = true;
        f.text(
            right + 124,
            117,
            half - 264,
            26,
            "0% 关闭 · 最高 800%",
            12,
            DIM,
        );
        f.btn(
            right + half - 130,
            117,
            116,
            26,
            "恢复到 100%",
            "rumb:reset",
            KEY,
        );
        motor(f, right, 151, half, "左马达", "left", cfg.left);
        motor(f, right, 204, half, "右马达", "right", cfg.right);
        let bw = (half - 12) / 3;
        for (i, (name, id)) in [
            ("左马达测试", "rumb:brand_xbox"),
            ("右马达测试", "rumb:brand_ps"),
            ("双马达测试", "rumb:brand_ns"),
        ]
        .into_iter()
        .enumerate()
        {
            f.btn(right + i as i32 * (bw + 6), 269, bw, 30, name, id, KEY);
        }
        let relay = if u.get_game_mode() {
            "Steam 游戏模式 · 由 Steam 和游戏直接控制原生振动"
        } else if !cfg.game {
            "全局模式 · 游戏振动回传已关闭"
        } else if !u.get_running() || u.get_paused() || u.get_stopping() {
            "全局模式 · 请恢复输出后测试振动"
        } else if u.get_output_stage() != 4 || u.get_virtual_model() == 0 {
            "全局模式 · 请等待虚拟手柄连接后测试振动"
        } else if u.get_virtual_model() != super::selected_output(u) {
            "全局模式 · 当前虚拟手柄与所选目标不同，请核对左下角的型号"
        } else if !u.get_virtual_readback() {
            "全局模式 · 引擎已识别虚拟手柄，暂未读到设备报告"
        } else {
            "全局模式 · 虚拟手柄已连接，游戏需支持振动"
        };

        f.text(left, 269, half, 30, relay, 13, CYAN);
        let sample = crate::detection::read(u.get_virtual_model());
        let start = f.v.len();
        Self::travel(f, u, sample);
        self.travel_range.set(Some((start, f.v.len() - start, f.w, f.h)));
        self.travel_reading.set(Some(sample));
    }

    // Called after the existing 16 ms pad poll. Keep the shell, vibration
    // controls and their active pointer delegates out of the fast path.
    pub(crate) fn refresh_travel(&mut self, u: &Studio) {
        let Some((start, count, w, h)) = self.travel_range.get() else { return };
        if (w, h) != (u.get_frame_w().max(1120), u.get_frame_h().max(720)) { return; }
        let sample = crate::detection::read(u.get_virtual_model());
        if self.travel_reading.get() == Some(sample) { return; }
        let mut f = Frame { w, h, v: std::mem::take(&mut self.travel_tiles) };
        Self::travel(&mut f, u, sample);
        if f.v.len() == count {
            super::Theme::current(u).finish(&mut f.v);
            self.tiles.patch(start, &mut f.v);
            self.travel_reading.set(Some(sample));
        } else {
            self.last.clear();
        }
        f.v.clear();
        self.travel_tiles = f.v;
    }

    fn travel(f: &mut Frame, u: &Studio, sample: crate::detection::Reading) {
        let left = ((f.w + 189 - 1160) / 2).max(209);
        let width = (f.w - left - 20).min(1160);
        let half = (width - 12) / 2;
        let right = left + half + 12;
        let extra = (f.h - 720).clamp(0, 180);
        let bottom = 525 + extra;
        let online = u.get_physical_count() > 0;
        f.text(left, 309, 180, 29, "实体手柄行程", 16, WHITE).bold = true;
        f.text(
            left + 180,
            309,
            width - 180,
            29,
            if online {
                u.get_physical_model().to_string()
            } else {
                "等待连接".into()
            },
            13,
            DIM,
        )
        .align = 2;
        for i in 0..2 {
            let x = if i == 0 { left } else { right };
            let value = sample.triggers[i];
            let accent = if i == 0 { CYAN } else { 0x74cbea };
            f.boxy(x, 344, half, bottom - 344, SURF);
            f.text(
                x + 16,
                351,
                130,
                26,
                if i == 0 {
                    "LT  左扳机"
                } else {
                    "RT  右扳机"
                },
                14,
                WHITE,
            )
            .bold = true;
            f.text(
                x + 148,
                351,
                half - 164,
                26,
                if online {
                    format!("{value} / 255     {:.1}%", value as f32 * 100. / 255.)
                } else {
                    "—".into()
                },
                14,
                accent,
            )
            .align = 2;
            let span = half - 32;
            f.tile(x + 16, 382, span, 9, KEY).radius = 4;
            let fill = span * i32::from(value) / 255;
            f.tile(x + 16, 382, fill, 9, if fill > 0 { accent } else { KEY }).radius = 4;
            for j in 1..4 {
                f.tile(x + 16 + span * j / 4, 382, 1, 9, SURF);
            }
            let radius = ((bottom - 405) / 2 - 6).min(101);
            let cx = x + half / 4;
            let cy = (bottom + 399) / 2;
            let [a, b] = [sample.axes[2 * i], sample.axes[2 * i + 1]];
            let normalized = |v: i16| v as f32 / if v < 0 { 32768. } else { 32767. };
            let (dx, dy) = (normalized(a), normalized(b));
            let len = dx.hypot(dy);
            for (r, color) in [(radius, 0x14171c), (radius / 2, 0x1d2026)] {
                let ring = f.boxy(cx - r, cy - r, r * 2, r * 2, color);
                ring.radius = r;
                ring.edge = col(0x464a51);
            }
            f.tile(cx - radius, cy, radius * 2, 1, 0x464a51);
            f.tile(cx, cy - radius, 1, radius * 2, 0x464a51);
            let scale = radius as f32 / len.max(1.);
            let px = cx + (dx * scale).round() as i32;
            let py = cy + (dy * scale).round() as i32;
            if online {
                f.tile(px - 6, py - 6, 12, 12, accent).radius = 6;
            }
            let tx = x + half / 2;
            let tw = half / 2 - 16;
            f.text(
                tx,
                cy - 49,
                tw,
                26,
                if i == 0 {
                    "LS  左摇杆"
                } else {
                    "RS  右摇杆"
                },
                14,
                WHITE,
            )
            .bold = true;
            f.text(
                tx,
                cy - 49,
                tw,
                26,
                if online {
                    format!("{:.1}%", 100. * len.min(1.))
                } else {
                    "—".into()
                },
                15,
                accent,
            )
            .align = 2;
            for (offset, label, v) in [(-15, "X", a), (15, "Y", b)] {
                f.text(tx, cy + offset, 30, 26, label, 13, DIM);
                f.text(
                    tx + 30,
                    cy + offset,
                    tw - 30,
                    26,
                    if online {
                        format!("{v:+}     {:+.1}%", normalized(v) * 100.)
                    } else {
                        "—".into()
                    },
                    14,
                    INK,
                )
                .align = 2;
            }
        }
        f.text(left, bottom + 10, 155, 28, "回报率", 16, WHITE).bold = true;
        f.text(
            left + 155,
            bottom + 10,
            width - 155,
            28,
            "每秒报告数 · 虚拟输出随映射变化，非 USB 轮询频率",
            12,
            DIM,
        )
        .align = 2;
        let bridge = crate::hid::mapped::source_bridge();
        let w = if bridge { (width - 24) / 3 } else { (width - 12) / 2 };
        for (i, (name, detail)) in [
            ("真实手柄", "接收输入报告"),
            ("中转手柄", "写入中转通道"),
            ("虚拟手柄", "提交输出报告"),
        ].into_iter().enumerate() {
            if !bridge && i == 1 { continue; }
            let column = if !bridge && i == 2 { 1 } else { i };
            let x = left + column as i32 * (w + 12);
            let y = bottom + 44;
            f.boxy(x, y, w, 76, SURF);
            f.text(x + 15, y + 9, 125, 26, name, 14, WHITE).bold = true;
            f.text(x + 15, y + 37, 139, 24, detail, 12, DIM);
            let connected = match i {
                0 => online,
                1 => bridge,
                _ => u.get_virtual_model() > 0,
            };
            let hz = sample.rates[i].filter(|_| connected);
            f.text(
                x + 139,
                y + 3,
                w - 154,
                40,
                hz.map_or_else(|| "—".to_string(), |n| format!("{n} Hz")),
                20,
                if hz.is_some() { CYAN } else { DIM },
            )
            .align = 2;
            let peak = sample.peaks[i].filter(|_| connected);
            let edge = x + w - 15;
            f.text(edge - 150, y + 40, 80, 22, "近 5 秒峰值", 12, DIM).align = 2;
            f.text(edge - 70, y + 40, 70, 22,
                peak.map_or_else(|| "—".into(), |n| format!("{n} Hz")), 12, DIM).align = 2;
        }
        f.text(
            left,
            bottom + 125,
            width,
            22,
            "摇杆原始轴值 · 上负下正    /    — 表示未连接、暂无报告或当前通道不提供计数",
            12,
            DIM,
        );
    }

    pub(super) fn rumble_action(&mut self, u: &Studio, k: &str, v: &str) -> Result<(), String> {
        if k != "rumb" {
            return Ok(());
        }
        let mut cfg = crate::rumble::settings();
        match v.split_once(':').unwrap_or((v, "")) {
            ("game", "") => cfg.game = !cfg.game,
            ("sets", "") => cfg.sets = !cfg.sets,
            ("buttons", "") => cfg.buttons = !cfg.buttons,
            ("left", pos) => cfg.left = intensity(cfg.left, pos)?,
            ("right", pos) => cfg.right = intensity(cfg.right, pos)?,
            ("reset", "") => {
                cfg.left = 100;
                cfg.right = 100;
            }
            ("felt", "") => {
                u.set_status("已确认本次振感。可分别测试左右马达。".into());
                return Ok(());
            }
            ("missed", "") => {
                u.set_status(
                    "请检查马达强度，再分别测试左右马达。若仍无振感，请只连接一只手柄并重新检测。"
                        .into(),
                );
                return Ok(());
            }
            ("test", "") => {
                crate::rumble::test(u, 0);
                return Ok(());
            }
            ("brand_xbox", "") => {
                crate::rumble::test(u, 1);
                return Ok(());
            }
            ("brand_ps", "") => {
                crate::rumble::test(u, 2);
                return Ok(());
            }
            ("brand_ns", "") => {
                crate::rumble::test(u, 3);
                return Ok(());
            }
            _ => return Ok(()),
        }
        crate::rumble::save(cfg)?;
        u.set_status("已保存手柄振动设置".into());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_GAIN, POSITION_STEP, intensity};

    #[test]
    fn slider_rounds_to_nearest_percent_and_steps_stay_in_range() {
        for step in 0..=MAX_GAIN {
            let position = (u32::from(step) * POSITION_STEP).to_string();
            assert_eq!(intensity(0, &position).unwrap(), step);
        }
        assert_eq!(intensity(0, "12562").unwrap(), 100);
        assert_eq!(intensity(0, "12563").unwrap(), 101);
        assert_eq!(intensity(0, "dec").unwrap(), 0);
        assert_eq!(intensity(800, "inc").unwrap(), 800);
        assert!(intensity(0, "100001").is_err());
        assert!(intensity(100, "-1").is_err());
    }
}

use super::{BLUE, CYAN, DIM, Desk, Frame, INK, KEY, ROW, Studio, WHITE, col};

// Slint sliders send a normalized position once on release.
fn intensity(current: u8, value: &str) -> Result<u8, String> {
    match value {
        "inc" => Ok(current.saturating_add(1).min(200)),
        "dec" => Ok(current.saturating_sub(1)),
        _ => value
            .parse::<u32>()
            .ok()
            .filter(|&v| v <= 100_000)
            .map(|v| ((v + 250) / 500) as u8)
            .ok_or_else(|| "振动强度应在 0% 到 200% 之间".to_owned()),
    }
}

fn motor(f: &mut Frame, x: i32, y: i32, label: &str, channel: &str, level: u8) {
    f.text(x + 14, y, 76, 30, label, 14, INK);
    let action = format!("rumb:{channel}");
    let slider = f.tile(x + 94, y + 1, 330, 28, 0);
    slider.kind = 14;
    slider.seq = i32::from(level) * 500;
    slider.action = action.clone().into();
    for (offset, symbol, suffix, enabled) in
        [(433, "−", "dec", level > 0), (516, "+", "inc", level < 200)]
    {
        let id = if enabled {
            format!("{action}:{suffix}")
        } else {
            String::new()
        };
        let t = f.btn(
            x + offset,
            y + 1,
            28,
            28,
            symbol,
            id,
            if enabled { KEY } else { ROW },
        );
        if !enabled {
            t.ink = col(DIM);
        }
    }
    let percent = f.text(x + 461, y, 55, 30, format!("{level}%"), 14, CYAN);
    percent.align = 1;
    percent.bold = true;
}

impl Desk {
    pub(super) fn rumble_panel(&self, f: &mut Frame, u: &Studio) {
        let cfg = crate::rumble::settings();
        let (x, y) = f.dialog(600, 486, "手柄振动");
        let left = x + 20;
        f.text(left, y + 42, 560, 22, crate::rumble::status(), 13, CYAN);
        let game_detail = if u.get_game_mode() {
            "仅全局模式生效。当前振动由游戏自行控制"
        } else {
            "在全局模式下，将虚拟手柄的振动传给实体手柄"
        };
        for (offset, title, detail, id, enabled) in [
            (76, "游戏振动", game_detail, "rumb:game", cfg.game),
            (
                132,
                "切换操作集",
                "切换操作集时，Studio 在本地振动提示",
                "rumb:sets",
                cfg.sets,
            ),
            (
                188,
                "按键反馈",
                "按下已映射的手柄按键时振动",
                "rumb:buttons",
                cfg.buttons,
            ),
        ] {
            let top = y + offset;
            f.boxy(left, top, 560, 50, ROW).action = id.into();
            f.text(left + 14, top, 112, 50, title, 14, WHITE).bold = true;
            f.text(left + 126, top, 366, 50, detail, 13, DIM);
            f.toggle(left + 504, top + 15, enabled, id);
        }

        f.text(left, y + 252, 190, 28, "马达强度", 15, WHITE).bold = true;
        f.btn(
            left + 444,
            y + 252,
            116,
            28,
            "恢复到 100%",
            "rumb:reset",
            KEY,
        );
        f.boxy(left, y + 288, 560, 102, ROW);
        motor(f, left, y + 300, "左马达", "left", cfg.left);
        motor(f, left, y + 346, "右马达", "right", cfg.right);
        f.text(
            left,
            y + 394,
            560,
            23,
            "调节提示振动与全局模式回传强度。游戏原生振动由游戏和 Steam 控制。",
            12,
            DIM,
        );
        f.btn(left, y + 434, 110, 34, "测试振动", "rumb:test", KEY);
        f.text(left + 125, y + 434, 310, 34, "更改自动保存", 12, DIM);
        f.btn(left + 450, y + 434, 110, 34, "完成", "dismiss", BLUE);
    }

    pub(super) fn rumble_action(&mut self, u: &Studio, k: &str, v: &str) -> Result<(), String> {
        if k != "rumb" {
            return Ok(());
        }
        self.popup = "rumble".into();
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
            ("test", "") => {
                crate::rumble::test();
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
    use super::intensity;

    #[test]
    fn slider_rounds_to_nearest_percent_and_steps_stay_in_range() {
        for step in 0..=200u8 {
            let position = (u32::from(step) * 500).to_string();
            assert_eq!(intensity(0, &position).unwrap(), step);
        }
        assert_eq!(intensity(0, "50249").unwrap(), 100);
        assert_eq!(intensity(0, "50250").unwrap(), 101);
        assert_eq!(intensity(0, "dec").unwrap(), 0);
        assert_eq!(intensity(200, "inc").unwrap(), 200);
        assert!(intensity(0, "100001").is_err());
        assert!(intensity(100, "-1").is_err());
    }
}

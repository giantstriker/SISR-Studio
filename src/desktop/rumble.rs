use crate::rumble::MAX_GAIN;
use super::{BLUE, CYAN, DIM, Desk, EDGE, Frame, INK, KEY, ROW, SURF, Studio, WHITE, col};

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
    let slider = f.tile(x + 122, y + 1, width - 283, 28, 0);
    slider.kind = 14;
    slider.seq = i32::from(level) * POSITION_STEP as i32;
    slider.action = action.clone().into();
    // Use the same track inset as the Slint thumb, including at minimum width.
    let unity = x + 131 + (width - 301) * 100 / i32::from(MAX_GAIN);
    f.tile(unity, y + 22, 1, 5, CYAN);
    f.text(unity - 28, y + 27, 56, 15, "100%", 11, DIM).align = 1;
    for (offset, symbol, suffix, enabled) in [
        (width - 136, "−", "dec", level > 0),
        (width - 45, "+", "inc", level < MAX_GAIN),
    ] {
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
    let percent = f.text(x + width - 108, y, 63, 30, format!("{level}%"), 14, CYAN);
    percent.align = 1;
    percent.bold = true;
}

impl Desk {
    pub(super) fn rumble_panel(&self, f: &mut Frame, u: &Studio) {
        let cfg = crate::rumble::settings();
        let left = ((f.w + 189 - 960) / 2).max(209);
        let width = (f.w - left - 20).min(960);
        f.text(left, 58, 370, 30, "手柄振动", 20, WHITE).bold = true;
        let result = crate::rumble::status();
        f.text(left, 87, width - 210, 22, &result, 12, CYAN);
        if matches!(result.as_str(), "虚拟反馈已返回，已写入实体手柄，请确认振感" | "振动已写入实体手柄"
            | "已发送实体手柄测试振动，请确认振感") {
            f.text(left + width - 480, 54, 134, 28, "感觉到振动了吗？", 12, INK).align = 2;
            f.btn(left + width - 338, 54, 54, 28, "有", "rumb:felt", KEY);
            f.btn(left + width - 278, 54, 68, 28, "没有", "rumb:missed", KEY);
        }
        f.btn(
            left + width - 196,
            66,
            196,
            34,
            if u.get_game_mode() { "测试实体手柄" } else { "测试虚拟手柄回传" },
            "rumb:test",
            BLUE,
        );
        f.tile(189, 119, f.w - 189, 1, EDGE);
        f.text(left, 130, 170, 25, "振动来源", 11, DIM).bold = true;
        f.text(left + width - 188, 130, 188, 25, "更改自动保存", 12, DIM)
            .align = 2;
        let game_detail = if u.get_game_mode() {
            "仅全局模式生效。当前振动由游戏自行控制"
        } else {
            "在全局模式下，将虚拟手柄的振动传给实体手柄"
        };
        for (top, title, detail, id, enabled) in [
            (160, "游戏振动", game_detail, "rumb:game", cfg.game),
            (
                224,
                "切换操作集",
                "切换操作集时，Studio 在本地振动提示",
                "rumb:sets",
                cfg.sets,
            ),
            (
                288,
                "按键反馈",
                "按下已映射的手柄按键时振动",
                "rumb:buttons",
                cfg.buttons,
            ),
        ] {
            f.boxy(left, top, width, 56, SURF).action = id.into();
            f.text(left + 17, top, 105, 56, title, 14, WHITE).bold = true;
            f.text(left + 131, top, width - 211, 56, detail, 13, DIM);
            f.toggle(left + width - 57, top + 18, enabled, id);
        }

        f.text(left, 364, 190, 28, "马达强度", 11, DIM).bold = true;
        f.btn(
            left + width - 116,
            364,
            116,
            28,
            "恢复到 100%",
            "rumb:reset",
            KEY,
        );
        f.boxy(left, 402, width, 114, SURF);
        f.tile(left + 17, 459, width - 34, 1, EDGE);
        motor(f, left, 415, width, "左马达", "left", cfg.left);
        motor(f, left, 473, width, "右马达", "right", cfg.right);
        f.text(
            left,
            528,
            width,
            23,
            "调节提示振动与全局模式回传强度。游戏原生振动由游戏和 Steam 控制。",
            12,
            DIM,
        );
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
        f.text(left, 590, width, 28, relay, 13, CYAN);
        let test_detail = if u.get_game_mode() {
            "游戏模式仅测试实体手柄。游戏中的振动由游戏或 Steam 控制。"
        } else {
            "从当前虚拟手柄发起测试。写入成功后，请手动确认实体手柄是否振动。"
        };
        f.text(left, 620, width, 24, test_detail, 12, DIM);
        let bw = (width - 24) / 3;
        for (i, (label, act)) in [
            ("左马达测试", "rumb:brand_xbox"),
            ("右马达测试", "rumb:brand_ps"),
            ("双马达测试", "rumb:brand_ns"),
        ]
        .iter()
        .enumerate()
        {
            f.btn(left + i as i32 * (bw + 12), 652, bw, 32, *label, *act, KEY);
        }
        f.text(
            left,
            551,
            width,
            23,
            "0% 关闭该马达，100% 为原始强度，最高可调至 800%。实际强度受手柄限制。",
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
                u.set_status("请检查马达强度，再分别测试左右马达。若仍无振感，请只连接一只手柄并重新检测。".into());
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
    use super::{intensity, MAX_GAIN, POSITION_STEP};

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

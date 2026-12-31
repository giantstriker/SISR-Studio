//! Steam's gyro picker uses k_eGamepadButtonBitMask bit positions, not
//! SDL button indices. Store setting 157 as an exact signed 64-bit decimal.
use super::*;
use crate::advanced::GYRO_MASK;

const BEHAVIORS: [&str; 3] = ["按住时关闭", "按住时开启", "按下切换"];
pub(super) const HEIGHT: i32 = 204;
type Choice = (u8, String);

#[derive(Clone, Copy)]
pub(super) struct Source {
    live: Option<crate::controller::Controller>,
    preview: i32,
}

pub(super) fn source(u: &Studio) -> Source {
    Source { live: input_controller(u), preview: output_mode(u) }
}

pub(super) fn choices(profile: &Profile, source: Source) -> Vec<Choice> {
    use crate::controller::Controller;
    // The VDF's root can describe an Xbox output even when the gyro trigger
    // is the real PS touchpad. Read and edit the exact same visible mask.
    let controller = match source.live {
        Some(Controller::Edge) => "controller_ps5_edge".to_owned(),
        Some(model) => model.steam_type().to_owned(),
        None => profile.controller.to_ascii_lowercase(),
    };
    let deck = controller.contains("neptune") || controller.contains("steamdeck");
    let dualsense = controller.contains("ps5") || controller.contains("dualsense");
    let edge = controller.contains("edge");
    let elite = controller.contains("elite");
    let mode = if dualsense || controller.contains("ps4") {
        1
    } else if controller.contains("switch") {
        2
    } else if deck || controller.contains("xbox") {
        0
    } else {
        source.preview.clamp(0, 2)
    };
    let mut choices = Vec::new();
    let mut add = |bit: u8, title: &str| choices.push((bit, title.into()));
    for (bit, index) in [
        (7, 0),
        (5, 1),
        (6, 2),
        (4, 3),
        (12, 4),
        (14, 6),
        (3, 9),
        (2, 10),
    ] {
        add(bit, glyph(mode, index));
    }
    for (bit, index) in [(1, 15), (0, 16)] {
        if mode != 2 {
            add(bit + 24, &format!("{} 轻按", glyph(mode, index)));
            add(bit, &format!("{} 全按", glyph(mode, index)));
        } else {
            add(bit, glyph(mode, index));
        }
    }
    for (bit, title) in [
        (8, "十字上"),
        (11, "十字下"),
        (10, "十字左"),
        (9, "十字右"),
        (22, "L3"),
        (26, "R3"),
        (30, "左杆偏转"),
        (31, "右杆偏转"),
    ] {
        add(bit, title);
    }
    if mode == 1 || deck {
        for (bit, title) in [
            (19, "左板触摸"),
            (20, "右板触摸"),
            (17, "左板按下"),
            (18, "右板按下"),
        ] {
            add(bit, title);
        }
    }
    if mode == 1 {
        add(27, "中板触摸");
        add(28, "中板按下");
    }
    if mode == 2 || dualsense {
        add(29, if mode == 2 { "截屏" } else { "静音" });
    }
    if deck || edge || elite {
        add(15, "左下背键");
        add(16, "右下背键");
        add(41, "左上背键");
        add(42, "右上背键");
    }
    if deck {
        add(46, "左杆触摸");
        add(47, "右杆触摸");
    }
    choices
}

// Legacy gyro_button is an enum, including a few multi-button presets.
// Decode on read, and migrate only after a deliberate change.
pub(super) fn legacy(value: &str) -> Result<i64, String> {
    const BIT: [u8; 34] = [
        0, 20, 19, 18, 17, 2, 3, 16, 15, 0, 1, 24, 25, 7, 5, 6, 4, 22, 26, 29, 27, 46, 47, 0, 42,
        41, 12, 14, 8, 11, 10, 9, 30, 31,
    ];
    let mask = match value.parse::<usize>() {
        Ok(0) => 0,
        Ok(23) => (1_i64 << 47) | (1 << 20),
        Ok(n @ 1..=33) => 1_i64 << BIT[n],
        Ok(34) => (1_i64 << 30) | (1_i64 << 46),
        Ok(35) => (1_i64 << 31) | (1_i64 << 47),
        Ok(36) => (1_i64 << 30) | (1_i64 << 46) | (1 << 19),
        Ok(37) => (1_i64 << 31) | (1_i64 << 47) | (1 << 20),
        _ => return Err("无法识别旧版陀螺仪启动键，请在陀螺仪设置中检查".into()),
    };
    Ok(mask)
}

pub(super) fn current(p: &Profile, set: usize) -> Result<i64, String> {
    if let Some(mask) = p.read_setting(set, 0, "gyro", GYRO_MASK) {
        mask.parse::<i64>()
            .map_err(|_| "陀螺仪启动键数据无效，已保留原配置".into())
    } else {
        legacy(
            &p.read_setting(set, 0, "gyro", "gyro_button")
                .unwrap_or_else(|| "0".into()),
        )
    }
}

fn visible(choices: &[Choice]) -> i64 {
    choices.iter().fold(0, |m, (bit, _)| m | (1_i64 << *bit))
}

pub(super) fn edit(p: &Profile, set: usize, source: Source, command: &str) -> Result<Profile, String> {
    let mask = current(p, set)?;
    let options = choices(p, source);
    let bits = visible(&options);
    // Never discard unsupported bits when switching between controller types.
    let next = match command {
        "all" => mask | bits,
        "clear" => mask & !bits,
        _ => {
            let bit = command
                .parse::<u8>()
                .ok()
                .filter(|n| options.iter().any(|(b, _)| b == n))
                .ok_or("该手柄不支持此启动键")?;
            mask ^ (1_i64 << bit)
        }
    };
    p.write_setting(set, 0, "gyro", GYRO_MASK, &next.to_string())
}

pub(super) fn draw_behavior(f: &mut Frame, p: &Profile, set: usize, x: i32, y: i32, w: i32) {
    // Steam hides behavior when the gyro mask is empty. Avoid guessing
    // controller defaults when no explicit behavior is present in the VDF.
    if !current(p, set).is_ok_and(|mask| mask != 0) {
        f.text(
            x,
            y,
            w,
            27,
            "选择启动键后，可设置按住开启、按住关闭或按下切换",
            12,
            DIM,
        )
        .align = 1;
        return;
    }
    let selected = p
        .read_setting(set, 0, "gyro", "gyro_button_invert")
        .and_then(|v| v.parse::<usize>().ok());
    let stride = (w + 5) / 3;
    for (index, label) in BEHAVIORS.iter().enumerate() {
        f.btn(
            x + index as i32 * stride,
            y,
            stride - 5,
            27,
            label,
            format!("gyrobehavior:{index}"),
            if selected == Some(index) { BLUE } else { KEY },
        )
        .font = 12;
    }
}

pub(super) fn draw(f: &mut Frame, p: &Profile, set: usize, source: Source, x: i32, y: i32, w: i32) {
    f.boxy(x, y, w, HEIGHT, ROW);
    let mask = match current(p, set) {
        Ok(m) => m,
        Err(message) => {
            f.text(x + 9, y + 8, w - 18, 24, message, 12, 0xffbc36);
            return;
        }
    };
    let options = choices(p, source);
    let bits = visible(&options);
    let count = (mask & bits).count_ones();
    let other = (mask & !bits).count_ones();
    let suffix = if other > 0 {
        format!(" · 另保留 {other} 项")
    } else {
        String::new()
    };
    f.text(
        x + 9,
        y + 5,
        w - 135,
        24,
        format!("陀螺仪启动键 · 已选 {count}{suffix}"),
        12,
        CYAN,
    )
    .bold = true;
    for (i, (label, action)) in [("全选", "gyrokey:all"), ("清空", "gyrokey:clear")]
        .iter()
        .enumerate()
    {
        f.btn(
            x + w - 112 + 53 * i as i32,
            y + 5,
            49,
            24,
            label,
            action,
            KEY,
        )
        .font = 12;
    }
    let cols = if options.len() > 30 { 6 } else { 5 };
    let rows = (options.len() as i32 + cols - 1) / cols;
    let stride = (HEIGHT - 39) / rows;
    for (i, (bit, name)) in options.iter().enumerate() {
        let j = i as i32;
        let col = j % cols;
        let left = col * (w - 12) / cols;
        let right = (col + 1) * (w - 12) / cols;
        let active = mask & (1_i64 << *bit) != 0;
        f.btn(
            x + 8 + left,
            y + 34 + stride * (j / cols),
            right - left - 4,
            stride - 3,
            name,
            format!("gyrokey:{bit}"),
            if active { BLUE } else { KEY },
        )
        .font = 12;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const PS: Source = Source { live: None, preview: 1 };
    #[test]
    fn paused_ds4_on_xbox_preserves_center_click_and_layout() {
        use crate::controller::Controller::*;
        let mut p = fixture("gyro_button 0");
        p.controller = "controller_xbox360".into();
        let active = Source { live: Some(Ds4), preview: 0 };
        let p = edit(&p, 0, active, "28").unwrap();
        let saved = Ds4 as i32;
        let paused = Source { live: editor_pad(None, saved, false), preview: 0 };
        assert_eq!(paused.live.unwrap().family(), 1);
        assert_eq!(choices(&p, active), choices(&p, paused));
        assert_eq!(visible(&choices(&p,paused)) & current(&p,0).unwrap(), 1 << 28);
        assert_eq!(editor_pad(Some(Switch), saved, false), Some(Switch));
        assert_eq!(editor_pad(None, saved, true), None);
        assert_eq!(editor_pad(None, -1, false), None);
        for pad in crate::controller::Controller::ALL {
            assert_eq!(editor_pad(None, pad as i32, false), Some(pad));
        }
    }

    #[test]
    fn a_live_pad_owns_activation_buttons_even_on_a_different_output_vdf() {
        use crate::controller::Controller::*;
        let mut p = fixture("gyro_button 0");
        p.controller = "controller_xbox360".into();
        for (input, touch, capture) in [(Ds4,true,false), (DualSense,true,true),
            (Edge,true,true), (Switch,false,true), (Switch2,false,true), (Xbox,false,false)] {
            let source = Source { live: Some(input), preview: 0 };
            let mask = visible(&choices(&p, source));
            assert_eq!(mask & (1<<27) != 0, touch);
            assert_eq!(mask & (1<<29) != 0, capture);
            assert_eq!(mask & (1<<42) != 0, input == Edge);
            assert_eq!(edit(&p, 0, source, "20").is_ok(), touch);
        }
        let p = edit(&p, 0, Source { live: Some(Ds4), preview: 0 }, "27").unwrap();
        assert_eq!(current(&p,0).unwrap(), 1<<27);
        let p = edit(&p, 0, Source { live: Some(Switch), preview: 1 }, "clear").unwrap();
        assert_eq!(current(&p,0).unwrap(), 1<<27);
    }
    fn fixture(settings: &str) -> Profile {
        Profile::parse(format!(
            r#"controller_mappings {{
            controller_type controller_ps4
            group {{ id 9 mode gyro_to_mouse settings {{ {settings} keep_this 17 }} inputs {{}} }}
            preset {{ id 0 name Default group_source_bindings {{ 9 "gyro active" }} }}
            preset {{ id 1 name Other group_source_bindings {{ 9 "gyro active" }} }}
        }}"#
        ))
        .unwrap()
    }
    #[test]
    fn lt_hold_only_changes_the_active_group_and_survives_physical_export() {
        let p = Profile::parse(r#"controller_mappings {
            controller_type controller_xbox360
            group { id 8 mode gyro_to_mouse inputs {} settings { gyro_ratchet_button_mask 8 } }
            group { id 10 mode gyro_to_mouse inputs {} }
            group { id 14 mode mouse_region inputs {} settings { gyro_ratchet_button_mask 1130352895 } }
            group { id 15 mode gyro_to_mouse inputs {} settings { gyro_ratchet_button_mask 16 } }
            preset { id 0 name Default group_source_bindings {
                8 "gyro inactive" 10 "gyro active" 14 "gyro inactive" 15 "gyro active modeshift"
            } }
        }"#.into()).unwrap();
        let p = edit(&p, 0, PS, "25").unwrap()
            .write_setting(0, 0, "gyro", "gyro_button_invert", "1").unwrap()
            .select_gyro(0, 1).unwrap();
        let mirror = crate::catalog::physical_layout(&p.text, crate::hid::gordon::TYPE).unwrap();
        for text in [&p.text, &mirror] {
            let root = crate::vdf::read(text).unwrap();
            let links = root.get("preset").unwrap().get("group_source_bindings").unwrap();
            assert_eq!(links.text("10"), "gyro active");
            assert_eq!(links.text("8"), "gyro inactive");
            assert_eq!(links.text("15"), "gyro active modeshift");
            for (id, expected) in [("8","8"), ("10","33554432"), ("14","1130352895"), ("15","16")] {
                let group = root.all("group").find(|g| g.text("id") == id).unwrap();
                let settings = group.get("settings").unwrap();
                assert_eq!(settings.text(GYRO_MASK), expected);
                assert_eq!(settings.text("gyro_button_invert"), if id == "10" { "1" } else { "" });
            }
        }
    }
    #[test]
    fn legacy_enum_and_high_bits_round_trip_without_changing_other_sets() {
        let p = fixture("gyro_button 12");
        assert_eq!(current(&p, 0).unwrap(), 1_i64 << 25);
        let p = edit(&p, 0, PS, "2").unwrap();
        let p = edit(&p, 0, PS, "3").unwrap();
        let p = edit(&p, 0, PS, "20").unwrap();
        assert_eq!(current(&p, 0).unwrap(), 34603020);
        assert_eq!(p.read_setting(0, 0, "gyro", "gyro_button"), None);
        assert_eq!(
            p.read_setting(0, 0, "gyro", "keep_this").as_deref(),
            Some("17")
        );
        assert_eq!(
            p.read_setting(1, 0, "gyro", "gyro_button").as_deref(),
            Some("12")
        );
        assert_eq!(p.read_setting(1, 0, "gyro", GYRO_MASK), None);
        assert_eq!(
            legacy("37").unwrap(),
            (1_i64 << 47) | (1_i64 << 31) | (1 << 20)
        );
    }
    #[test]
    fn all_and_clear_keep_unrecognized_bits_and_refuse_invalid_values() {
        let p = fixture(&format!("{GYRO_MASK} {}", 1_i64 << 47));
        let p = edit(&p, 0, PS, "all").unwrap();
        assert_eq!(
            current(&p, 0).unwrap(),
            (1_i64 << 47) | visible(&choices(&p, PS))
        );
        let p = edit(&p, 0, PS, "clear").unwrap();
        assert_eq!(current(&p, 0).unwrap(), 1_i64 << 47);
        let p = edit(&p, 0, PS, "31").unwrap();
        assert_eq!(current(&p, 0).unwrap(), (1_i64 << 47) | (1_i64 << 31));
        assert!(edit(&p, 0, PS, "64").is_err());
        assert!(edit(&fixture("gyro_button 99"), 0, PS, "all").is_err());
        assert!(
            edit(
                &fixture(&format!("{GYRO_MASK} 9223372036854775808")),
                0,
                PS,
                "3"
            )
            .is_err()
        );
    }
}

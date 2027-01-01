//! Steam owns activation, axis transforms, action sets and output. These are
//! starting points for A/B testing, not a sample filter or a second MS engine.
use super::*;

pub(super) const LABELS: [&str; 4] = ["线性对照", "稳瞄", "均衡加速", "快速转身"];

// Deadzone and precision in hundredths of a degree/s, Steam acceleration
// enum, stick exponent in hundredths. Deflection only supports the exponent.
const PRESETS: [(i32, i32, i32, i32); 4] = [
    (0, 0, 0, 100),
    (55, 350, 0, 125),
    (36, 220, 2, 115),
    (25, 150, 3, 105),
];

pub(super) fn supports(mode: &str) -> bool {
    matches!(
        mode,
        "gyro_to_mouse"
            | "gyro_to_camera_angles"
            | "gyro_to_joystick"
            | "gyro_to_joystick_deflection"
    )
}

pub(super) fn direct() -> bool {
    use crate::hid::{mapped, switcher, winusb};
    !crate::motion_ms::enabled()
        && !mapped::source_bridge()
        && !winusb::attached()
        && !switcher::shield_pref_enabled()
        && !switcher::transitioning()
        && !switcher::recovery_pending()
        && switcher::active_shield_mode() == switcher::ShieldMode::None
}

// Build a single undoable change. Node resolves the active group again after
// each write, including when a shared group is made private to this preset.
pub(super) fn apply(p: &Profile, i: usize, zone: &Zone, index: usize) -> Result<Profile> {
    let &(dead, precision, accel, power) = PRESETS.get(index).ok_or("无效的体感预设")?;
    let root = crate::vdf::read(&p.text)?;
    let pre = layout::preset(&root, p, i)?;
    let g = zone.find(&root, pre)?.ok_or("找不到陀螺仪组")?;
    let mode = g.text("mode");
    if !matches!(zone, Zone::Source(s, _) if matches!(s.as_str(), "gyro" | "left_gyro"))
        || !supports(mode)
        || g.all("mode").count() != 1
        || g.all("settings").count() > 1
    {
        return Err("当前组不支持原生体感预设".into());
    }
    let mut values = vec![
        ("gyro_speed_deadzone", dead),
        ("gyro_precision_speed", precision),
    ];
    if mode != "gyro_to_joystick_deflection" {
        values.push(("acceleration", accel));
    }
    if matches!(mode, "gyro_to_joystick" | "gyro_to_joystick_deflection") {
        values.push(("gyro_to_joystick_power_curve", power));
    }
    let settings = zone.node().child("settings");
    let mut next = p.clone();
    for (key, value) in values {
        if let Some(s) = g.get("settings") {
            if s.value.is_some()
                || s.all(key).count() > 1
                || s.get(key).is_some_and(|v| v.value.is_none())
            {
                return Err(format!("参数重复或格式异常 · {key}"));
            }
            if s.text(key) == value.to_string() {
                continue;
            }
        }
        next = settings.child(key).put(&next, i, &value.to_string())?;
    }
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(mode: &str, extra: &str) -> Profile {
        Profile::parse(format!(r#"controller_mappings {{
            controller_type controller_ps4
            group {{ id 9 mode {mode} settings {{ gyro_ratchet_button_mask 2 gyro_button_invert 1 invert_y 1 keep 17 {extra} }} inputs {{}} }}
            group {{ id 10 mode gyro_to_joystick_deflection inputs {{}} }}
            preset {{ id 0 name Default group_source_bindings {{ 9 "gyro active" 10 "gyro active modeshift" }} }}
            preset {{ id 1 name Other group_source_bindings {{ 9 "gyro active" }} }}
        }}"#)).unwrap()
    }

    #[test]
    fn isolated_groups_and_physical_exports() {
        let main = Zone::source("gyro");
        let shift = Zone::Source("gyro".into(), true);
        let p = apply(&fixture("gyro_to_mouse", ""), 0, &main, 2).unwrap();
        let p = apply(&p, 0, &shift, 1).unwrap();
        for kind in [
            "controller_ps4",
            "controller_switch_pro",
            crate::hid::gordon::TYPE,
        ] {
            let text = crate::catalog::physical_layout(&p.text, kind).unwrap();
            let root = crate::vdf::read(&text).unwrap();
            let pre = layout::preset(&root, &p, 0).unwrap();
            let read = |z: &Zone, k: &str| z.node().child("settings").child(k).value(&root, pre);
            for (k, v) in [
                ("gyro_speed_deadzone", "36"),
                ("gyro_precision_speed", "220"),
                ("acceleration", "2"),
                ("gyro_ratchet_button_mask", "2"),
                ("gyro_button_invert", "1"),
                ("invert_y", "1"),
                ("keep", "17"),
            ] {
                assert_eq!(read(&main, k), Some(v));
            }
            assert_eq!(read(&main, "gyro_to_joystick_power_curve"), None);
            assert_eq!(read(&shift, "gyro_speed_deadzone"), Some("55"));
            assert_eq!(read(&shift, "gyro_to_joystick_power_curve"), Some("125"));
            assert_eq!(read(&shift, "acceleration"), None);
            assert_eq!(
                main.node()
                    .child("settings")
                    .child("acceleration")
                    .value(&root, layout::preset(&root, &p, 1).unwrap()),
                None
            );
        }
    }

    #[test]
    fn presets_match_steam_fields_and_reapply_without_changes() {
        let z = Zone::source("gyro");
        for mode in [
            "gyro_to_mouse",
            "gyro_to_camera_angles",
            "gyro_to_joystick",
            "gyro_to_joystick_deflection",
        ] {
            let mut p = fixture(mode, "");
            let fields = catalog::group("gyro", mode);
            for index in 0..LABELS.len() {
                p = apply(&p, 0, &z, index).unwrap();
                assert_eq!(apply(&p, 0, &z, index).unwrap().text, p.text);
                for k in [
                    "gyro_speed_deadzone",
                    "gyro_precision_speed",
                    "acceleration",
                    "gyro_to_joystick_power_curve",
                ] {
                    let raw = p.read_setting(0, 0, "gyro", k);
                    let field = fields.iter().find(|f| f.key == k);
                    assert_eq!(raw.is_some(), field.is_some(), "{mode} {k}");
                    if let (Some(raw), Some(f)) = (raw, field) {
                        assert!((f.lo..=f.hi).contains(&raw.parse::<i32>().unwrap()));
                    }
                }
            }
        }
    }

    #[test]
    fn rejects_ambiguous_and_unsupported_groups() {
        let z = Zone::source("gyro");
        assert!(
            apply(
                &fixture("gyro_to_mouse", "acceleration 1 acceleration 3"),
                0,
                &z,
                1
            )
            .is_err()
        );
        assert!(apply(&fixture("dpad", ""), 0, &z, 1).is_err());
    }
}

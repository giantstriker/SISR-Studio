//! Steam Input modes 23, 24 and 25. Use the same conversions and conditional
//! fields as mode 22 for settings shared by the native groups.
use super::{gyro_fields, motion::*};

pub(super) fn fields(mode: &str) -> Vec<Field> {
    let deflection = mode == "gyro_to_joystick_deflection";
    let joystick = mode == "gyro_to_joystick";
    if !joystick && !deflection && mode != "gyro_to_camera_angles" {
        return Vec::new();
    }

    let mut rows = vec![section("通用"), picker()];
    if deflection {
        rows.extend([
            section("方向"),
            toggle("使用相对滚转", "gyro_to_joystick_deflection_use_gravity_roll", false),
            toggle("使用相对俯仰", "gyro_to_joystick_deflection_use_gravity", false),
        ]);
    }
    if joystick || deflection {
        rows.extend([
            section("摇杆输出"),
            choice("发送至摇杆", "output_joystick", 1, &["左摇杆", "右摇杆"]),
        ]);
        if joystick {
            rows.extend([
                slider(
                    "最低陀螺仪输入速度", "gyro_speed_to_joystick_min", 0, 18000, 0, 10., "°/s",
                    "低于此转速时不推动摇杆。",
                ),
                slider(
                    "最高陀螺仪输入速度", "gyro_speed_to_joystick_max", 0, 18000, 1800, 10., "°/s",
                    "将此值设为游戏内摇杆推到底时视角每秒转过的角度。",
                ),
            ]);
        }
        rows.extend([
            slider(
                "摇杆最小输出值", "gyro_to_joystick_out_min", 0, 1000, 0, 10., "%",
                "设置陀螺仪开始推动摇杆时的输出，可与游戏摇杆死区匹配。",
            ),
            slider(
                "摇杆最大输出值", "gyro_to_joystick_out_max", 0, 1000, 1000, 10., "%",
                "降低上限可以避免触发游戏内的额外偏航加速。",
            ),
        ]);
        let axes = choice("响应轴样式", "acceleration_axis_style", 1, &["轴向", "圆形"]);
        let curve = slider(
            "摇杆输出曲线", "gyro_to_joystick_power_curve", 10, 400, 100, 100., "",
            "1 为线性响应。值越低，摇杆在小幅偏移时的响应越强。",
        );
        rows.extend(if joystick { [axes, curve] } else { [curve, axes] });
        rows.push(toggle("边缘锁定", "gyro_lock_extents", false));
        // Setting 153 has two distinct meanings. Its deflection UI is a toggle.
        if deflection {
            rows.push(toggle("拖动中心点", "gyro_to_joystick_enable_angle_catchup", false));
        } else {
            rows.extend([
                section("角度校准"),
                choice(
                    "角度补齐模式", "gyro_to_joystick_enable_angle_catchup", 0,
                    &["关闭", "仅在陀螺仪激活时补齐", "始终补齐"],
                ),
            ]);
        }
    }

    // Select by VDF key so that changes to headings, copy or order in the mouse
    // editor cannot introduce unrelated settings into any of these modes.
    let mut shared = gyro_fields::fields();
    let mut append = |rows: &mut Vec<Field>, keys: &[&str]| {
        for &key in keys {
            // gyro_roll_scale has two mutually exclusive rows.
            while let Some(i) = shared.iter().position(|f| f.key == key) {
                rows.push(shared.remove(i));
            }
        }
    };

    rows.push(section("陀螺仪灵敏度"));
    if !deflection {
        append(&mut rows, &["gyro_natural_sensitivity"]);
    }
    append(&mut rows, &["invert_y", "invert_x"]);
    if !joystick && !deflection {
        append(&mut rows, &["acceleration", "gyro_vertical_horizontal_ratio"]);
    }
    if joystick || deflection {
        // Steam sets both thresholds to zero for joystick output (unlike mouse).
        rows.extend([
            slider(
                "陀螺仪速度死区", "gyro_speed_deadzone", 0, 100, 0, 100., "°/s",
                "忽略低于此转速的细微晃动，减少手抖和回弹。",
            ),
            slider(
                "陀螺仪精确速度", "gyro_precision_speed", 0, 1500, 0, 100., "°/s",
                "低于此转速时，转动越慢，灵敏度越低，方便微调瞄准。",
            ),
        ]);
    } else {
        append(&mut rows, &["gyro_speed_deadzone", "gyro_precision_speed"]);
    }
    if joystick || deflection {
        append(&mut rows, &["gyro_vertical_horizontal_ratio"]);
    }
    if joystick {
        append(&mut rows, &["acceleration"]);
    }

    if deflection {
        rows.push(section("输出"));
    } else {
        rows.push(section("动量"));
        append(&mut rows, &["trackball", "friction", "friction_vert_scale"]);
        rows.push(section("方向"));
        append(&mut rows, &[
            "gyro_to_2d_conversion_style", "gyro_mouse_sample_angle_offset", "gyro_roll_scale",
        ]);
    }
    rows.push(slider(
        "旋转输出", "rotation_2", -90, 90, 0, 1., "°",
        "旋转陀螺仪转换后的二维输出。",
    ));
    if !deflection {
        rows.push(section("扳机抑制"));
        append(&mut rows, &["mouse_dampening_trigger", "mouse_trigger_clamp_amount"]);
    }
    rows.push(section("触感"));
    append(&mut rows, &[
        "gyro_on_off_haptic_intensity", "gyro_button_haptic_effect",
        "haptic_intensity", "flickstick_haptic_bump_per_angle",
    ]);
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_gyro_modes_have_distinct_controls() {
        let keys = |mode: &str| {
            fields(mode).into_iter().map(|f| f.key).filter(|k| !k.is_empty()).collect::<Vec<_>>()
        };
        let camera = keys("gyro_to_camera_angles");
        let stick = keys("gyro_to_joystick");
        let tilt = keys("gyro_to_joystick_deflection");
        // The common picker accounts for three more native settings per mode.
        assert_eq!(stick.len() + 3, 33);
        assert_eq!(camera.len() + 3, 24);
        for mode in [&camera, &stick, &tilt] {
            assert!(!mode.contains(&"mouse_move_threshold"));
            assert!(!mode.contains(&"flickstick_rotation_sensitivity"));
            assert!(mode.contains(&"gyro_speed_deadzone"));
            assert!(mode.contains(&"gyro_precision_speed"));
        }
        for mode in [&stick, &tilt] {
            assert!(mode.contains(&"output_joystick"));
            assert!(mode.contains(&"gyro_to_joystick_power_curve"));
            assert!(mode.contains(&"gyro_to_joystick_enable_angle_catchup"));
        }
        assert!(!camera.contains(&"output_joystick"));
        assert!(stick.contains(&"gyro_speed_to_joystick_max"));
        assert!(!tilt.contains(&"gyro_speed_to_joystick_max"));
        assert!(tilt.contains(&"gyro_to_joystick_deflection_use_gravity_roll"));
        assert!(!tilt.contains(&"trackball"));
        assert!(!tilt.contains(&"mouse_dampening_trigger"));
        for mode in [&camera, &stick] {
            assert_eq!(mode.iter().filter(|&&k| k == "gyro_roll_scale").count(), 2);
            assert!(mode.contains(&"trackball"));
            assert!(!mode.contains(&"gyro_to_joystick_deflection_use_gravity"));
        }
        assert!(fields("gyro_to_mouse").is_empty());
    }
}

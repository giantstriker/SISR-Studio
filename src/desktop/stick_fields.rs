use super::motion::*;

const STRENGTH: &[&str] = &["关闭", "低", "中", "高"];
const STICKS: &[&str] = &["左摇杆", "右摇杆"];

// Steam stores the axis to omit. Zero leaves Y and one leaves X.
fn axis() -> Field {
    choice("输出轴", "output_axis", 2, &["仅限垂直", "仅限水平", "水平和垂直"])
}

fn rotation() -> Field {
    slider("旋转输出", "rotation_2", -180, 180, 0, 1., "°",
        "旋转输出方向，补偿握持手柄时的偏转。")
}

fn joystick(mouse: bool, pad: bool) -> Vec<Field> {
    let mut rows = vec![section("灵敏度")];
    let sensitivity = slider("鼠标灵敏度", "sensitivity", 10, 10000, 100, 1., "%",
        "控制保持摇杆偏转时的鼠标移动速度。");
    if mouse {
        rows.push(sensitivity);
    } else {
        // Output 2 is also used by Steam's legacy joystick_move mouse layouts.
        rows.push(sensitivity.when("output_joystick", &[2]));
    }
    rows.extend([
        slider("水平比例", "sensitivity_horiz_scale", 0, 100, 100, 1., "%", ""),
        slider("垂直比例", "sensitivity_vert_scale", 0, 100, 100, 1., "%", ""),
        choice("摇杆响应曲线", "curve_exponent", 0,
            &["线性", "陡峭", "缓和", "平缓", "极平缓", "自定义曲线"]),
        slider("自定义响应曲线", "custom_curve_exponent", 25, 375, 200, 1., "", "")
            .when("curve_exponent", &[5]),
        choice("响应轴样式", "acceleration_axis_style", 1, &["按轴", "环形"])
            .when("curve_exponent", &[1, 2, 3, 4, 5]),
        section("输出"),
    ]);
    if !mouse {
        rows.push(choice("输出摇杆", "output_joystick", 1,
            &["左摇杆", "右摇杆", "相对鼠标"]));
        if pad {
            rows.push(toggle("自适应定心", "adaptive_centering", false));
        }
    }
    rows.extend([
        axis(),
        toggle("反转水平轴", "invert_x", false).when("output_axis", &[1, 2]),
        toggle("反转垂直轴", "invert_y", false).when("output_axis", &[0, 2]),
        rotation(),
        section("死区"),
        choice("死区来源", "deadzone_enable_type", if pad { 1 } else { 0 },
            &["无死区", "控制器偏好", "自定义"]),
        slider("内部死区", "deadzone_inner_radius", 0, 32000, 0, 1., "",
            "忽略接近中心的小幅移动。").when("deadzone_enable_type", &[1, 2]),
        slider("外部死区", "deadzone_outer_radius", 0, 32000,
            if pad { 16000 } else { 28000 }, 1., "",
            "输入达到此半径时，输出达到最大值。").when("deadzone_enable_type", &[2]),
        choice("死区形状", "deadzone_shape", 1, &["十字形", "圆形", "方形"])
            .when("deadzone_enable_type", &[2]),
        toggle("显示死区高级选项", "deadzone_adv_settings", false)
            .when("deadzone_enable_type", &[2]),
        slider("防死区", "anti_deadzone", 0, 32767, 0, 1., "",
            "提高起始输出，补偿游戏本身的死区。").when("deadzone_adv_settings", &[1]),
        slider("防死区缓冲", "anti_deadzone_buffer", 0, 32767, 0, 1., "", "")
            .when("deadzone_adv_settings", &[1]),
        section("外环"),
        slider("指令半径", "edge_binding_radius", 1, 32767, 25000, 1., "",
            "摇杆越过该半径时触发外环指令。"),
        toggle("指令反转", "edge_binding_invert", false),
    ]);
    rows
}

fn mouse_output(as_stick: bool, pad: bool) -> Vec<Field> {
    let mut rows = vec![section("灵敏度")];
    if as_stick {
        rows.extend([
            slider("垂直灵敏度比例", "sensitivity_vert_scale", 0, 200, 100, 1., "", ""),
            slider("自定义响应曲线", "custom_curve_exponent", 25, 375, 200, 1., "", ""),
            section("输出"),
            choice("发送至摇杆", "output_joystick", 1, STICKS),
        ]);
    } else {
        rows.extend([
            slider("灵敏度", "sensitivity", 10, 10000, 100, 1., "%", ""),
            slider("垂直灵敏度比例", "sensitivity_vert_scale", 0, 200, 100, 1., "%", ""),
            choice("加速", "acceleration", 0, STRENGTH),
            section("输出"),
        ]);
    }
    rows.extend([
        toggle("反转垂直轴", "invert_y", false),
        toggle("反转水平轴", "invert_x", false),
        rotation(),
        slider("移动临界值", "mouse_move_threshold", 0, 40, 0, 1., "",
            "累积细微移动，在达到临界值后发送。"),
        section("扳机抑制"),
        choice("扳机按下鼠标抑制", "mouse_dampening_trigger", 0,
            &["关闭", "RT 轻扣", "LT 轻扣", "双扳机轻扣", "RT 轻扣/全扣", "LT 轻扣/全扣", "双扳机轻扣/全扣"]),
        slider("扳机抑制量", "mouse_trigger_clamp_amount", 100, 8000, 4000, 1., "",
            "扣动所选扳机时，数值越大，移动越慢。")
            .when("mouse_dampening_trigger", &[1, 2, 3, 4, 5, 6]),
    ]);
    if pad {
        rows.extend([
            section("触控板"),
            toggle("轨迹球模式", "trackball", false),
            choice("轨迹球摩擦", "friction", 1, &["关闭", "低", "中", "高", "无"])
                .when("trackball", &[1]),
            toggle("双击提示音", "doubletap_beep", false),
        ]);
    }
    rows
}

pub(super) fn fields(mode: &str, pad: bool) -> Vec<Field> {
    let mut rows = match mode {
        "joystick_mouse" | "joystick_move" => joystick(mode == "joystick_mouse", pad),
        "mouse_joystick" | "absolute_mouse" => mouse_output(mode == "mouse_joystick", pad),
        _ => return Vec::new(),
    };
    rows.extend([
        section("触感"),
        choice("触感强度", "haptic_intensity", if pad { 2 } else { 0 }, STRENGTH),
    ]);
    rows
}

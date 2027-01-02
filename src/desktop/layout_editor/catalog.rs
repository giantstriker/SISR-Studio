//! Co-locate native key, units, limits and applicability. The compact
//! motion editor remains the source of truth for its conversions. Presets
//! shown here do not materialize defaults in a user's file.
use super::*;
use motion::{choice, slider, toggle};

const HAPTICS: &[&str] = &["关闭", "低", "中", "高"];
const TRIGGER_STYLES: &[&str] = &[
    "简单阈值",
    "快速扳机",
    "腰射 · 短",
    "腰射 · 中",
    "腰射 · 长",
    "腰射 · 独占",
];
const STICK_OR_PAD: &[&str] = &[
    "关闭",
    "左摇杆",
    "右摇杆",
    "中触控板",
    "左触控板",
    "右触控板",
];
const CURVES: &[&str] = &["线性", "陡峭", "缓和", "平缓", "极平缓", "自定义曲线"];

fn integer(label: &'static str, key: &'static str, min: i32, max: i32) -> Field {
    slider(label, key, min, max, min, 1., "", "")
}
fn pct(label: &'static str, key: &'static str) -> Field {
    slider(label, key, 0, 100, 0, 1., "%", "")
}
fn ms(label: &'static str, key: &'static str, min: i32, max: i32) -> Field {
    slider(label, key, min, max, min, 1., "ms", "")
}
fn travel(label: &'static str, key: &'static str) -> Field {
    slider(label, key, 0, 32767, 0, 327.67, "%", "")
}
fn haptics() -> Field {
    choice("触觉反馈强度", "haptic_intensity", 0, HAPTICS)
}
fn burst() -> [Field; 2] {
    [
        toggle("按住连发", "hold_repeats", false),
        ms("连发间隔", "hold_repeat_inverval", 10, 500).when("hold_repeats", &[1]),
    ]
}
fn trigger() -> Vec<Field> {
    let mut out = vec![
        choice(
            "模拟输出",
            "output_trigger",
            0,
            &["关闭", "左扳机", "右扳机"],
        ),
        choice("软拉样式", "adaptive_threshold", 1, TRIGGER_STYLES),
        travel("软拉触发点", "edge_binding_radius"),
        travel("行程起点 (死区)", "deadzone_inner_radius"),
        travel("行程终点 (满按)", "deadzone_outer_radius"),
        choice("响应曲线", "curve_exponent", 0, CURVES),
        slider(
            "自定义响应曲线",
            "custom_curve_exponent",
            25,
            4000,
            1000,
            1000.,
            "×",
            "",
        )
        .when("curve_exponent", &[5]),
        haptics(),
        choice(
            "越过阈值时的触觉",
            "haptic_intensity_override",
            5,
            &["关闭", "低", "中", "高", "", "使用激活器设置"],
        ),
    ];
    out.extend(burst());
    out
}

fn timing(label: &'static str, key: &'static str, activation: &str) -> Field {
    let (lo, hi, _) = advanced::timing_bounds(key, activation.eq_ignore_ascii_case("double_press"));
    ms(label, key, lo, hi)
}

pub(super) fn activator(name: &str) -> Vec<Field> {
    let mut out = vec![
        toggle("指令循环", "cycle", false),
        toggle("切换", "toggle", false),
        toggle("可中断", "interruptable", false),
        toggle("反转输入", advanced::INVERT_INPUT, false),
        timing("开始延迟", "delay_start", name),
        timing("结束延迟", "delay_end", name),
    ];
    match name.to_ascii_lowercase().as_str() {
        "long_press" | "hold_press" => out.push(ms("长按时间", "long_press_time", 100, 3000)),
        "double_press" => out.push(timing("双击间隔", "double_tap_time", name)),
        "chord" => out.push(toggle("反转组合键条件", "edge_binding_invert", false)),
        "soft_press" => out.extend([
            toggle("反转软按条件", "edge_binding_invert", false),
            travel("软按触发点", "activation_threshold"),
            choice("软按样式", "soft_press_sytle", 0, TRIGGER_STYLES),
        ]),
        "analog" => out.extend([
            choice(
                "模拟输出轴",
                "activator_output_axis",
                0,
                &[
                    "左扳机",
                    "右扳机",
                    "左摇杆右",
                    "左摇杆左",
                    "左摇杆上",
                    "左摇杆下",
                    "右摇杆右",
                    "右摇杆左",
                    "右摇杆上",
                    "右摇杆下",
                ],
            ),
            travel("模拟行程起点", "deadzone_inner_radius"),
            travel("模拟行程终点", "deadzone_outer_radius"),
        ]),
        _ => {}
    }
    out.extend([
        toggle("按住连发", "hold_repeats", false),
        timing("连发间隔", "repeat_rate", name).when("hold_repeats", &[1]),
        haptics(),
        choice(
            "同时激活摇杆或触控板",
            "activate_stick_or_trackpad",
            0,
            STICK_OR_PAD,
        ),
    ]);
    out
}

fn menu(mode: &str) -> Vec<Field> {
    let mut out = vec![
        pct("水平位置", "touch_menu_position_x"),
        pct("垂直位置", "touch_menu_position_y"),
        slider("菜单缩放", "touch_menu_scale", 1, 200, 100, 1., "%", ""),
        pct("不透明度", "touch_menu_opacity"),
        toggle("显示标签", "touch_menu_show_labels", false),
        haptics(),
    ];
    if matches!(mode, "hotbar" | "hotbar_menu") {
        // The generic slots 88 and 89 have these meanings only on a
        // hotbar. Never write the same names to a trigger or another menu.
        out.extend([
            toggle("循环滚动", "scroll_wrap", false),
            travel("快捷栏死区", "deadzone"),
            toggle("激活后收起快捷栏", "test_param_0", false),
            toggle("每次打开时回到中心", "test_param_1", false),
            toggle("需要点击", "requires_click", false),
        ]);
    } else {
        out.extend([
            choice(
                "菜单触发方式",
                "touchmenu_button_fire_type",
                0,
                &["按下确认", "松开确认", "触摸松开或结束模式切换", "始终激活"],
            ),
            choice(
                "激活键",
                "activation_button",
                0,
                &[
                    "无",
                    "右板触摸",
                    "左板触摸",
                    "右板按下",
                    "左板按下",
                    "右肩键",
                    "左肩键",
                    "右背键",
                    "左背键",
                    "右扳机全拉",
                    "左扳机全拉",
                    "右扳机软拉",
                    "左扳机软拉",
                    "下方键",
                    "右方键",
                    "左方键",
                    "上方键",
                    "左摇杆按下",
                    "右摇杆按下",
                    "截屏键 / 静音",
                    "中板触摸",
                    "左摇杆触摸",
                    "右摇杆触摸",
                    "右摇杆或右板触摸",
                    "右上背键 / 右功能键",
                    "左上背键 / 左功能键",
                    "返回键",
                    "菜单键",
                    "方向上",
                    "方向下",
                    "方向左",
                    "方向右",
                    "左杆偏转",
                    "右杆偏转",
                    "左杆偏转或触摸",
                    "右杆偏转或触摸",
                    "左杆偏转或左杆与左板触摸",
                    "右杆偏转或右杆与右板触摸",
                ],
            ),
            slider("灵敏度", "sensitivity", 10, 10000, 100, 1., "%", ""),
            travel("内圈死区", "touchmenu_inner_deadzone"),
            travel("外圈死区", "touchmenu_outer_deadzone"),
        ]);
    }
    out
}

// These appear as 0, "none" or absent in Steam templates. There is no
// verified 0..2 editor for them. Keep their original spelling and value.
pub(super) fn preserve_only(key: &str) -> bool {
    matches!(key, "left_trackpad_mode" | "right_trackpad_mode")
}
pub(super) fn group(source: &str, mode: &str) -> Vec<Field> {
    let mut out = grouped(source, mode);
    out.retain(|f| !f.key.is_empty());
    out
}

// Keep the same field definitions in both presentations. The narrow panel
// also uses the original section boundaries to break up long lists.
pub(super) fn grouped(source: &str, mode: &str) -> Vec<Field> {
    let pad = source.ends_with("trackpad");
    let gyro = source.ends_with("gyro");
    let mut out = match mode {
        "trigger" => trigger(),
        "touch_menu" | "radial_menu" | "hotbar" | "hotbar_menu" => menu(mode),
        "gyro_to_mouse" => gyro_fields::fields(),
        "gyro_to_joystick" | "gyro_to_camera_angles" | "gyro_to_joystick_deflection" => {
            gyro_extra::fields(mode)
        }
        "mouse_region" => region_fields::fields(gyro),
        "flickstick" | "flickstick_to_camera_angles" => flick_fields::fields(),
        "joystick_mouse" | "joystick_move" | "absolute_mouse" | "mouse_joystick" => {
            stick_fields::fields(mode, pad)
        }
        "relative_mouse" | "touchpad_to_camera_angles" => {
            stick_fields::fields("absolute_mouse", true)
        }
        "joystick_camera" | "joystick_to_camera_angles" => {
            stick_fields::fields("joystick_move", pad)
        }
        "dpad" | "four_buttons" | "scrollwheel" | "2dscroll" => pad_fields::fields(mode, pad),
        "switches" | "buttons" | "single_button" => vec![haptics()],
        _ => vec![],
    };
    if matches!(mode, "switches" | "buttons" | "four_buttons" | "dpad") {
        out.extend(burst());
    }
    if matches!(mode, "dpad" | "four_buttons") && !out.iter().any(|f| f.key == "requires_click") {
        out.push(toggle("需要点击", "requires_click", false));
    }
    if mode == "joystick_mouse" {
        out.push(choice(
            "输出摇杆",
            "output_joystick",
            2,
            &["左摇杆", "右摇杆", "相对鼠标"],
        ));
    }
    if mode == "relative_mouse" {
        out.extend([
            toggle("自适应定心", "adaptive_centering", false),
            integer("虚拟摇杆帽大小", "virtual_cap_size", 1000, 20000),
        ]);
    }
    if matches!(
        mode,
        "joystick_to_camera_angles" | "touchpad_to_camera_angles"
    ) {
        // The same native field denotes degrees here, not normal mouse gain.
        let (label, unit) = if mode == "joystick_to_camera_angles" {
            ("最大转动速度", "°/s")
        } else {
            ("划过触控板的转动角度", "°")
        };
        if let Some(s) = out.iter_mut().find(|s| s.key == "sensitivity") {
            *s = slider(label, "sensitivity", 1, 10000, 360, 1., unit, "");
        }
        out.push(slider(
            "每圈像素",
            "flickstick_rotation_sensitivity",
            1,
            32000,
            6545,
            1.,
            "px",
            "",
        ));
    }
    if matches!(mode, "joystick_camera" | "joystick_to_camera_angles") {
        out.extend([
            toggle("摇杆平滑", "joystick_smoothing", false),
            choice("滑动时长", "swipe_duration", 0, &["关闭", "短", "中", "长"]),
        ]);
    }
    if source.ends_with("gyro") {
        if matches!(
            mode,
            "dpad"
                | "joystick_move"
                | "joystick_mouse"
                | "joystick_camera"
                | "mouse_joystick"
                | "absolute_mouse"
                | "mouse_region"
                | "2dscroll"
        ) {
            out.extend([
                if mode == "joystick_move" {
                    // Steam stores a 15-bit fraction. Only this behavior
                    // documents the 0–90 degree display interval.
                    slider(
                        "陀螺仪俯仰中性角度",
                        "gyro_neutral",
                        0,
                        32767,
                        16384,
                        32767. / 90.,
                        "°",
                        "",
                    )
                } else {
                    integer("陀螺仪中立点", "gyro_neutral", 0, 32767)
                },
                toggle("边缘锁定", "gyro_lock_extents", false),
                choice(
                    "陀螺仪激活触感强度",
                    "gyro_on_off_haptic_intensity",
                    0,
                    HAPTICS,
                ),
                choice(
                    "陀螺仪激活触感设置",
                    "gyro_button_haptic_effect",
                    3,
                    &["关闭", "启用时", "禁用时", "启用与禁用时"],
                ),
            ]);
        }
    }
    if mode == "scrollwheel" {
        out.push(integer("滚动灵敏度", "scroll_angle", 1, 360));
    }
    if mode == "2dscroll" {
        out.extend([
            slider("滚动灵敏度", "sensitivity", 10, 10000, 100, 1., "%", ""),
            pct("滚动平滑", "mouse_smoothing"),
            slider("旋转输出", "rotation_2", -180, 180, 0, 1., "°", ""),
        ]);
    }
    if matches!(
        mode,
        "joystick_move" | "joystick_camera" | "joystick_to_camera_angles"
    ) {
        out.extend([
            toggle("启用压力输入", "pressurejoystick_enable_pressure", false),
            travel("最小压力", "pressurejoystick_min_pressure")
                .when("pressurejoystick_enable_pressure", &[1]),
            travel("最大压力", "pressurejoystick_max_pressure")
                .when("pressurejoystick_enable_pressure", &[1]),
            integer("虚拟摇杆帽大小", "virtual_cap_size", 1000, 20000),
            integer("虚拟摇杆行程", "virtual_stick_throw", 4000, 28000),
        ]);
    }
    if matches!(
        mode,
        "absolute_mouse" | "relative_mouse" | "touchpad_to_camera_angles" | "mouse_joystick"
    ) {
        out.extend([
            travel("边缘旋转半径", "edge_spin_radius"),
            integer("边缘旋转速度", "edge_spin_velocity", 0, 32767),
            pct("鼠标平滑", "mouse_smoothing"),
        ]);
        if pad {
            out.push(
                integer("垂直摩擦比例", "friction_vert_scale", 0, 200).when("trackball", &[1]),
            );
        }
        if gyro {
            out.push(travel("倾斜灵敏度", "deadzone_outer_radius"));
            if mode == "absolute_mouse" {
                out.push(slider(
                    "陀螺仪角度灵敏度",
                    "gyro_natural_sensitivity",
                    0,
                    3000,
                    250,
                    1.,
                    "%",
                    "",
                ));
            }
        }
        if mode == "mouse_joystick" {
            out.extend([
                travel("水平最小输出", "mousejoystick_deadzone_x"),
                travel("垂直最小输出", "mousejoystick_deadzone_y"),
                integer("小幅移动精度", "mousejoystick_precision", 0, 32767),
            ]);
        }
    }
    if pad {
        out.extend([
            integer("双击最大距离", "doubetap_max_dist", 0, 32767),
            ms("双击最短时间", "doubetap_min_duration", 0, 1000),
            ms("双击最长时间", "doubetap_max_duration", 0, 1000),
        ]);
    }
    if gyro || mode == "touch_menu" {
        out.extend([
            choice(
                "激活键行为",
                "gyro_button_invert",
                0,
                &["按住时关闭", "按住时开启", "按下切换"],
            ),
            choice(
                "多键激活条件",
                "gyro_ratchet_button_requireany_or_all",
                0,
                &["任意一个", "全部按下"],
            ),
        ]);
    }
    if gyro {
        out.push(toggle(
            "使用各手柄偏好",
            "gyro_use_per_controller_preferences",
            false,
        ));
        if matches!(mode, "joystick_camera" | "2dscroll") {
            out.push(choice(
                "陀螺仪轴",
                "gyro_axis",
                0,
                &["偏航", "滚转", "偏航 + 滚转"],
            ));
        }
        if mode == "gyro_to_joystick_deflection" {
            out.extend([
                slider(
                    "开始偏转角度",
                    "gyro_deflection_to_joystick_min",
                    0,
                    180,
                    0,
                    1.,
                    "°",
                    "",
                ),
                slider(
                    "最大偏转角度",
                    "gyro_deflection_to_joystick_max",
                    0,
                    180,
                    0,
                    1.,
                    "°",
                    "",
                ),
                slider(
                    "中立倾角",
                    "gyro_to_joystick_deflection_neutral_angle",
                    -90,
                    90,
                    0,
                    1.,
                    "°",
                    "",
                ),
            ]);
        }
        if matches!(mode, "absolute_mouse" | "mouse_joystick") {
            out.extend([
                choice("陀螺仪轴", "gyro_axis", 0, &["偏航", "滚转", "偏航 + 滚转"]),
                slider(
                    "陀螺仪灵敏度",
                    "gyro_sensitivity_scale",
                    0,
                    10000,
                    100,
                    1.,
                    "%",
                    "",
                ),
                slider(
                    "偏航轴参与量",
                    "gyro_yaw_scale",
                    -10000,
                    10000,
                    10000,
                    100.,
                    "%",
                    "",
                ),
                slider(
                    "滚转轴参与量",
                    "gyro_roll_scale",
                    -10000,
                    10000,
                    10000,
                    100.,
                    "%",
                    "",
                ),
            ]);
        }
    }
    // Some controllers expose this option outside the gyro source.
    // Opening the page never materializes a preference in the VDF.
    if !gyro
        && matches!(
            mode,
            "joystick_move"
                | "joystick_mouse"
                | "joystick_camera"
                | "mouse_joystick"
                | "mouse_region"
        )
    {
        out.push(choice(
            "陀螺仪激活触感（部分设备）",
            "gyro_button_haptic_effect",
            3,
            &["关闭", "启用时", "禁用时", "启用与禁用时"],
        ));
    }
    out
}

// Preserve spellings emitted by other client versions. Do not add these
// aliases to a new layout or claim they are supported by every device.
pub(super) fn existing(name: &str) -> Option<&'static str> {
    Some(match name {
        "doubletap" => "旧版轻点两次",
        "trackpad_trigger_data" => "触控板扳机数据",
        "rumble_type" => "振动类型",
        "rumble_intensity" => "振动强度",
        "rotation" => "旋转输出",
        "gyro_mode" => "陀螺仪模式",
        "joystick_smoothing" => "摇杆平滑",
        "gyro_axis" => "陀螺仪轴",
        "gyro_pointer_mode" => "陀螺仪指针模式",
        "gyro_neutral" => "陀螺仪中立点",
        "gyro_button" => "旧版激活键",
        "gyro_yaw_scale" => "偏航轴参与量",
        "mouse_warp_x" => "鼠标横坐标",
        "mouse_warp_y" => "鼠标纵坐标",
        "analog_value" => "模拟值",
        "frame_time" => "帧时长",
        "transition_time" => "过渡时长",
        "hip_fire_timeout" => "腰射延迟窗口",
        "overlap" => "重叠区域",
        "start_delay" => "开始延迟",
        "end_delay" => "结束延迟",
        "hold_repeat" => "按住连发",
        "invert" => "旧版反转输入",
        "virtual_mode" => "游戏动作输出",
        "sensitivity" => "灵敏度",
        "touch_menu_scale" => "菜单缩放",
        "haptic_intensity" => "触觉反馈强度",
        "haptic_intensity_override" => "越过阈值时的触觉",
        "output_axis" => "输出轴",
        "curve_exponent" => "响应曲线",
        "custom_curve_exponent" => "自定义响应曲线",
        "play_haptic" => "触觉反馈",
        "activation_button" => "激活键编号",
        "gyro_sensitivity_scale" => "陀螺仪灵敏度",
        "doubletap_beep" => "双击提示音",
        "gyro_ratchet_button_requireany_or_all" => "多键激活条件",
        _ => return None,
    })
}

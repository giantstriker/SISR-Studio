use super::motion::*;

// Steam mode 17. Bounds and defaults are stored integers. The slider
// divisor converts to the units shown by the Steam controller editor.
pub(super) fn fields() -> Vec<Field> {
    vec![
        section("角度校准"),
        slider("每圈像素", "flickstick_rotation_sensitivity", 1, 32000, 6545, 1., "px",
            "设置视角转动一整圈所需的鼠标像素数。请按游戏内灵敏度校准。"),
        section("快速转向摇杆灵敏度"),
        slider("快速转向摇杆角度扫动灵敏度", "flickstick_sweep_sensitivity", 0, 48, 8, 8., "×",
            "调整摇杆沿外圈扫动时视角转动的倍率。"),
        slider("偏转补偿", "rotation_2", -90, 90, 0, 1., "°",
            "调整摇杆的正前方，补偿握持手柄时的角度偏差。"),
        section("对齐"),
        choice("对齐角度", "flickstick_snap_mode", 5,
            &["不对齐", "180 度", "90 度", "六等分对齐", "八等分", "仅向前方对齐"]),
        slider("前向角度死区", "flickstick_forward_deadzone_angle", 0, 720, 28, 4., "°",
            "仅向前方对齐时，在这个角度范围内推杆视为正前方。")
            .when("flickstick_snap_mode", &[5]),
        section("平滑"),
        slider("快速转向紧凑度", "flickstick_snap_tightness", 0, 80, 64, 0.8, "%",
            "调整快速推杆时视角跟随指定方向的紧凑程度。"),
        slider("扫动紧实度", "flickstick_sweep_tightness", 0, 80, 56, 0.8, "%",
            "调整沿外圈扫动时视角跟随摇杆的紧凑程度。"),
        slider("释放抑制速度", "flickstick_depression_speed", 0, 80, 20, 8., "u/s",
            "摇杆快速回中时抑制额外的视角偏转。"),
        section("死区"),
        slider("内部死区", "deadzone_inner_radius", 0, 80, 40, 0.8, "%",
            "忽略靠近摇杆中心的小幅移动。"),
        slider("外部死区", "deadzone_outer_radius", 0, 80, 72, 0.8, "%",
            "设置摇杆达到外圈的距离。"),
        section("输出"),
        choice("输出轴", "output_axis", 1, &["仅限垂直", "仅限水平"]),
        toggle("反转输出", "invert_x", false),
        section("外环"),
        // Source 3/12 (sticks) defaults to 80; source 1/2 (trackpads) uses 64.
        slider("指令半径", "flickstick_command_binding_radius", 20, 100, 80, 1., "%",
            "摇杆越过此半径时触发外环指令。"),
        toggle("指令反转", "edge_binding_invert", false),
        section("操作集激活"),
        toggle("允许激活时快速转向", "flickstick_allow_flick_on_awake", false),
        section("触感"),
        choice("旋转触感", "haptic_intensity", 2, &["关闭", "低", "中", "高"]),
        slider("旋转触感振动的触发度数", "flickstick_haptic_bump_per_angle", 0, 360, 5, 1., "°",
            "设置每次触感反馈之间的旋转角度。"),
    ]
}

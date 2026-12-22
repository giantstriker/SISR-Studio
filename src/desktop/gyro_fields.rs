use super::motion::*;

// Steam Input source mode 22 (gyro_to_mouse). Ranges and defaults are
// int_min/int_max/int_default from the native group's settings.
pub(super) fn fields() -> Vec<Field> {
    const STRENGTH: &[&str] = &["关闭", "低", "中", "高"];
    vec![
        section("通用"),
        picker(),
        section("角度校准"),
        slider(
            "每圈像素", "flickstick_rotation_sensitivity", 1, 32000, 6545, 1., "px",
            "在 1 倍灵敏度下调整，直到手柄转一圈时游戏视角也转一圈。与同一操作集的快速转向摇杆共用。",
        ),
        section("陀螺仪灵敏度"),
        slider(
            "陀螺仪角度灵敏度", "gyro_natural_sensitivity", 0, 3000, 250, 100., "×",
            "校准后，1 倍对应等角度转动，2 倍会让游戏视角转过手柄转角的两倍。",
        ),
        toggle("反转 Y 输出", "invert_y", false),
        toggle("反转 X 输出", "invert_x", false),
        choice("加速", "acceleration", 0, &["关闭", "线性", "缓和", "陡峭"]),
        // Setting 141 is centered at 400 (0%). The presentation layer subtracts 100 after scaling.
        slider(
            "垂直/水平输出混合器", "gyro_vertical_horizontal_ratio", 0, 800, 400, 4., "%",
            "0% 时水平和垂直灵敏度相同。向左降低垂直灵敏度，向右降低水平灵敏度。",
        ),
        slider(
            "陀螺仪速度死区", "gyro_speed_deadzone", 0, 100, 36, 100., "°/s",
            "忽略低于此转速的细微晃动，减少手抖和回弹。",
        ),
        slider(
            "陀螺仪精确速度", "gyro_precision_speed", 0, 1500, 75, 100., "°/s",
            "低于此转速时，转动越慢，灵敏度越低，方便微调瞄准。",
        ),
        section("动量"),
        toggle("启用动量", "trackball", false),
        slider(
            "水平动量摩擦", "friction", 0, 720, 100, 1., "°/s",
            "数值越高，水平转动的惯性消退得越快。",
        ).when("trackball", &[1]),
        slider(
            "垂直动量摩擦", "friction_vert_scale", 0, 720, 200, 1., "°/s",
            "提高此值可减少垂直方向的惯性。",
        ).when("trackball", &[1]),
        section("方向"),
        choice(
            "3 自由度运动转 2D 方式", "gyro_to_2d_conversion_style", 0,
            &["偏航", "滚转", "偏航 + 滚转", "本地空间", "玩家空间", "世界空间", "激光指针"],
        ),
        slider(
            "主轴偏移", "gyro_mouse_sample_angle_offset", -180, 180, 0, 1., "°",
            "根据握持手柄时的倾角调整主轴。",
        ).when("gyro_to_2d_conversion_style", &[3]),
        slider(
            "滚转轴参与量", "gyro_roll_scale", -10000, 10000, 10000, 100., "%",
            "调整滚转对水平移动的贡献，负值反转滚转方向。",
        ).when("gyro_to_2d_conversion_style", &[2]),
        slider(
            "辅助轴参与量（滚转）", "gyro_roll_scale", -10000, 10000, 10000, 100., "%",
            "调整辅助轴参与量，设为 0% 时仅使用主轴。",
        ).when("gyro_to_2d_conversion_style", &[3]),
        slider(
            "旋转输出", "rotation_2", -90, 90, 0, 1., "°",
            "旋转陀螺仪转换后的二维鼠标输出。",
        ),
        section("扳机抑制"),
        choice(
            "扳机按下鼠标抑制", "mouse_dampening_trigger", 0,
            &[
                "关闭", "RT 键轻扣抑制", "LT 键轻扣抑制", "双扳机键轻扣抑制",
                "RT 键轻扣/全扣抑制", "LT 键轻扣/全扣抑制", "双扳机键轻扣/全扣抑制",
            ],
        ),
        slider(
            "扳机抑制量", "mouse_trigger_clamp_amount", 0, 100, 90, 1., "%",
            "扣下所选扳机时降低鼠标移动幅度。",
        ).when("mouse_dampening_trigger", &[1, 2, 3, 4, 5, 6]),
        section("鼠标输出"),
        slider(
            "移动临界值", "mouse_move_threshold", 0, 40, 0, 1., "",
            "若游戏过滤缓慢移动，可略微调高此值，累积细微位移后再发送。",
        ),
        section("触感"),
        choice("陀螺仪激活触感强度", "gyro_on_off_haptic_intensity", 0, STRENGTH),
        choice(
            "陀螺仪激活触感设置", "gyro_button_haptic_effect", 3,
            &["关闭", "陀螺仪启用时", "陀螺仪禁用时", "陀螺仪启用及禁用时"],
        ).when("gyro_on_off_haptic_intensity", &[1, 2, 3]),
        choice("旋转触感", "haptic_intensity", 0, STRENGTH),
        slider(
            "旋转触感振动的触发度数", "flickstick_haptic_bump_per_angle", 0, 360, 5, 1., "°",
            "设置手柄每转过多少度产生一次触感反馈。",
        ).when("haptic_intensity", &[1, 2, 3]),
    ]
}

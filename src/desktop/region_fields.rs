//! Steam Input mouse_region (mode 13). Stick and gyro use the same region.
use super::motion::*;

pub(super) fn fields(gyro: bool) -> Vec<Field> {
    let mut v = vec![
        section("通用"),
        toggle("激活时贴靠光标", "teleport_start", true),
        toggle("停用时返回光标", "teleport_stop", true),
        toggle("水平反转", "invert_x", false),
        toggle("垂直反转", "invert_y", false),
    ];
    if gyro {
        v.extend([section("陀螺仪按键"), picker()]);
    }
    v.extend([
        section("屏幕显示"),
        slider(
            "区域水平位置",
            "position_x",
            0,
            100,
            50,
            1.,
            "%",
            "设置区域中心在屏幕上的水平位置。",
        ),
        slider(
            "区域垂直位置",
            "position_y",
            0,
            100,
            50,
            1.,
            "%",
            "设置区域中心在屏幕上的垂直位置。",
        ),
        slider(
            "区域大小",
            "scale",
            1,
            100,
            80,
            1.,
            "x",
            "调整光标在屏幕上可以移动的范围。",
        ),
        // Steam setting 45 uses rotation_2. The older rotation is setting 128.
        slider(
            "旋转输出",
            "rotation_2",
            -180,
            180,
            0,
            1.,
            "°",
            "正值顺时针旋转。设为 90° 时，向上移动会让光标向右。",
        ),
        slider(
            "水平比例",
            "sensitivity_horiz_scale",
            0,
            200,
            100,
            1.,
            "x",
            "调整区域宽度。设为 0 时，光标只沿垂直方向移动。",
        ),
        slider(
            "垂直比例",
            "sensitivity_vert_scale",
            0,
            200,
            100,
            1.,
            "x",
            "调整区域高度。设为 0 时，光标只沿水平方向移动。",
        ),
        section("扳机抑制"),
        choice(
            "扳机抑制",
            "mouse_dampening_trigger",
            0,
            &[
                "关闭",
                "RT 轻扣",
                "LT 轻扣",
                "双扳机轻扣",
                "RT 轻扣/全扣",
                "LT 轻扣/全扣",
                "双扳机轻扣/全扣",
            ],
        ),
        slider(
            "扳机抑制量",
            "mouse_trigger_clamp_amount",
            100,
            8000,
            4000,
            1.,
            "",
            "扣动所选扳机时，数值越大，光标移动越慢。",
        )
        .when("mouse_dampening_trigger", &[1, 2, 3, 4, 5, 6]),
        section("外环指令"),
        slider(
            "外环指令半径",
            "edge_binding_radius",
            1,
            32767,
            25000,
            1.,
            "",
            "输入超出此半径时触发外环指令。开启反转后，在半径内触发。",
        ),
        toggle("外环指令反转", "edge_binding_invert", false),
        section("触感反馈"),
        choice("触感强度", "haptic_intensity", 2, &["关闭", "低", "中", "高"]),
    ]);
    v
}

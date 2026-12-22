//! Steam's analog stick and trackpad source modes. Choice indices are VDF values.
use super::motion::*;

fn haptic_override() -> Field {
    // Setting 4 skips value 4. Value 5 inherits the input activator's setting.
    choice(
        "触感强度替代",
        "haptic_intensity_override",
        5,
        &["关闭", "低", "中", "高", "", "使用激活器设置"],
    )
}

const FRICTION: &[&str] = &["关闭", "低", "中", "高", "无"];
// An unset choice keeps Steam's own default. This display sentinel is outside
// the writable 0..items.len() range and never becomes a VDF value.
const STEAM_DEFAULT: i32 = -1;

pub(super) fn fields(mode: &str, pad: bool) -> Vec<Field> {
    match mode {
        "dpad" => {
            let mut v = vec![
                section("通用"),
                choice(
                    "十字键布局",
                    "layout",
                    1,
                    &["4 向（不重叠）", "8 向（重叠）", "模拟信号模拟", "十字门"],
                ),
                slider(
                    "重叠区域",
                    "overlap_region",
                    2000,
                    16000,
                    4000,
                    1.,
                    "",
                    "数值越大，越容易在斜向移动时同时触发相邻的两个方向。",
                )
                .when("layout", &[1]),
            ];
            if pad {
                v.push(toggle("需要点击", "requires_click", true));
            }
            v.extend([
                slider(
                    "模拟信号激活时间百分比",
                    "analog_emulation_duty_cycle_pct",
                    1,
                    99,
                    15,
                    1.,
                    "%",
                    "每个脉冲周期内，按键保持按下的时间占比。",
                )
                .when("layout", &[2]),
                slider(
                    "模拟信号脉冲时间",
                    "analog_emulation_period",
                    1,
                    500,
                    30,
                    1.,
                    " ms",
                    "相邻两次脉冲开始之间的时间。",
                )
                .when("layout", &[2]),
                section("死区"),
                slider(
                    "死区",
                    "deadzone",
                    0,
                    32767,
                    10000,
                    1.,
                    "",
                    "忽略中心区域内的小幅移动。",
                ),
                section("外环"),
                slider(
                    "外环指令半径",
                    "edge_binding_radius",
                    10000,
                    32000,
                    25000,
                    1.,
                    "",
                    "输入超出此半径时触发外环指令。开启反转后，在半径内触发。",
                ),
                toggle("外环指令反转", "edge_binding_invert", false),
                section("触感"),
                haptic_override(),
            ]);
            v
        }
        "four_buttons" => {
            let mut v = vec![section(if pad { "触控板" } else { "通用" })];
            if pad {
                v.push(toggle("需要点击", "requires_click", true));
            }
            v.extend([
                slider(
                    "按键半径",
                    "button_size",
                    1,
                    32767,
                    18000,
                    1.,
                    "",
                    "增大每个按键的响应区域。区域重叠时可同时触发多个按键。",
                ),
                slider(
                    "按键距离",
                    "button_dist",
                    1,
                    32767,
                    20000,
                    1.,
                    "",
                    "调整相邻按键的间距。间距越大，越不容易同时触发。",
                ),
                section("触感"),
                haptic_override(),
            ]);
            v
        }
        "scrollwheel" => vec![
            section("通用"),
            choice("滚动摩擦", "scroll_friction", STEAM_DEFAULT, FRICTION),
            choice("滑动方向", "scroll_type", STEAM_DEFAULT, &["环形", "水平", "垂直"]),
            choice("反转滑动方向", "scroll_invert", STEAM_DEFAULT, &["关闭", "开启"]),
            choice("列表头尾连接", "scroll_wrap", STEAM_DEFAULT, &["关闭", "开启"]),
            section("触感"),
            choice("触感强度", "haptic_intensity", STEAM_DEFAULT, &["关闭", "低", "中", "高"]),
        ],
        "2dscroll" => vec![
            section("通用"),
            // Steam reuses scroll_friction for the momentum axis in this mode.
            choice(
                "滚轮模式",
                "scroll_friction",
                STEAM_DEFAULT,
                &["关闭", "水平和垂直", "仅限水平", "仅限垂直"],
            ),
            choice("滚轮摩擦", "friction", STEAM_DEFAULT, FRICTION)
                .when("scroll_friction", &[1, 2, 3]),
        ],
        // Mode 15 exposes click and touch bindings only, no group settings.
        "single_button" => Vec::new(),
        _ => Vec::new(),
    }
}

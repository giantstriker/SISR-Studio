//! Translate output models and compare Steam controller names.

pub(super) fn target_controller_type(mode: i32) -> Option<&'static str> {
    match mode {
        0 => Some("controller_xbox360"),
        1 => Some("controller_ps4"),
        2 => Some("controller_switch2_pro"),
        3 | 4 => Some("controller_ps5"),
        _ => None,
    }
}

fn normalize_controller_type(t: &str) -> &str {
    match t {
        "controller_xboxone"
        | "controller_xbox360"
        | "controller_xboxone_elite"
        | "controller_xboxelite"
        | "controller_generic" => "controller_xbox360",
        "controller_ps5_edge" | "controller_ps5" => "controller_ps5",
        "controller_switch_pro" | "controller_switch2_pro" => "controller_switch2_pro",
        other => other,
    }
}

pub(super) fn controller_type_mismatched(vdf_type: &str, target_type: &str) -> bool {
    vdf_type.starts_with("controller_")
        && target_type.starts_with("controller_")
        && normalize_controller_type(vdf_type) != normalize_controller_type(target_type)
}

pub(super) fn friendly_controller_type(t: &str) -> &str {
    match t {
        "controller_ps4" => "DualShock 4 (PS4)",
        "controller_ps5" | "controller_ps5_edge" => "DualSense (PS5)",
        "controller_xbox360"
        | "controller_xboxone"
        | "controller_xboxone_elite"
        | "controller_xboxelite"
        | "controller_generic" => "Xbox 手柄",
        "controller_switch2_pro" | "controller_switch_pro" => "Switch Pro / Switch 2 Pro",
        "" => "未知手柄",
        other => other,
    }
}

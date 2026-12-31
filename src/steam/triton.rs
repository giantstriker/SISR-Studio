//! Steam Controller 二代（Triton）离线 VDF 接口。见 docs/TRITON.md。
//! 只从调用者提供的文本读取，不注册设备、生成镜像或修改 Steam 配置。
//! 不要把 Triton 归一化为 Gordon / Neptune，也不要推测握持感应的位掩码。
use crate::vdf::{self, Entry};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

pub(crate) const TYPE: &str = "controller_triton";

// 来源为 Steam controller_base/chord_triton.vdf。组合键模板里 inactive
// 只描述当前绑定状态，不能据此判定设备缺少该输入。
const SOURCES: &[&str] = &[
    "switch",
    "button_diamond",
    "joystick",
    "right_joystick",
    "dpad",
    "left_trackpad",
    "right_trackpad",
    "left_trigger",
    "right_trigger",
    "gyro",
];
// 复用 Studio 通用 switches 的命名。实际出现的键单独从 inputs 读取，
// 不合成缺失背键，不把通用键名当作已实测的硬件位号。
const BACK: &[&str] = &[
    "button_back_left",
    "button_back_right",
    "button_back_left_upper",
    "button_back_right_upper",
];

#[derive(Serialize, Debug)]
pub(crate) struct Layout {
    pub controller_type: &'static str,
    pub version: u32,
    pub presets: Vec<Preset>,
}
#[derive(Serialize, Debug)]
pub(crate) struct Preset {
    pub id: u32,
    pub links: Vec<Link>,
}
#[derive(Serialize, Debug)]
pub(crate) struct Link {
    pub group: u32,
    pub source: String,
    pub known_source: bool,
    pub active: bool,
    pub modeshift: bool,
    pub mode: String,
    pub inputs: Vec<String>,
    pub back_buttons: Vec<String>,
    // 区分未设置与显式关闭。掩码用字符串保留，避免 JS 数值精度丢失。
    pub requires_click: Option<String>,
    pub gyro_ratchet_button_mask: Option<String>,
}

fn id(e: &Entry) -> Result<u32, String> {
    e.text("id")
        .parse()
        .map_err(|_| "Triton VDF 缺少有效的组或操作集 ID".into())
}

pub(crate) fn inspect(text: &str) -> Result<Layout, String> {
    let root = vdf::read(text)?;
    if root.all("controller_type").count() != 1
        || !root.text("controller_type").eq_ignore_ascii_case(TYPE)
    {
        return Err("仅接受 controller_triton 布局".into());
    }
    if root.text("version") != "3" {
        return Err("目前仅验证过 Triton VDF v3".into());
    }
    let mut groups = HashMap::new();
    for group in root.all("group") {
        if groups.insert(id(group)?, group).is_some() {
            return Err("Triton VDF 组 ID 重复".into());
        }
    }
    let mut presets = Vec::new();
    let mut seen = HashSet::new();
    for preset in root.all("preset") {
        let pid = id(preset)?;
        if !seen.insert(pid) {
            return Err("Triton VDF 操作集 ID 重复".into());
        }
        let mut links = Vec::new();
        for entry in preset
            .all("group_source_bindings")
            .flat_map(|b| &b.children)
        {
            let group = entry
                .name
                .parse::<u32>()
                .map_err(|_| "Triton VDF 引用的组 ID 无效")?;
            let g = groups
                .get(&group)
                .ok_or_else(|| format!("操作集 {pid} 引用了不存在的组 {group}"))?;
            let tokens: Vec<_> = entry
                .value
                .as_deref()
                .unwrap_or("")
                .split_whitespace()
                .collect();
            let (source, active, modeshift) = match tokens.as_slice() {
                [s, state @ ("active" | "inactive")]
                | [s, state @ ("active" | "inactive"), "modeshift"] => {
                    (*s, *state == "active", tokens.len() == 3)
                }
                _ => return Err(format!("操作集 {pid} 的组 {group} 绑定格式无法识别")),
            };
            let inputs: Vec<_> = g
                .all("inputs")
                .flat_map(|i| &i.children)
                .map(|i| i.name.clone())
                .collect();
            let back_buttons = inputs
                .iter()
                .filter(|k| source == "switch" && BACK.contains(&k.as_str()))
                .cloned()
                .collect();
            let setting = |key: &str| g.get("settings")?.get(key)?.value.clone();
            links.push(Link {
                group,
                source: source.into(),
                known_source: SOURCES.contains(&source),
                active,
                modeshift,
                mode: g.text("mode").into(),
                inputs,
                back_buttons,
                requires_click: setting("requires_click"),
                gyro_ratchet_button_mask: setting("gyro_ratchet_button_mask"),
            });
        }
        presets.push(Preset { id: pid, links });
    }
    if presets.is_empty() {
        return Err("Triton VDF 没有操作集".into());
    }
    Ok(Layout {
        controller_type: TYPE,
        version: 3,
        presets,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    // 人工构造，避免测试依赖用户的 Steam 目录或真实设备。
    const EXAMPLE: &str = r#"controller_mappings {
        version 3 controller_type controller_triton
        group { id 71 mode switches inputs { button_back_left {} button_back_right {} button_back_left_upper {} button_back_right_upper {} button_capture {} } }
        group { id 42 mode dpad settings { requires_click 0 } }
        group { id 5 mode gyro_to_mouse settings { gyro_ratchet_button_mask 9007199254740993 } }
        preset { id 2 group_source_bindings { 71 "switch active" 42 "left_trackpad inactive" 5 "gyro active modeshift" } }
        preset { id 9 group_source_bindings { 42 "right_trackpad active" 71 "future_source active" } }
    }"#;
    #[test]
    fn independent_sets_and_uninterpreted_settings() {
        let layout = inspect(EXAMPLE).unwrap();
        let links = &layout.presets[0].links;
        assert_eq!(links[0].back_buttons.len(), 4);
        assert!(!links[1].active);
        assert_eq!(links[1].requires_click.as_deref(), Some("0"));
        assert!(links[2].modeshift);
        assert_eq!(
            links[2].gyro_ratchet_button_mask.as_deref(),
            Some("9007199254740993")
        );
        assert!(layout.presets[1].links[0].active);
        assert!(!layout.presets[1].links[1].known_source);
    }
    #[test]
    fn rejects_ambiguous_or_unrelated_layouts() {
        for other in [
            "controller_neptune",
            "controller_steamcontroller_gordon",
            "controller_ps4",
        ] {
            assert!(inspect(&EXAMPLE.replace(TYPE, other)).is_err());
        }
        for (a, b) in [
            ("version 3", "version 2"),
            ("id 71", "id 42"),
            ("id 9", "id 2"),
            ("42 \"left", "999 \"left"),
            ("gyro active modeshift", "gyro active unknown"),
        ] {
            assert!(inspect(&EXAMPLE.replace(a, b)).is_err());
        }
    }
}

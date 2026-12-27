//! Steam may save an empty template with a full set of group links.
//! Do not mistake those links for a user's controller layout.
use crate::vdf;
use std::path::Path;

pub(crate) fn blank_game_autosave(path: &Path, raw: &str) -> bool {
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    if !stem.to_ascii_lowercase().starts_with("controller_") {
        return false;
    }
    let Ok(root) = vdf::read(raw) else {
        return false;
    };
    if !root.name.eq_ignore_ascii_case("controller_mappings")
        || !stem.eq_ignore_ascii_case(root.text("controller_type"))
        || !matches!(root.text("export_type"), "" | "unknown")
        || !matches!(
            root.text("title").trim(),
            "" | "#Library_ControllerSaveDefaultTitle"
        )
        || root.all("actions").any(|a| !a.children.is_empty())
        || root.all("action_layers").any(|a| !a.children.is_empty())
    {
        return false;
    }
    let url = root.text("url").replace('\\', "/").to_ascii_lowercase();
    let empty_base = url.starts_with("default://")
        && (url.ends_with("/empty.vdf") || url == "default://empty.vdf");
    let empty_auto = (url.is_empty() || url.starts_with("autosave://"))
        && root.text("description") == "#SettingsController_AutosaveDescription";
    if !empty_base && !empty_auto {
        return false;
    }
    // A stick, touch or gyro can emit output without a single binding row.
    // Treat every unfamiliar mode, native action or nonempty input as useful.
    if root.all("group").any(|group| {
        !matches!(
            group.text("mode"),
            "" | "switches" | "trigger" | "dpad" | "button_diamond" | "disabled"
        ) || group
            .all("inputs")
            .any(|v| !v.children.is_empty() || v.value.is_some())
            || group.all("settings").any(|v| {
                v.children
                    .iter()
                    .any(|s| s.name != "requires_click" || s.value.as_deref() != Some("0"))
            })
    }) {
        return false;
    }
    fn bound(e: &vdf::Entry) -> bool {
        (e.name.eq_ignore_ascii_case("binding")
            && e.value.as_deref().is_some_and(|s| !s.trim().is_empty()))
            || e.children.iter().any(bound)
    }
    !bound(&root)
}

#[cfg(test)]
pub(super) const EMPTY: &str = r##"controller_mappings {
    version 3 controller_type controller_ps5 title "" export_type unknown
    description "#SettingsController_AutosaveDescription"
    url "default://C:\\Steam/controller_base/empty.vdf"
    group { id 0 mode switches inputs {} }
    group { id 1 mode trigger inputs {} }
    group { id 2 mode trigger inputs {} }
    group { id 11 mode dpad inputs {} settings { requires_click 0 } }
    preset { id 0 name Default group_source_bindings {
        0 "switch active" 1 "left_trigger active" 2 "right_trigger active" 11 "button_diamond active"
    } }
}"##;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_identified_empty_autosaves_are_candidates() {
        let path = Path::new("controller_ps5.vdf");
        assert!(blank_game_autosave(path, EMPTY));
        assert!(blank_game_autosave(
            path,
            &EMPTY.replace(r"default://C:\\Steam/controller_base/empty.vdf", "")
        ));
        assert!(!blank_game_autosave(Path::new("controller.vdf"), EMPTY));
        assert!(!blank_game_autosave(
            Path::new("controller_custom.vdf"),
            EMPTY
        ));
        for modified in [
            EMPTY.replace("mode dpad", "mode joystick_move"),
            EMPTY.replace("mode dpad", "mode gyro_mouse"),
            EMPTY.replace("mode dpad", "mode future_unknown"),
            EMPTY.replace("requires_click 0", "output_trigger 1"),
            EMPTY.replace("inputs {}", "inputs { button_a { binding game_action } }"),
            EMPTY.replace("version 3", "version 3 actions { Game { custom 1 } }"),
            EMPTY.replace("title \"\"", "title \"personal\""),
            EMPTY.replace("empty.vdf", "gamepad.vdf"),
            EMPTY.replace("export_type unknown", "export_type personal_local"),
        ] {
            assert!(!blank_game_autosave(path, &modified), "{modified}");
        }
    }
}

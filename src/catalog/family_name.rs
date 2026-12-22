//! Match suffixes only. The surviving stem is also used to look up an
//! existing file on disk, so preserve its case, Unicode and internal punctuation.

const TAGS: &[&str] = &[
    "Xbox",
    "Xbox360",
    "Xbox 360",
    "XboxOne",
    "Xbox One",
    "X360",
    "PS",
    "PS4",
    "PS5",
    "PS5 Edge",
    "PS5_Edge",
    "DS4",
    "DS5",
    "DualShock4",
    "DualShock 4",
    "DualSense",
    "DualSense Edge",
    "DualSenseEdge",
    "NS",
    "NS2",
    "Switch",
    "Switch2",
    "Switch 2",
    "Switch Pro",
    "Switch2 Pro",
    "Switch 2 Pro",
];

fn separator(c: char) -> bool {
    c.is_whitespace() || matches!(c, '_' | '-' | '.' | '·' | '—' | '–' | '－' | '＿')
}

fn strip_one(stem: &str) -> Option<&str> {
    let s = stem.trim_end();
    for (open, close) in [('(', ')'), ('[', ']'), ('（', '）'), ('【', '】')] {
        if let Some(inner) = s.strip_suffix(close) {
            let (prefix, tag) = inner.rsplit_once(open)?;
            return TAGS
                .iter()
                .any(|t| tag.trim().eq_ignore_ascii_case(t))
                .then(|| prefix.trim_end_matches(separator));
        }
    }
    TAGS.iter().find_map(|tag| {
        let n = s.len().checked_sub(tag.len())?;
        let (prefix, tail) = s.split_at_checked(n)?;
        (tail.eq_ignore_ascii_case(tag) && prefix.ends_with(separator))
            .then(|| prefix.trim_end_matches(separator))
    })
}

pub(super) fn base(stem: &str) -> &str {
    let mut name = stem;
    while let Some(prefix) = strip_one(name) {
        // Never turn a controller-only name into an empty file stem.
        if prefix.is_empty()
            || (prefix.eq_ignore_ascii_case("controller")
                && name[prefix.len()..].starts_with('_')
                && !name[prefix.len()..].starts_with("__"))
        {
            break;
        }
        name = prefix;
    }
    name
}

/// Recognize exactly one Studio suffix on a normalized, non-empty name.
/// Match Windows' case-insensitive filenames without folding the base.
pub(super) fn canonical(stem: &str) -> Option<i32> {
    let (prefix, suffix) = stem.rsplit_once("__")?;
    if prefix.is_empty() || prefix.trim() != prefix || base(stem) != prefix {
        return None;
    }
    ["Xbox", "PS", "NS"]
        .iter()
        .position(|label| suffix.eq_ignore_ascii_case(label))
        .map(|n| n as i32)
}

// Recognize old Studio filenames in menus without treating them as canonical.
// Startup must still visit the old file even if a new PS sibling already exists.
pub(super) fn legacy_ps(stem: &str) -> bool {
    stem.rsplit_once("__").is_some_and(|(prefix, suffix)| {
        suffix.eq_ignore_ascii_case("PS4")
            && !prefix.is_empty()
            && prefix.trim() == prefix
            && base(stem) == prefix
    })
}

fn controller_mode(kind: &str) -> Option<i32> {
    match kind.trim().to_ascii_lowercase().as_str() {
        "controller_xbox360" | "controller_xboxone" | "controller_xboxelite" => Some(0),
        "controller_ps3" | "controller_ps4" | "controller_ps5" | "controller_ps5_edge" => Some(1),
        "controller_switch_pro"
        | "controller_switch2_pro"
        | "controller_switch_joycon_left"
        | "controller_switch_joycon_right"
        | "controller_switch_joycon_pair" => Some(2),
        _ => None,
    }
}

pub fn visible_for_mode(path: &std::path::Path, mode: i32) -> bool {
    if !(0..=2).contains(&mode)
        || !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("vdf"))
    {
        return false;
    }
    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
        if let Some(kind) = canonical(stem) {
            return kind == mode;
        }
        if legacy_ps(stem) {
            return mode == 1;
        }
    }
    // Legacy names and autosaves may be arbitrary. Only trust a top-level
    // controller_type, never a label, a comment or a nested command.
    if super::is_link(path) {
        return false;
    }
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    let Ok(root) = crate::vdf::read(&text) else {
        return false;
    };
    let mut kinds = root
        .all("controller_type")
        .map(|e| e.value.as_deref().and_then(controller_mode));
    kinds.next() == Some(Some(mode)) && kinds.all(|kind| kind == Some(mode))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_complete_normalized_family_names_override_the_document_type() {
        assert_eq!(canonical("竞技__xBox"), Some(0));
        assert_eq!(canonical("FPS__训练__pS"), Some(1));
        assert!(legacy_ps("FPS__训练__pS4"));
        assert!(!legacy_ps("__PS4") && !legacy_ps("训练__PS4__PS4"));
        assert!(visible_for_mode(std::path::Path::new("训练__PS4.vdf"), 1));
        assert!(!visible_for_mode(std::path::Path::new("训练__PS4.vdf"), 2));
        assert_eq!(canonical("训练__NS"), Some(2));
        for stem in [
            "__NS",
            "训练_NS",
            "训练__PS4",
            "训练__PS5",
            "训练__NS_2",
            "训练__PS4__NS",
            "训练___Xbox",
            "训练 (PS4)__NS",
            "训练__NS.vdf",
        ] {
            assert_eq!(canonical(stem), None, "{stem}");
        }
    }

    #[test]
    fn legacy_filenames_require_an_unambiguous_supported_root_type() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!(
            "sisr-family-filter-{}-{}",
            std::process::id(),
            crate::version()
        ));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("训练-PS4.VDF");
        let check = |contents: &str, expected: Option<i32>| {
            fs::write(&path, contents).unwrap();
            for mode in -1..=3 {
                assert_eq!(
                    visible_for_mode(&path, mode),
                    expected == Some(mode),
                    "{contents}"
                );
            }
        };
        for (kind, mode) in [
            ("controller_xbox360", 0),
            ("controller_xboxone", 0),
            ("controller_xboxelite", 0),
            ("controller_PS4", 1),
            ("controller_ps5", 1),
            ("controller_ps5_edge", 1),
            ("controller_switch_pro", 2),
            ("controller_switch2_pro", 2),
            ("controller_switch_joycon_pair", 2),
        ] {
            check(
                &format!("controller_mappings {{ controller_type {kind} }}"),
                Some(mode),
            );
        }
        for invalid in [
            "controller_mappings { controller_type controller_unknown }",
            "controller_mappings { controller_type controller_ps4_clone }",
            "controller_mappings { controller_type controller_ps5 controller_type controller_xboxone }",
            "controller_mappings { nested { controller_type controller_ps4 } }",
            "controller_mappings { controller_type controller_ps4",
            "",
        ] {
            check(invalid, None);
        }
        check(
            "controller_mappings { controller_type controller_ps4 }",
            Some(1),
        );
        let canonical = dir.join("训练__NS.vdf");
        fs::rename(&path, &canonical).unwrap();
        assert!(visible_for_mode(&canonical, 2));
        assert!(!visible_for_mode(&canonical, 1));
        fs::remove_file(canonical).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn removes_repeated_terminal_tags_and_normalizes_mixed_separators() {
        for stem in [
            "训练__NS__Xbox__PS4",
            "训练_Switch_PS4",
            "训练_ps4-Ns.xBoX",
            "训练 - Xbox 360 （ PS4 ）【NS】",
            "训练[PS5] (DS4) · Switch 2 Pro",
            "训练__DualSense Edge",
            "训练__PS5_Edge",
            "训练—DualShock 4＿PS－NS2",
            "训练  Xbox One  ",
        ] {
            assert_eq!(base(stem), "训练", "{stem}");
        }
        assert_eq!(base("FPS.2_训练-NS-个人版__NS"), "FPS.2_训练-NS-个人版");
        assert_eq!(base("🎮训练__xbox"), "🎮训练");
    }

    #[test]
    fn preserves_words_without_boundaries_and_nonterminal_or_empty_names() {
        for stem in [
            "",
            "PS4",
            "__NS",
            "(Xbox)",
            "　",
            "- PS4",
            "【PS4】",
            "controller_ps4",
            "controller_ps5_edge",
            "controller_xbox360",
            "FPS",
            "SENS",
            "训练Xbox",
            "PS4-训练",
            "训练-PS4版",
            "训练[PS4)",
            "训练__NS_2",
            "训练-xbox.vdf",
        ] {
            assert_eq!(base(stem), stem, "{stem}");
        }
        assert_eq!(base("PS4__NS"), "PS4");
        assert_eq!(base("controller_ps4__Xbox"), "controller_ps4");
        assert_eq!(base("controller__Xbox"), "controller");
    }
}

// Normalize only the Steam-facing copy. Directional hotbars need explicit
// confirmation and closing settings. A touchpad sharing the same menu must
// keep its own click policy, including when it is linked in another preset.
use super::*;

pub(super) fn directional(mut text: String) -> Result<String, String> {
    if !text.contains("hotbar") {
        return Ok(text);
    }
    let root = read(&text)?;
    let mut edits = Vec::new();
    let mut max = root
        .all("group")
        .filter_map(|g| g.text("id").parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    for g in root
        .all("group")
        .filter(|g| matches!(g.text("mode"), "hotbar" | "hotbar_menu"))
    {
        let mut directional = Vec::new();
        let mut other = Vec::new();
        for links in root
            .all("preset")
            .flat_map(|p| p.all("group_source_bindings"))
        {
            for link in &links.children {
                let mut words = link.value.as_deref().unwrap_or("").split_whitespace();
                let Some(source) = words.next() else { continue };
                if words.next() != Some("active") {
                    continue;
                }
                let Ok(owner) = layout::by_id(&root, &link.name) else {
                    continue;
                };
                if resolve(&root, owner).is_none_or(|m| m.text("id") != g.text("id")) {
                    continue;
                }
                let group = if matches!(
                    source,
                    "joystick" | "right_joystick" | "button_diamond" | "dpad"
                ) {
                    &mut directional
                } else {
                    &mut other
                };
                if !group
                    .iter()
                    .any(|e: &&Entry| e.key_start == owner.key_start)
                {
                    group.push(owner)
                }
            }
        }
        if directional.is_empty() || g.all("settings").count() > 1 {
            continue;
        }
        let settings = g.get("settings");
        if settings.is_some_and(|s| s.value.is_some()) {
            continue;
        }
        let mut local = Vec::new();
        let mut missing = String::new();
        for (k, v, force) in [
            ("requires_click", "1", true),
            ("touchmenu_button_fire_type", "0", true),
            ("test_param_0", "0", false),
            ("test_param_1", "1", false),
            ("scroll_wrap", "0", false),
        ] {
            if let Some(field) = settings.and_then(|s| s.get(k)) {
                if force && field.value.as_deref() != Some(v) {
                    local.push((field.span.clone(), quote(v)))
                }
            } else {
                missing.push_str(&format!(" \"{k}\" \"{v}\""))
            }
        }
        if !missing.is_empty() {
            local.push(if let Some(s) = settings {
                append(s, missing)
            } else {
                append(g, format!("\"settings\" {{ {missing} }}"))
            })
        }
        if local.is_empty() {
            continue;
        }
        if other.is_empty() {
            edits.extend(local);
            continue;
        }
        // Keep direct links on the original ID. Redirect only private reference
        // groups so mode_shift commands can continue to use their original IDs.
        let direct = directional.iter().any(|e| e.key_start == g.key_start);
        let refs = if direct { &other } else { &directional };
        if refs.iter().any(|e| {
            e.key_start == g.key_start
                || e.get("settings").is_none()
                || other.iter().any(|o| o.key_start == e.key_start)
                    && directional.iter().any(|d| d.key_start == e.key_start)
        }) {
            continue;
        }
        max = max.checked_add(1).ok_or("快捷栏编号不足")?;
        let id = max.to_string();
        let mut copy = text[g.span.clone()].to_owned();
        if direct {
            edits.append(&mut local)
        }
        local.push(set(g, "id", &id));
        local.sort_by_key(|(r, _)| r.start);
        for (r, value) in local.into_iter().rev() {
            copy.replace_range(r.start - g.span.start..r.end - g.span.start, &value)
        }
        edits.push((g.key_start..g.key_start, format!("\"group\" {copy}\n")));
        for owner in refs {
            edits.push(set(owner.get("settings").unwrap(), "referenced_mode", &id));
        }
    }
    edits.sort_by_key(|(r, _)| r.start);
    for (r, value) in edits.into_iter().rev() {
        text.replace_range(r, &value)
    }
    Ok(text)
}

#[test]
fn hotbar_isolated_by_source_and_idempotent() {
    let text = r#""controller_mappings" {
    "preset" { "group_source_bindings" { "7" "joystick active" "9" "right_joystick active modeshift" "8" "right_trackpad active" } }
    "group" { "id" "8" "mode" "hotbar" "settings" { "requires_click" "0" "test_param_0" "1" "touchmenu_button_fire_type" "3" } }
    "group" { "id" "7" "mode" "reference" "settings" { "referenced_mode" "8" } }
    "group" { "id" "9" "mode" "reference" "settings" { "referenced_mode" "8" } }
    }"#;
    let result = directional(text.into()).unwrap();
    let root = read(&result).unwrap();
    assert_eq!(root.all("group").count(), 4);
    for id in ["7", "9", "8"] {
        let cfg = resolve(&root, layout::by_id(&root, id).unwrap())
            .unwrap()
            .get("settings")
            .unwrap();
        assert_eq!(
            cfg.text("requires_click"),
            if id == "8" { "0" } else { "1" }
        );
        assert_eq!(
            cfg.text("touchmenu_button_fire_type"),
            if id == "8" { "3" } else { "0" }
        );
        assert_eq!(cfg.text("test_param_0"), "1");
    }
    assert_eq!(directional(result.clone()).unwrap(), result);
    let plain = text.replace("right_trackpad active", "right_trackpad inactive");
    let result = directional(plain).unwrap();
    assert_eq!(read(&result).unwrap().all("group").count(), 3);
    assert_eq!(directional(result.clone()).unwrap(), result);
}

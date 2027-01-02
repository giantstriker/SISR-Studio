use super::*;

fn gamepad(e: &Entry) -> bool {
    if e.name.eq_ignore_ascii_case("disabled_activators") {
        return false;
    }
    (e.name.eq_ignore_ascii_case("binding")
        && e.value
            .as_deref()
            .is_some_and(|v| v.trim_start().starts_with("xinput_button ")))
        || e.children.iter().any(gamepad)
}

// A shared menu has one Steam firing policy. With no manual value, prefer
// continuous input if any active stick needs it. Resolve on export so adding
// a gamepad binding after linking an empty menu also updates the policy.
pub(crate) fn fire_default(root: &Entry, g: &Entry) -> &'static str {
    let id = g.text("id");
    let buttons = gamepad(g);
    let mut release = false;
    for pre in root.all("preset") {
        let Some(links) = pre.get("group_source_bindings") else {
            continue;
        };
        for link in &links.children {
            let mut words = link.value.as_deref().unwrap_or("").split_whitespace();
            let Some(source) = words.next() else { continue };
            if words.next() != Some("active") {
                continue;
            }
            let Ok(group) = layout::by_id(root, &link.name) else {
                continue;
            };
            if resolve(root, group).is_none_or(|m| m.text("id") != id) {
                continue;
            }
            if source.ends_with("joystick") {
                if buttons || !words.any(|w| w == "modeshift") {
                    return "3";
                }
                release = true;
            } else if source.ends_with("trackpad") {
                release = true;
            }
        }
    }
    if release { "2" } else { "0" }
}

pub(crate) fn steam_menus(mut text: String) -> Result<String, String> {
    text=super::hotbar::directional(text)?;
    if !text.contains("radial_menu") {
        return Ok(text);
    }
    let root = read(&text)?;
    let mut edits = Vec::new();
    for g in root
        .all("group")
        .filter(|g| g.text("mode") == "radial_menu")
    {
        if g.all("settings").count() > 1 || g.all("inputs").count() > 1 {
            continue;
        }
        if !native_ring(g) {
            let rows = slots(g);
            if rows.windows(2).any(|w| w[0].0 == w[1].0) || rows.iter().any(|(k, _)| *k > 20) {
                continue;
            }
            for (k, e) in rows {
                edits.push((
                    e.key_start..e.span.start,
                    format!(r#""touch_menu_button_{}" "#, wire_index(true, k)),
                ));
            }
        }
        let key = "touchmenu_button_fire_type";
        if g.get("settings")
            .is_some_and(|s| s.get(key).is_some() || s.value.is_some())
        {
            continue;
        }
        let fire = fire_default(&root, g);
        if fire == "0" {
            continue;
        }
        edits.push(match g.get("settings") {
            Some(s) => set(s, key, fire),
            None => append(g, format!(r#""settings" {{ "{key}" "{fire}" }}"#)),
        });
    }
    edits.sort_by_key(|(r, _)| r.start);
    for (range, value) in edits.into_iter().rev() {
        text.replace_range(range, &value)
    }
    Ok(text)
}

#[test]
fn radial_defaults_and_legacy_numbering() {
    let old = r#""controller_mappings" {
    "preset" { "group_source_bindings" { "7" "right_joystick active modeshift" } }
    "group" { "id" "7" "mode" "reference" "settings" { "referenced_mode" "8" } }
    "group" { "id" "8" "mode" "radial_menu" "inputs" {
    "touch_menu_button_0" { "binding" "xinput_button A, , " }
    "touch_menu_button_1" { "binding" "key_press B, , " }
    } "settings" { "touch_menu_button_count" "2" "touch_menu_scale" "55" "touch_menu_opacity" "85" } }
    }"#;
    for (s, expected) in [
        (old.to_owned(), "3"),
        (old.replace("xinput_button", "key_press"), "2"),
        (
            old.replace("right_joystick active modeshift", "right_trackpad active"),
            "2",
        ),
        (
            old.replace("xinput_button", "key_press")
                .replace(" active modeshift", " active"),
            "3",
        ),
    ] {
        let out = steam_menus(s).unwrap();
        assert!(out.contains(&format!(r#""touchmenu_button_fire_type" "{expected}""#)));
        assert!(!out.contains("touch_menu_button_0"));
        assert!(out.contains("touch_menu_button_2"));
        assert_eq!(steam_menus(out.clone()).unwrap(), out);
        let manual = out.replace(
            &format!(r#""touchmenu_button_fire_type" "{expected}""#),
            r#""touchmenu_button_fire_type" "1""#,
        );
        assert_eq!(steam_menus(manual.clone()).unwrap(), manual);
    }
}

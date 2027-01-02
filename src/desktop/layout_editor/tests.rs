//! Portable layout acceptance tests. Optional fixtures are read-only, and
//! the reports contain setting names and counts only, never user bindings.
mod schema;
use super::*;
use crate::vdf::read;
use serde_json::json;
use std::collections::BTreeSet;
use std::path::PathBuf;

fn stub(source: &str, mode: &str) -> Profile {
    let data=r#""controller_mappings" {
    // Preserve comments and duplicate settings in unrelated groups.
    "group" { "id" "42" "mode" "$M"
        "settings" { "extra" "α" "extra" "β" }
        "inputs" { "button_a" { "activators" {
            "Full_Press" { "settings" { "extra" "a" } "bindings" { "binding" "key_press F, 三, icon.png, extra" } }
        } } }
    }
    "preset" { "id" "0" "name" "Play" "group_source_bindings" { "42" "$S active" } }
}"#.replace("$M",mode).replace("$S",source);
    Profile::parse(data).unwrap()
}

#[test]
fn shifted_gyro_settings_survive_independent_edits_and_resets() -> Result<()> {
    let mut p = stub("gyro", "gyro_to_mouse")
        .set_mode_shift(0, "gyro", "左肩键", "gyro_to_mouse")?;
    assert!(shift_view::has_settings(&p, 0, "gyro"));
    let shifted = Zone::Source("gyro".into(), true).node().child("settings");
    for (key, normal, alternate) in [
        ("gyro_natural_sensitivity", "250", "525"),
        ("gyro_speed_deadzone", "12", "46"),
        ("gyro_button_invert", "1", "0"),
        (advanced::GYRO_MASK, "4", "16"),
    ] {
        let field = shifted.child(key);
        p = p.write_setting(0, 0, "gyro", key, normal)?;
        let tree = read(&p.text)?;
        assert_eq!(field.value(&tree, layout::preset(&tree, &p, 0)?), None);
        p = Edit::Put(field.clone(), alternate.into()).apply(&p, 0)?;
        p = Profile::parse(p.text)?;
        assert_eq!(p.read_setting(0, 0, "gyro", key).as_deref(), Some(normal));
        p = p.write_setting(0, 0, "gyro", key, "0")?;
        p = Profile::parse(p.text)?;
        let tree = read(&p.text)?;
        assert_eq!(field.value(&tree, layout::preset(&tree, &p, 0)?), Some(alternate));
        p = Edit::Delete(field).apply(&p, 0)?;
        assert_eq!(p.read_setting(0, 0, "gyro", key).as_deref(), Some("0"));
    }
    let p = p.set_mode_shift(0, "gyro", "", "")?;
    assert!(!shift_view::has_settings(&p, 0, "gyro"));
    Ok(())
}

fn values(f: &Field) -> Vec<i32> {
    match f.kind {
        Kind::Toggle => vec![0, 1],
        Kind::Choice(items) => items
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.is_empty())
            .map(|(i, _)| i as i32)
            .collect(),
        Kind::Slider(..) => {
            assert!(f.lo < f.hi, "empty range for {}", f.key);
            let points = [f.lo, f.lo + 1, (f.lo + f.hi) / 2, f.hi - 1, f.hi];
            for x in points {
                assert_eq!(
                    fields::number(f, &f.number(x)).unwrap(),
                    x.to_string(),
                    "{} at {x}",
                    f.key
                );
            }
            for s in [
                f.number(f.lo - 1),
                f.number(f.hi + 1),
                "NaN".into(),
                "Inf".into(),
                "-Inf".into(),
                "".into(),
            ] {
                assert!(fields::number(f, &s).is_err(), "{} accepted {s}", f.key);
            }
            points.to_vec()
        }
        _ => panic!("non-editable field {}", f.key),
    }
}

#[test]
fn native_field_matrix() {
    let mut cases = Vec::new();
    for &(source, _) in layout::SOURCES {
        let mut modes = BTreeSet::new();
        for (mode, _) in layout::modes(source) {
            assert!(modes.insert(mode), "duplicate {source}/{mode}");
            if mode != "disabled" {
                cases.push((
                    source,
                    mode,
                    Zone::source(source).node(),
                    catalog::group(source, mode),
                ));
            }
        }
    }
    for mode in ["radial_menu", "touch_menu", "hotbar"] {
        cases.push((
            "virtual",
            mode,
            Zone::Menu("42".into()).node(),
            catalog::group("", mode),
        ));
    }
    for (mode, _) in layout::ACTS {
        let n = Zone::source("button_diamond")
            .node()
            .child("inputs")
            .child("button_a")
            .child("activators")
            .child(mode);
        cases.push(("activator", mode, n, catalog::activator(mode)));
    }
    let mut tests = 0;
    let mut keys = BTreeSet::new();
    let mut report = vec![];
    let english: serde_json::Value =
        serde_json::from_str(include_str!("../../i18n/en-US.json")).unwrap();
    for (source, mode, node, fields) in &cases {
        let sample = match *source {
            "activator" => stub("button_diamond", "four_buttons")
                .text
                .replace("Full_Press", mode),
            "virtual" => stub("joystick", mode).text,
            _ => stub(source, mode).text,
        };
        let p = Profile::parse(sample).unwrap();
        for field in fields {
            let f = field;
            let path = node.child("settings").child(f.key);
            let possible = values(f);
            assert!(!possible.is_empty(), "{}", f.key);
            keys.insert(f.key);
            for x in &possible {
                let value = x.to_string();
                let out = Edit::Put(path.clone(), value.clone())
                    .apply(&p, 0)
                    .unwrap_or_else(|e| panic!("{source}/{mode}/{}={value} {e}", f.key));
                let tree = read(&out.text).unwrap();
                let pre = layout::preset(&tree, &out, 0).unwrap();
                let get = path.value(&tree, pre);
                assert_eq!(get, Some(value.as_str()), "{source}/{mode}/{}", f.key);
                assert_eq!(out.text.matches(r#""extra" "α" "extra" "β""#).count(), 1);
                assert!(out.text.contains("F, 三, icon.png, extra"));
                assert_eq!(
                    Edit::Put(path.clone(), value).apply(&out, 0).unwrap().text,
                    out.text,
                    "non-idempotent {}",
                    f.key
                );
                let unset = Edit::Delete(path.clone()).apply(&out, 0).unwrap();
                let tree = read(&unset.text).unwrap();
                assert!(
                    path.value(&tree, layout::preset(&tree, &unset, 0).unwrap())
                        .is_none()
                );
                tests += 1;
            }
            let (kind, range, unit) = match f.kind {
                Kind::Toggle => ("toggle", json!([0, 1]), ""),
                Kind::Choice(items) => (
                    "choice",
                    json!(
                        possible
                            .iter()
                            .map(|v| (v, items[*v as usize]))
                            .collect::<Vec<_>>()
                    ),
                    "",
                ),
                Kind::Slider(_, unit, _) => (
                    "number",
                    json!([f.number(f.lo), f.number(f.hi)]),
                    unit.trim(),
                ),
                _ => unreachable!(),
            };
            report.push(json!({
              "source":source,"mode":mode,"key":f.key,"zh":f.label,
              "en":english["strings"][f.label].as_str().unwrap_or(f.label),
              "kind":kind,"unit":unit,"range":range,"raw_range":[f.lo,f.hi],
              "condition":f.condition,"tests":possible.len()
            }));
        }
    }
    println!(
        "layout matrix: {} cases, {} rows, {} distinct keys, {tests} round-trips",
        cases.len(),
        report.len(),
        keys.len()
    );
    assert!(tests > 1000 && keys.len() > 85);
    if let Some(dir) = std::env::var_os("SISR_QA_LAYOUT_REPORT") {
        let path = PathBuf::from(dir).join("studio-layout-fields.json");
        let bytes = serde_json::to_vec_pretty(&json!({
            "about":"Studio VDF editing only. No Steam runtime or hardware assertion.",
            "cases":cases.len(),"rows":report.len(),"distinct_keys":keys.len(),
            "round_trips":tests,"fields":report
        }))
        .unwrap();
        std::fs::write(path, bytes).unwrap();
    }
}

#[test]
fn fixture_round_trip_leaves_original_and_unrelated_bytes_intact() {
    let Some(dir) = std::env::var_os("SISR_QA_LAYOUT_FIXTURES") else {
        return;
    };
    let (mut count, mut total, mut adjusted, mut skipped, mut checked, mut failed) =
        (0, 0, 0, 0, 0, 0);
    let mut sources = BTreeSet::new();
    let mut raw = BTreeSet::new();
    let mut unknown = BTreeSet::new();
    let mut keys = BTreeSet::new();
    let mut failed_samples = Vec::new();
    for rec in std::fs::read_dir(dir).unwrap().flatten() {
        let path = rec.path();
        if path.extension().is_none_or(|e| e != "vdf") {
            continue;
        }
        total += 1;
        let text = std::fs::read_to_string(&path).unwrap();
        let Ok(p) = Profile::parse(text.clone()) else {
            failed_samples.push(total);
            continue;
        };
        let tree = read(&p.text).unwrap();
        let mut fixture_updates = 0;
        for (i, _) in p.sets.iter().enumerate() {
            let Ok(pre) = layout::preset(&tree, &p, i) else {
                skipped += 1;
                continue;
            };
            for &(key, _) in layout::SOURCES {
                let zone = Zone::source(key);
                let Ok(Some(g)) = zone.find(&tree, pre) else {
                    continue;
                };
                let mode = g.text("mode");
                sources.insert(format!("{key}/{mode}"));
                if matches!(mode, "reference" | "disabled") {
                    continue;
                }
                let mut address = zone.node().child("settings");
                let mut group = catalog::group(key, mode);
                if mode == "joystick_move"
                    && g.get("settings")
                        .is_some_and(|e| e.text("output_joystick") == "2")
                {
                    group.extend(catalog::group(key, "joystick_mouse"));
                }
                let mut fields = vec![];
                if let Some(settings) = g.get("settings") {
                    for (n, e) in row_paths(&address, settings) {
                        let k = e.name.to_ascii_lowercase();
                        let known = group.iter().find(|f| f.key == k);
                        if known.is_none()
                            && !matches!(
                                k.as_str(),
                                "gyro_ratchet_button_mask"
                                    | "virtual_mode"
                                    | "referenced_mode"
                                    | "layer"
                            )
                        {
                            if catalog::existing(&k).is_some() {
                                raw.insert(k.clone());
                            } else if k.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
                                unknown.insert(format!("{mode}/{k}"));
                            }
                        }
                        if let Some(f) = known
                            && let Some(numeric) =
                                e.value.as_ref().and_then(|s| s.parse::<i32>().ok())
                        {
                            let other = values(f).into_iter().find(|&n| n != numeric).unwrap();
                            fields.push((n, e, other));
                            keys.insert(f.key);
                        }
                    }
                }
                if fields.is_empty() {
                    if let Some(field) = group.first() {
                        address = address.child(field.key);
                        let v = values(field)[0].to_string();
                        let out = address.put(&p, i, &v).unwrap();
                        let parsed = read(&out.text).unwrap();
                        assert_eq!(
                            address.value(&parsed, layout::preset(&parsed, &out, i).unwrap()),
                            Some(v.as_str())
                        );
                        checked += 1;
                        fixture_updates += 1;
                    }
                }
                for (node, e, value) in fields {
                    let out = node.put(&p, i, &value.to_string()).unwrap();
                    let mut expect = text.clone();
                    expect.replace_range(e.span.clone(), &format!("\"{value}\""));
                    if out.text != expect {
                        let id = g.text("id");
                        let shared = tree
                            .all("preset")
                            .filter_map(|s| s.get("group_source_bindings"))
                            .filter(|s| s.get(id).is_some())
                            .count()
                            > 1;
                        if !shared {
                            failed += 1;
                            continue;
                        }
                        let parsed = read(&out.text).unwrap();
                        assert_eq!(
                            node.value(&parsed, layout::preset(&parsed, &out, i).unwrap()),
                            Some(value.to_string().as_str())
                        );
                        assert!(out.text.contains(&p.text[g.span.clone()]));
                        adjusted += 1;
                    }
                    checked += 1;
                    fixture_updates += 1;
                }
            }
        }
        if fixture_updates == 0 && tree.get("group").is_none() && !p.sets.is_empty() {
            let n = Zone::source("button_diamond")
                .node()
                .child("inputs")
                .child("button_a");
            let out = Fire::New(n.clone(), "Full_Press".into())
                .bind(&p, 0, "key_press F", "")
                .unwrap();
            let changed = read(&out.text).unwrap();
            let pre = layout::preset(&changed, &out, 0).unwrap();
            assert_eq!(
                n.child("activators")
                    .child("Full_Press")
                    .child("bindings")
                    .child("binding")
                    .value(&changed, pre),
                Some("key_press F, , ")
            );
            checked += 1;
            fixture_updates += 1;
        }
        if fixture_updates > 0 {
            count += 1;
        }
        assert_eq!(text, p.text);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }
    println!(
        "layout fixtures: {count}/{total} exercised, {checked} edits, {adjusted} shared copies, {skipped} skipped sets, {} keys; rejected {:?}; unrecognized {:?}; fallback {:?}",
        keys.len(),
        failed_samples,
        unknown,
        raw
    );
    assert_eq!(failed, 0);
    assert!(total > 0 && checked > 0);
    if let Some(out) = std::env::var_os("SISR_QA_LAYOUT_REPORT") {
        std::fs::write(PathBuf::from(out).join("studio-layout-fixtures.json"),serde_json::to_vec_pretty(&json!({
            "total":total,"exercised":count,"edits":checked,"shared_copies":adjusted,"sets_skipped":skipped,
            "keys":keys,"sources":sources,"legacy":raw,"unknown":unknown,"parse_errors":failed_samples.len()
        })).unwrap()).unwrap();
    }
}

#[test]
fn chord_mask_and_legacy_picker_replace_only_the_target() {
    let base = stub("button_diamond", "four_buttons")
        .text
        .replace("Full_Press", "chord")
        .replace(
            "\"extra\" \"a\"",
            r#""chord_button" "left_bumper" "extra" "a""#,
        );
    let p = Profile::parse(base).unwrap();
    let s = Zone::source("button_diamond")
        .node()
        .child("inputs")
        .child("button_a")
        .child("activators")
        .child("chord")
        .child("settings");
    let bits = CHORD
        .iter()
        .map(|(k, _)| modifier_mask(k).unwrap())
        .collect::<BTreeSet<_>>();
    assert_eq!(bits.len(), CHORD.len());
    for (legacy, key) in [
        ("9", "left_stick_click"),
        ("10", "button_a"),
        ("11", "button_b"),
        ("12", "button_x"),
        ("13", "button_y"),
    ] {
        assert_eq!(modifier_mask(legacy), modifier_mask(key));
    }
    assert_eq!(modifier_mask("999"), None);
    let mask =
        modifier_mask("left_bumper").unwrap() | modifier_mask("button_y").unwrap() | (1i64 << 47);
    let m = Edit::Put(s.child(advanced::GYRO_MASK), mask.to_string())
        .apply(&p, 0)
        .unwrap();
    assert_eq!(m.sets[0].rows[0].chord_mask, Some(mask));
    assert_eq!(m.sets[0].rows[0].chord_button, None);
    for q in [
        Edit::Put(s.child("chord_button"), "button_x".into())
            .apply(&m, 0)
            .unwrap(),
        m.write_setting(0, 0, "", "chord_button", "button_x")
            .unwrap(),
    ] {
        assert_eq!(q.sets[0].rows[0].chord_mask, Some(64));
        assert_eq!(q.sets[0].rows[0].chord_button, None);
        assert!(q.text.contains(r#""extra" "a""#));
        assert!(q.text.contains("F, 三, icon.png, extra"));
    }
    let mixed = Profile::parse(m.text.replace(
        "\"extra\" \"a\"",
        r#""extra" "a" "gyro_ratchet_button_mask" "0""#,
    ))
    .unwrap();
    assert!(
        Edit::Put(s.child("chord_button"), "button_x".into())
            .apply(&mixed, 0)
            .is_err()
    );
    assert!(
        mixed
            .write_setting(0, 0, "", "chord_button", "button_x")
            .is_err()
    );
}

#[test]
fn duplicated_structural_blocks_are_never_retimed_or_reordered() {
    let s = Zone::source("button_diamond")
        .node()
        .child("inputs")
        .child("button_a")
        .child("activators");
    let p = Profile::parse(stub("button_diamond", "four_buttons").text.replace(
        "\"activators\" {",
        r#""activators" { "Full_Press" {} "Double_Press" {} } "activators" {"#,
    ))
    .unwrap();
    let a = s.child("Full_Press");
    assert!(a.retime(&p, 0, "Long_Press").is_err());
    assert!(a.swap(&p, 0, &s.child("Double_Press")).is_err());
    assert!(a.enable(&p, 0, false).is_err());
}

/// Exercise native game actions using the declarations embedded by the game.
/// The report contains counts only. Disposable edits never leave memory.
#[test]
fn declared_game_action_round_trip() {
    let Some(dir) = std::env::var_os("SISR_QA_LAYOUT_FIXTURES") else {
        return;
    };
    let mut digital = 0;
    let mut analog = 0;
    let mut declarations = 0;
    let mut sets = 0;
    for rec in std::fs::read_dir(dir).unwrap().flatten() {
        let path = rec.path();
        if path.extension().is_none_or(|s| s != "vdf") {
            continue;
        }
        let raw = std::fs::read_to_string(&path).unwrap();
        let Ok(p) = Profile::parse(raw.clone()) else {
            continue;
        };
        let tree = read(&p.text).unwrap();
        for i in 0..p.base_set_count() {
            let Ok(pre) = layout::preset(&tree, &p, i) else {
                continue;
            };
            let actions = layout::game_actions(&tree, pre);
            if actions.is_empty() {
                continue;
            }
            sets += 1;
            declarations += actions.len();
            for kind in ["Button", "AnalogTrigger", "StickPadGyro"] {
                let Some(action) = actions.iter().find(|a| a.kind == kind) else {
                    continue;
                };
                let sources: &[&str] = match kind {
                    "Button" => &["button_diamond", "switch", "dpad"],
                    "AnalogTrigger" => &["left_trigger", "right_trigger"],
                    _ => &[
                        "right_joystick",
                        "joystick",
                        "left_trackpad",
                        "right_trackpad",
                        "gyro",
                    ],
                };
                for &source in sources {
                    let z = Zone::source(source);
                    let Ok(Some(g)) = z.find(&tree, pre) else {
                        continue;
                    };
                    if matches!(g.text("mode"), "reference" | "disabled") || advanced::menu(g) {
                        continue;
                    }
                    if kind == "Button" {
                        let Some(&key) = layout::inputs(source, g.text("mode")).first() else {
                            continue;
                        };
                        let n = z.node().child("inputs").child(key);
                        let command = action.command();
                        let v = Fire::New(n.clone(), "Full_Press".into())
                            .bind(&p, i, &command, "")
                            .unwrap();
                        let r = read(&v.text).unwrap();
                        let group = n.get(&r, layout::preset(&r, &v, i).unwrap()).unwrap();
                        let raw = group
                            .get("activators")
                            .unwrap()
                            .all("Full_Press")
                            .last()
                            .unwrap()
                            .get("bindings")
                            .unwrap()
                            .text("binding");
                        assert!(raw.split(',').next() == Some(&command));
                        digital += 1;
                    } else {
                        let v = action.route(&p, i, &z).unwrap();
                        let r = read(&v.text).unwrap();
                        let node = z.node().child("gameactions").child(&action.set);
                        assert!(
                            node.value(&r, layout::preset(&r, &v, i).unwrap()) == Some(&action.key)
                        );
                        analog += 1;
                    }
                    break;
                }
            }
        }
        assert!(std::fs::read_to_string(&path).unwrap() == raw);
    }
    println!(
        "game actions: {sets} sets, {declarations} declarations, {digital} button and {analog} analog edits"
    );
}

#[test]
fn resizing_old_ring_keeps_first_sector_and_steam_art() -> Result<()> {
    let p=Profile::parse(r#""controller_mappings" {
        "group" { "id" "42" "mode" "radial_menu"
        "settings" { "touch_menu_scale" "55" "touch_menu_opacity" "85" "touch_menu_button_count" "1" }
        "inputs" { "touch_menu_button_0" { "activators" { "Full_Press" {
        "bindings" { "binding" "key_press U, 123, ghost_010_wpn_0410.png, #232323 #00AD3D" } } } } } }
        "preset" { "id" "0" "name" "Play" "group_source_bindings" { "42" "joystick active" } }
    }"#.into())?;
    let key=Zone::Menu("42".into()).node().child("settings").child("touch_menu_scale");
    let q=Edit::Put(key,"145".into()).apply(&p,0)?;
    let tree=read(&q.text)?;
    let g=layout::by_id(&tree,"42")?;
    assert_eq!(g.get("settings").unwrap().text("touch_menu_scale"),"145");
    let rows=menus::slots(g);
    assert_eq!(rows[0].0,0);
    assert_eq!(menus::command(rows[0].1),Some("key_press U, 123, ghost_010_wpn_0410.png, #232323 #00AD3D"));
    Ok(())
}

#[test]
fn menu_activation_retains_primary_and_guards_conflicts()->Result<()>{
    let mut p=stub("right_joystick","joystick_move");
    for kind in 0..3{
        p=p.virtual_edit(0,kind,0,"newmenu","test")?;
        let tree=read(&p.text)?;
        let id=tree.all("group").filter(|g|advanced::menu(g)).last().unwrap().text("id").to_string();
        let action=|key:&str|Edit::Activate(id.clone(),"right_joystick".into(),key.into());
        let q=action("右肩键").apply(&p,0)?;
        assert_eq!(q.quick_mode(0,"right_joystick").as_deref(),Some("joystick_move"));
        let r=action("左肩键").apply(&q,0)?;
        assert_eq!(r.mode_shift(0,"right_joystick").unwrap().0,"左肩键");
        let t=action("").apply(&r,0)?;
        assert!(t.mode_shift(0,"right_joystick").is_none());
        assert_eq!(t.quick_mode(0,"right_joystick").as_deref(),Some("joystick_move"));
    }
    Ok(())
}

//! Optional developer audit. Exercises controls on synthetic layouts only.
//! No window is shown. Do not use the user's Steam account or save fixtures there.
use super::*;
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::Path};

fn page(u: &Studio, p: &Profile, page: Page) -> Result<List> {
    let root = read(&p.text)?;
    let pre = layout::preset(&root, p, 0)?;
    let mut l = List::default();
    Context {
        u,
        p,
        set: 0,
        root: &root,
        pre,
    }
    .build(&page, &mut l)?;
    Ok(l)
}
fn ops(list: &List) -> impl Iterator<Item = &Op> {
    list.tabs
        .iter()
        .chain(list.rows.iter().flat_map(|r| r.controls.iter()))
        .map(|b| &b.op)
}

// Use a private file beneath the new report directory. The extra round
// trip catches lost duplicate fields and encoding drift on reset, too.
fn reopen(file: &Path, p: &Profile) -> Result<Profile> {
    fs::write(file, &p.text).map_err(|e| e.to_string())?;
    let text = fs::read_to_string(file).map_err(|e| e.to_string())?;
    if text != p.text {
        return Err("VDF text changed during disk round trip".into());
    }
    Profile::parse(text)
}

fn assert_value(p: &Profile, n: &Node, expected: Option<&str>) -> Result<()> {
    let root = read(&p.text)?;
    let pre = layout::preset(&root, p, 0)?;
    if n.value(&root, pre) != expected {
        return Err("VDF value or scope changed".into());
    }
    if p.text.matches(r#""extra" "α" "extra" "β""#).count() != 1
        || !p.text.contains("F, 三, icon.png, extra")
    {
        return Err("other settings changed".into());
    }
    Ok(())
}

// Resolve actual button actions. For numeric prompts use the same conversion
// as Ask::Field. Do not turn a missing control into a synthetic write.
fn controls(u: &Studio, p: &Profile, base: &Node, f: &Field) -> Result<Vec<Edit>> {
    let path = base.child("settings").child(f.key);
    let list = page(u, p, Page::Settings(base.clone()))?;
    let mut edits = Vec::new();
    for op in ops(&list) {
        match op {
            Op::Modify(e @ Edit::Put(n, _)) if n == &path => edits.push(e.clone()),
            Op::To(Page::Choice(n, actual)) if n == &path && actual.label == f.label => {
                let sub = page(u, p, Page::Choice(n.clone(), *actual))?;
                for button in ops(&sub) {
                    if let Op::Modify(e @ Edit::Put(a, _)) = button {
                        if a == n {
                            edits.push(e.clone());
                        }
                    }
                }
            }
            Op::Prompt(Ask::Field(n, actual), _, _) if n == &path && actual.label == f.label => {
                let mut xs = values(actual);
                if actual.key == "gyro_to_joystick_out_min" {
                    xs.push(150);
                }
                for x in xs {
                    let raw = fields::number(actual, &actual.number(x))?;
                    edits.push(Edit::Put(n.clone(), raw));
                }
            }
            _ => {}
        }
    }
    Ok(edits)
}

fn probe(
    u: &Studio,
    p: &Profile,
    node: &Node,
    f: &Field,
    file: &Path,
    sample: Option<&Path>,
) -> Result<Value> {
    let section = node.child("settings");
    let path = section.child(f.key);
    let active = if let Some((key, values)) = f.condition {
        Some(Edit::Put(section.child(key), values[0].to_string()).apply(p, 0)?)
    } else {
        None
    };
    let p = active.as_ref().unwrap_or(p);
    let changes = controls(u, p, node, f)?;
    let mut verified = vec![];
    for change in &changes {
        let Edit::Put(_, value) = change else {
            unreachable!()
        };
        let changed = change.apply(p, 0)?;
        let reopened = reopen(file, &changed)?;
        assert_value(&reopened, &path, Some(value))?;
        let after = page(u, &reopened, Page::Settings(node.clone()))?;
        let unset = ops(&after)
            .find_map(|op| match op {
                Op::Modify(e @ Edit::Delete(dest)) if *dest == path => Some(e),
                _ => None,
            })
            .ok_or("Missing Unset button after reopening")?;
        let removed = reopen(file, &unset.apply(&reopened, 0)?)?;
        assert_value(&removed, &path, None)?;
        if let Some(dir) = sample {
            if value == "150" {
                for (name, contents) in [
                    ("before", &p.text),
                    ("15-percent", &changed.text),
                    ("reset", &removed.text),
                ] {
                    fs::write(dir.join(format!("{name}.vdf")), contents)
                        .map_err(|e| e.to_string())?;
                }
            }
        }
        verified.push(value.parse::<i32>().map_err(|e| e.to_string())?);
    }
    let scale = match f.kind {
        Kind::Slider(n, _, _) => Some(n),
        _ => None,
    };
    Ok(
        json!({"control":!changes.is_empty(),"disk_reset":true,"verified_values":verified,"display_divisor":scale,
      "display_offset":if f.key=="gyro_vertical_horizontal_ratio"{-100}else{0}}),
    )
}

fn masks(u: &Studio, p: &Profile, node: &Node, file: &Path) -> Result<Value> {
    let settings = page(u, p, Page::Settings(node.clone()))?;
    let mut edits = BTreeMap::<String, usize>::new();
    for op in ops(&settings) {
        if let Op::To(next @ (Page::Mask(_) | Page::Modifier(_))) = op {
            let buttons = page(u, p, next.clone())?;
            for action in ops(&buttons) {
                let list = match action {
                    Op::Modify(e) => vec![e.clone()],
                    Op::To(q @ Page::Choice(..)) => {
                        let choice = page(u, p, q.clone())?;
                        ops(&choice)
                            .filter_map(|op| match op {
                                Op::Modify(e) => Some(e.clone()),
                                _ => None,
                            })
                            .collect()
                    }
                    _ => vec![],
                };
                for edit in list {
                    if let Edit::Put(n, v) = &edit {
                        let out = reopen(file, &edit.apply(p, 0)?)?;
                        let (dest, expected) = if n.key() == "chord_button" {
                            (
                                n.parent().child(advanced::GYRO_MASK),
                                layout::modifier_mask(v).ok_or("unknown mask")?.to_string(),
                            )
                        } else {
                            (n.clone(), v.clone())
                        };
                        assert_value(&out, &dest, Some(&expected))?;
                        *edits.entry(n.key().into()).or_default() += 1;
                    }
                }
            }
        }
    }
    Ok(json!(edits))
}

fn commands(u: &Studio, file: &Path) -> Result<Value> {
    let p = stub("button_diamond", "four_buttons");
    let n = Zone::source("button_diamond")
        .node()
        .child("inputs")
        .child("button_a");
    let fire = Fire::New(n.clone(), "Double_Press".into());
    let mut items = BTreeSet::new();
    let mut pages = vec![Page::More(fire.clone())];
    let mut visited = 0;
    while let Some(page_spec) = pages.pop() {
        visited += 1;
        if visited > 32 {
            return Err("cycle in extra command picker".into());
        }
        let more = page(u, &p, page_spec)?;
        for op in ops(&more) {
            match op {
                Op::Modify(Edit::Bind(_, cmd)) => {
                    items.insert(cmd.clone());
                }
                Op::To(
                    sub @ (Page::SetTargets(_)
                    | Page::Extra(..)
                    | Page::Light(..)
                    | Page::Camera(..)
                    | Page::Confirm(..)),
                ) => pages.push(sub.clone()),
                _ => {}
            }
        }
    }
    for (_, cmd) in crate::desktop::mapping_keys::all_choices(0) {
        items.insert(cmd);
    }
    for &(_, cmd, ..) in picker::TABS.iter().take(4).flat_map(|tab| tab.iter()) {
        if !picker::MOUSE_MOTIONS.iter().any(|entry| entry.1 == cmd) {
            items.insert(cmd.to_owned());
        }
    }
    for &(_, cmd, ..) in &picker::MOUSE_MOTIONS {
        items.remove(cmd);
        items.insert(format!("{cmd} 15 32"));
    }
    let path = n
        .child("activators")
        .child("Double_Press")
        .child("bindings")
        .child("binding");
    // Read the optional third argument from the actual detail buttons.
    let pointer = fire.bind(&p, 0, "controller_action MOUSE_POSITION 15 32", "")?;
    let details = page(u, &pointer, Page::Binding(path.clone()))?;
    for op in ops(&details) {
        if let Op::Modify(Edit::Bind(_, cmd)) = op {
            if picker::mouse_parameters(cmd).is_some() {
                items.insert(cmd.clone());
            }
        }
    }
    let mut results = vec![];
    for cmd in items {
        let result = fire
            .bind(&p, 0, &cmd, "")
            .and_then(|out| reopen(file, &out))
            .and_then(|out| assert_value(&out, &path, Some(&format!("{cmd}, , "))));
        results.push(json!({"command":cmd,"round_trip":result.is_ok()}));
    }
    Ok(json!(results))
}

// Start with a real, different behavior (or an unbound input) so that the
// requested button is not the inert "current" marker.
fn select_behavior(u: &Studio, source: &str, mode: &str, file: &Path) -> Result<bool> {
    let p = if mode == "disabled" {
        let active = layout::modes(source)
            .into_iter()
            .find(|m| m.0 != mode)
            .ok_or("empty")?;
        stub(source, active.0)
    } else {
        Profile::parse(r#""controller_mappings" { "preset" { "id" "0" "name" "Play" "group_source_bindings" {} } }"#.into())?
    };
    let zone = Zone::source(source);
    let list = page(u, &p, Page::Modes(zone.clone()))?;
    for op in ops(&list) {
        if let Op::Then(e @ Edit::Mode(_, target), _) = op {
            if target == mode {
                let changed = reopen(file, &e.apply(&p, 0)?)?;
                let root = read(&changed.text)?;
                let pre = layout::preset(&root, &changed, 0)?;
                let result = zone
                    .find(&root, pre)?
                    .map_or("disabled", |g| g.text("mode"));
                return Ok(result == mode);
            }
        }
    }
    Ok(false)
}

// Only test fallback rows already present in an existing layout. The raw
// integer editor does not prove a new field can be added by a normal user.
fn retained_fields(u: &Studio, file: &Path) -> Result<Value> {
    let mut out = BTreeMap::new();
    let source = "switch";
    let node = Zone::source(source).node();
    let p = stub(source, "switches");
    for key in include_str!("../catalog.rs")
        .lines()
        .filter_map(|s| {
            s.trim_start()
                .strip_prefix('"')?
                .split_once('"')
                .map(|p| p.0)
        })
        .filter(|k| catalog::existing(k).is_some())
    {
        let dest = node.child("settings").child(key);
        let q = Edit::Put(dest.clone(), "7".into()).apply(&p, 0)?;
        let rows = page(u, &q, Page::Settings(node.clone()))?;
        for op in ops(&rows) {
            if let Op::Prompt(Ask::Value(n), _, v) = op {
                if n == &dest && v == "7" {
                    let changed = Edit::Put(n.clone(), "8".into()).apply(&q, 0)?;
                    assert_value(&reopen(file, &changed)?, &dest, Some("8"))?;
                    out.insert(key, catalog::existing(key));
                }
            }
        }
    }
    Ok(json!(out))
}

// A sensor group has no face-button inputs. Keep an unrelated face-button
// group to check preservation of metadata and duplicate keys.
fn sample_profile() -> Profile {
    Profile::parse(
        stub("button_diamond", "four_buttons")
            .text
            .replace(
                r#""preset" {"#,
                r#""group" { "id" "43" "mode" "gyro_to_joystick"
        "settings" {}
        "inputs" {}
    }
    "preset" {"#,
            )
            .replace(
                r#""42" "button_diamond active""#,
                r#""42" "button_diamond active" "43" "gyro active""#,
            ),
    )
    .unwrap()
}

fn menus_test(u: &Studio, mode: &str, file: &Path) -> Result<Value> {
    let text = stub("joystick", mode)
        .text
        .replace(r#""42" "joystick active""#, "");
    let p = Profile::parse(text)?;
    let mut links = BTreeMap::<String, bool>::new();
    let mut sizes = vec![];
    let mut center = false;
    for spec in [
        Page::Links("42".into()),
        Page::Menu("42".into()),
        Page::GridSize("42".into()),
    ] {
        if mode == "radial_menu" && matches!(spec, Page::GridSize(_)) {
            continue;
        }
        let rows = page(u, &p, spec)?;
        for op in ops(&rows) {
            if let Op::Modify(e @ Edit::Menu(_, j, cmd, arg)) = op {
                match *cmd {
                    "vmto" => {
                        let changed = e.apply(&p, 0).and_then(|out| reopen(file, &out));
                        let ok = changed.as_ref().is_ok_and(|out| {
                            let Ok(root) = read(&out.text) else {
                                return false;
                            };
                            let Ok(pre) = layout::preset(&root, out, 0) else {
                                return false;
                            };
                            Zone::source(arg).find(&root, pre).is_ok_and(|g| {
                                g.is_some_and(|x| {
                                    x.text("id") == "42"
                                        || x.get("settings")
                                            .is_some_and(|s| s.text("referenced_mode") == "42")
                                })
                            })
                        });
                        links.insert(arg.clone(), ok);
                    }
                    "vmgrid" | "vmcenter" => {
                        let out = reopen(file, &e.apply(&p, 0)?)?;
                        let root = read(&out.text)?;
                        let params = layout::by_id(&root, "42")?
                            .get("settings")
                            .ok_or("No menu settings")?;
                        if *cmd == "vmgrid"
                            && params.text("touch_menu_button_count") == j.to_string()
                        {
                            sizes.push(*j);
                        }
                        if *cmd == "vmcenter" {
                            center = params.text("virtualmenu_center_bound") == "1";
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(json!({"links":links,"sizes":sizes,"center":center}))
}

#[test]
#[ignore = "Explicit local schema export. Use a fresh report directory and an isolated test process."]
fn rendered_setting_routes() {
    let dir = PathBuf::from(
        std::env::var_os("SISR_QA_LAYOUT_REPORT")
            .expect("Set SISR_QA_LAYOUT_REPORT to a scratch directory"),
    );
    let work = dir.join("single-field");
    fs::create_dir(&work).unwrap();
    let file = work.join("one-change.vdf");
    let ui = Studio::new().unwrap();
    let mut cases = vec![];
    let mut menus = BTreeMap::new();
    let mut sources = vec![];
    for &(source, label) in layout::SOURCES {
        let mut modes = vec![];
        for (mode, name) in layout::modes(source) {
            modes.push(json!({"mode":mode,"name":name,"inputs":layout::inputs(source,mode),"selected":select_behavior(&ui,source,mode,&file).unwrap_or(false)}));
            if mode != "disabled" {
                cases.push((
                    source,
                    mode,
                    Zone::source(source).node(),
                    catalog::group(source, mode),
                    stub(source, mode),
                ));
            }
        }
        sources.push(json!({"source":source,"title":label,"modes":modes}));
    }
    for mode in ["radial_menu", "touch_menu", "hotbar"] {
        cases.push((
            "virtual",
            mode,
            Zone::Menu("42".into()).node(),
            catalog::group("", mode),
            stub("joystick", mode),
        ));
        menus.insert(mode, menus_test(&ui, mode, &file).unwrap());
    }
    for (mode, _) in layout::ACTS {
        let node = Zone::source("button_diamond")
            .node()
            .child("inputs")
            .child("button_a")
            .child("activators")
            .child(mode);
        let p = Profile::parse(
            stub("button_diamond", "four_buttons")
                .text
                .replace("Full_Press", mode),
        )
        .unwrap();
        cases.push(("activator", mode, node, catalog::activator(mode), p));
    }
    let mut routes = vec![];
    let mut special = vec![];
    for (source, mode, node, items, p) in cases {
        for f in items {
            assert!(
                hints::field(f.key).is_some(),
                "missing control help for {}",
                f.key
            );
            let sample = if source == "gyro"
                && mode == "gyro_to_joystick"
                && f.key == "gyro_to_joystick_out_min"
            {
                Some(work.as_path())
            } else {
                None
            };
            let fixture = sample.map(|_| sample_profile());
            let result = probe(
                &ui,
                fixture.as_ref().unwrap_or(&p),
                &node,
                &f,
                &file,
                sample,
            )
            .unwrap_or_else(|e| json!({"error":e}));
            routes.push(json!({"source":source,"mode":mode,"key":f.key,"condition":f.condition,"label":f.label,"result":result}));
        }
        if source.ends_with("gyro") || mode == "chord" || mode == "touch_menu" {
            special.push(
                json!({"source":source,"mode":mode,"result":masks(&ui,&p,&node,&file).unwrap()}),
            );
        }
    }
    let base = stub("button_diamond", "four_buttons");
    let mut cursor = vec![];
    for idx in 0..2 {
        let list = page(&ui, &base, Page::Cursor(idx)).unwrap();
        let mut states = vec![];
        for op in ops(&list) {
            if let Op::Then(e @ Edit::Cursor(_, state), _) = op {
                let out = reopen(&file, &e.apply(&base, 0).unwrap()).unwrap();
                if out.cursor()[idx] as usize == *state {
                    states.push(state);
                }
            }
        }
        cursor.push(json!(states));
    }
    let errors = routes
        .iter()
        .filter(|r| r["result"]["control"] != true)
        .count();
    println!(
        "Rendered {} UI field routes. {} require review",
        routes.len(),
        errors
    );
    // Keep explicit values, even unrecognized ones, distinct from omission.
    // Exercise changes at both the root and the group levels, then reopen.
    let preserve_only = ["left_trackpad_mode", "right_trackpad_mode"];
    for value in [
        None,
        Some("0"),
        Some("none"),
        Some("1"),
        Some("2"),
        Some("custom"),
    ] {
        let raw = value.map_or_else(String::new, |s| {
            format!(r#""settings" {{ "left_trackpad_mode" "{s}" "right_trackpad_mode" "{s}" }}"#)
        });
        let initial = stub("button_diamond", "four_buttons")
            .text
            .replacen(
                "\"controller_mappings\" {",
                &format!("\"controller_mappings\" {{ {raw}"),
                1,
            )
            .replacen("\"name\" \"Play\"", &format!("\"name\" \"Play\" {raw}"), 1);
        let p = Profile::parse(initial).unwrap();
        let p = Edit::Cursor(0, 2).apply(&p, 0).unwrap();
        let p = p
            .set_mode_shift(0, "button_diamond", "左肩键", "four_buttons")
            .unwrap();
        let p = reopen(&file, &p).unwrap();
        let tree = read(&p.text).unwrap();
        for target in [&tree, layout::preset(&tree, &p, 0).unwrap()] {
            for key in preserve_only {
                let current = target
                    .get("settings")
                    .and_then(|s| s.get(key))
                    .and_then(|v| v.value.as_deref());
                assert_eq!(current, value, "unexpected change to {key}");
            }
        }
    }
    for field in preserve_only {
        assert!(catalog::preserve_only(field));
        assert!(!routes.iter().any(|item| item["key"] == field));
    }
    let report = json!({"sources":sources,"fields":routes,"mask_pages":special,"menus":menus,
        "preserve_only":preserve_only,
        "retained":retained_fields(&ui,&file).unwrap(),"commands":commands(&ui,&file).unwrap(),
        "cursor":cursor,"special_disk_readback":true,"ms_enabled":crate::motion_ms::enabled()});
    assert!(
        report["commands"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| x["round_trip"] == true)
    );
    assert!(report["sources"].as_array().unwrap().iter().all(|x| {
        x["modes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["selected"] == true)
    }));
    assert!(report["menus"].as_object().unwrap().values().all(|item| {
        item["links"]
            .as_object()
            .unwrap()
            .values()
            .all(|v| v == true)
    }));
    fs::write(
        dir.join("studio-control-routes.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    assert_eq!(
        errors, 0,
        "Missing controls have been saved to studio-control-routes.json"
    );
}

#[test]
fn both_timing_editors_respect_each_activation_without_clipping_existing_macros() {
    for (activation, key, first, last) in [
        ("Full_Press", "repeat_rate", 10, 1000),
        ("Double_Press", "repeat_rate", 10, 1000),
        ("Double_Press", "double_tap_time", 80, 1000),
        ("Double_Press", "delay_end", 0, 100),
        ("Full_Press", "delay_end", 0, 1000),
        ("Double_Press", "delay_start", 0, 1000),
    ] {
        let raw = stub("button_diamond", "four_buttons")
            .text
            .replace("Full_Press", activation)
            .replace(
                "\"extra\" \"a\"",
                "\"extra\" \"a\" \"start_delay\" \"3000\"",
            );
        let p = Profile::parse(raw).unwrap();
        let f = catalog::activator(activation)
            .into_iter()
            .find(|f| f.key == key)
            .unwrap();
        assert_eq!((f.lo, f.hi), (first, last));
        for x in [first - 1, first, (first + last) / 2, last, last + 1] {
            let value = x.to_string();
            let allowed = (first..=last).contains(&x);
            assert_eq!(fields::number(&f, &value).is_ok(), allowed);
            let result = p.write_setting(0, 0, "", key, &value);
            assert_eq!(result.is_ok(), allowed, "{activation} {key} {x}");
            if let Ok(q) = result {
                assert_eq!(
                    q.read_setting(0, 0, "", key).as_deref(),
                    Some(value.as_str())
                );
                if key != "delay_start" {
                    assert_eq!(
                        q.read_setting(0, 0, "", "delay_start").as_deref(),
                        Some("3000")
                    );
                }
            }
        }
    }
}

#[test]
fn neutral_angle_ui_preserves_every_native_step_and_respects_units() {
    for source in ["gyro", "left_gyro"] {
        let find = |mode| {
            catalog::group(source, mode)
                .into_iter()
                .find(|f| f.key == "gyro_neutral")
                .unwrap()
        };
        let angle = find("joystick_move");
        assert_eq!(angle.number(0), "0");
        assert_eq!(angle.number(32767), "90");
        assert_eq!(angle.parse("45").unwrap(), 16384);
        assert!(angle.parse("90.01").is_err());
        assert!(angle.parse("-1").is_err());
        assert_eq!(find("dpad").number(32767), "32767");
        for n in 0..=32767 {
            assert_eq!(angle.parse(&angle.number(n)), Ok(n));
        }
    }
}

#[test]
fn new_input_paths_apply_and_unlink_without_removing_neighboring_bindings() {
    for (source, kind) in [
        ("dpad", 2),
        ("button_diamond", 2),
        ("button_diamond", 1),
        ("dpad", 1),
        ("left_gyro", 0),
        ("left_gyro", 2),
    ] {
        let initial = stub("switch", "switches");
        let menu = initial
            .virtual_edit(0, kind, 0, "newmenu", "Tools")
            .unwrap();
        let linked = menu.link_menu(0, source, 0).unwrap();
        assert_eq!(linked.linked_menu(0, source), Some(0));
        let unlinked = linked.virtual_edit(0, 0, 0, "vmunlink", source).unwrap();
        assert!(unlinked.linked_menu(0, source).is_none());
        assert!(unlinked.text.contains("F, 三, icon.png, extra"));
    }
    assert!(!layout::menu_source("gyro", "hotbar"));
    assert!(!layout::can_create_menu("left_gyro", "radial_menu"));
    assert!(!layout::can_create_menu("button_diamond", "touch_menu"));
    for src in ["button_diamond", "dpad"] {
        assert!(layout::can_create_menu(src, "hotbar"));
    }
}

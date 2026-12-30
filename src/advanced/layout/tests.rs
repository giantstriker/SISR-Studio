use super::*;

fn sample() -> Profile {
    Profile::parse(r##""controller_mappings" {
        "group" { "id" "1" "mode" "trigger"
           "inputs" { "click" { "activators" { "Full_Press" {
             "bindings" { "binding" "key_press Q, old, icon.png, other" "binding" "key_press T, keep, file.png, extra" }
             "settings" { "toggle" "1" "toggle" "0" "future" "abc" }
           } "Full_Press" { "bindings" { "binding" "key_press Z" } } } } }
           "settings" { "output_trigger" "1" }
        }
        "preset" { "id" "0" "name" "Play" "group_source_bindings" { "1" "left_trigger active" } }
        "actions" { "Play" { "AnalogTrigger" { "fire" "#Fire" } "Button" { "go" "Go" } } }
        "localization" { "english" { "Fire" "Fire weapon" } }
    }"##.into()).unwrap()
}

fn trigger() -> Zone {
    Zone::source("左扳机")
}
fn click() -> Node {
    trigger()
        .node()
        .child("inputs")
        .child("click")
        .child("activators")
}

#[test]
fn only_requested_occurrence_changes() {
    let p = sample();
    let field = click()
        .child("full_press")
        .child("settings")
        .at("toggle", 1);
    let out = field.put(&p, 0, "1").unwrap();
    assert_eq!(
        out.text,
        p.text.replace("\"toggle\" \"0\"", "\"toggle\" \"1\"")
    );
    assert!(field.put(&out, 0, "1").unwrap().text == out.text);
    let b = click()
        .child("Full_Press")
        .child("bindings")
        .at("binding", 1);
    let out = Fire::Replace(b).bind(&p, 0, "key_press E", "").unwrap();
    assert_eq!(out.text, p.text.replace("key_press T", "key_press E"));
    let out = field.remove(&p, 0).unwrap();
    assert_eq!(out.text, p.text.replace("\"toggle\" \"0\"", ""));
    assert!(field.remove(&out, 0).is_err());
    assert!(Zone::Preset.node().child("id").put(&p, 0, "123").is_err());
    assert!(
        trigger()
            .node()
            .child("settings")
            .put(&p, 0, "corrupt")
            .is_err()
    );
}

#[test]
fn soft_pull_full_pull_and_analog_are_independent() {
    let p = sample();
    let soft = trigger().node().child("inputs").child("edge");
    let a = Fire::New(soft.clone(), "Full_Press".into())
        .bind(&p, 0, "key_press B", "轻按")
        .unwrap();
    let b = Fire::New(soft.clone(), "Full_Press".into())
        .bind(&a, 0, "key_press C", "")
        .unwrap();
    let act = soft.child("activators").at("Full_Press", 1);
    let c = Fire::Extra(act.clone())
        .bind(&b, 0, "key_press D", "")
        .unwrap();
    let d = act
        .child("settings")
        .child("cycle")
        .put(&c, 0, "1")
        .unwrap();
    let e = act
        .child("settings")
        .child("activator_invert_input")
        .put(&d, 0, "1")
        .unwrap();
    let f = trigger()
        .node()
        .child("settings")
        .child("output_trigger")
        .put(&e, 0, "2")
        .unwrap();
    let root = read(&f.text).unwrap();
    let pre = preset(&root, &f, 0).unwrap();
    let act = act.get(&root, pre).unwrap();
    assert_eq!(act.get("bindings").unwrap().all("binding").count(), 2);
    assert_eq!(act.get("settings").unwrap().text("cycle"), "1");
    assert_eq!(
        act.get("settings").unwrap().text("activator_invert_input"),
        "1"
    );
    assert_eq!(
        trigger()
            .node()
            .child("settings")
            .child("output_trigger")
            .value(&root, pre),
        Some("2")
    );
    assert!(f.text.contains("key_press Q, old, icon.png, other"));
    assert_eq!(
        click().get(&root, pre).unwrap().all("Full_Press").count(),
        2
    );
}

#[test]
fn disabled_chord_and_order_survive_transfer() {
    let p = sample();
    let a = click().child("Full_Press");
    let b = click().at("Full_Press", 1);
    let q = a.swap(&p, 0, &b).unwrap();
    assert!(q.text.find("key_press Z") < q.text.find("key_press Q"));
    let r = b.enable(&q, 0, false).unwrap();
    assert_eq!(r.sets[0].rows.len(), 1);
    let s = trigger()
        .node()
        .child("inputs")
        .child("click")
        .child("disabled_activators")
        .child("Full_Press")
        .enable(&r, 0, true)
        .unwrap();
    let t = b.retime(&s, 0, "chord").unwrap();
    assert!(t.text.contains("gyro_ratchet_button_mask"));
    assert!(t.text.contains("\"future\" \"abc\""));
    assert_eq!(t.sets[0].rows.len(), 3);
}

#[test]
fn shared_groups_and_existing_layers_are_isolated() {
    let mut p = sample();
    let layer = r#""preset" { "id" "3" "parent_preset" "0" "group_source_bindings" { "1" "left_trigger active" } }"#;
    p.text.insert_str(p.text.len() - 1, layer);
    let q = trigger()
        .node()
        .child("settings")
        .child("edge_binding_radius")
        .put(&p, 0, "10000")
        .unwrap();
    assert!(q.text.contains(layer));
    assert!(q.text.contains("\"2\" \"left_trigger active\""));
    let root = read(&q.text).unwrap();
    assert!(
        by_id(&root, "1")
            .unwrap()
            .get("settings")
            .unwrap()
            .get("edge_binding_radius")
            .is_none()
    );
    assert_eq!(
        by_id(&root, "2")
            .unwrap()
            .get("settings")
            .unwrap()
            .text("edge_binding_radius"),
        "10000"
    );
}

#[test]
fn native_game_actions_are_scoped_to_their_preset() {
    let p = sample();
    let root = read(&p.text).unwrap();
    let native = game_actions(&root, preset(&root, &p, 0).unwrap());
    assert_eq!(native.len(), 2);
    assert_eq!(native[0].command(), "game_action Play go");
    assert_eq!(native[1].label, "Fire weapon");
    assert!(native[1].route(&p, 0, &Zone::source("joystick")).is_err());
    let bound = native[1].route(&p, 0, &trigger()).unwrap();
    assert!(bound.text.contains("\"Play\" \"fire\""));
    assert!(bound.text.contains("\"virtual_mode\" \"1\""));
}

#[test]
fn alternate_activator_is_private_even_when_modifier_shared() {
    let p=Profile::parse(r##""controller_mappings" {
      "group" { "id" "0" "mode" "switches" "inputs" { "left_bumper" { "activators" {
        "Full_Press" { "bindings" { "binding" "mode_shift joystick 2, hint, icon" } }
      } } } }
      "group" { "id" "2" "mode" "dpad" }
      "preset" { "id" "0" "group_source_bindings" { "0" "switch active" "2" "joystick active modeshift" } }
      "preset" { "id" "1" "group_source_bindings" { "0" "switch active" "2" "joystick active modeshift" } }
    }"##.into()).unwrap();
    let z = Zone::Source("joystick".into(), true);
    let q = z
        .node()
        .child("settings")
        .child("layout")
        .put(&p, 0, "3")
        .unwrap();
    assert!(q.text.contains("mode_shift joystick 3, hint, icon"));
    assert!(q.text.contains("mode_shift joystick 2, hint, icon"));
    assert_eq!(q.mode_shift(0, "joystick").unwrap().1, "dpad");
    assert_eq!(q.mode_shift(1, "joystick").unwrap().1, "dpad");
    let root = read(&q.text).unwrap();
    assert!(by_id(&root, "2").unwrap().get("settings").is_none());
}

#[test]
fn compact_add_and_structured_editor_resolve_the_same_physical_input() {
    let p = Profile::parse(
        r#""controller_mappings" {
        "group" { "id" "1" "mode" "trigger" "inputs" {
            "soft_pull" { "activators" { "Full_Press" { "bindings" { "binding" "key_press V" } } } }
        } }
        "group" { "id" "2" "mode" "dpad" }
        "group" { "id" "3" "mode" "four_buttons" }
        "preset" { "id" "0" "group_source_bindings" {
            "1" "left_trigger active" "2" "button_diamond active" "3" "dpad active"
        } }
    }"#
        .into(),
    )
    .unwrap();
    let p = p.add(0, "左扳机", 0, "key_press X").unwrap();
    let p = p.add(0, "方向上", 0, "key_press B").unwrap();
    let p = p.add(0, "上方键", 0, "key_press A").unwrap();
    for (source, input, command) in [
        ("dpad", "button_y", "key_press B"),
        ("button_diamond", "dpad_north", "key_press A"),
        ("left_trigger", "soft_pull", "key_press V"),
        ("left_trigger", "click", "key_press X"),
    ] {
        let n = Zone::source(source)
            .node()
            .child("inputs")
            .child(input)
            .child("activators")
            .child("Full_Press")
            .child("bindings")
            .child("binding");
        let root = read(&p.text).unwrap();
        assert_eq!(
            n.value(&root, preset(&root, &p, 0).unwrap())
                .unwrap()
                .split(',')
                .next(),
            Some(command)
        );
    }
    assert_eq!(
        p.sets[0]
            .rows
            .iter()
            .filter(|b| b.source == "左扳机")
            .count(),
        1
    );
    assert_eq!(
        p.sets[0]
            .rows
            .iter()
            .filter(|b| b.source == "左扳机软拉")
            .count(),
        1
    );
}

#[test]
fn reject_ambiguous_groups_but_keep_duplicate_activators_and_raw_metadata() {
    let p = sample();
    let q = Profile::parse(p.text.replace(
        "\"output_trigger\" \"1\"",
        "\"output_trigger\" \"1\" } \"settings\" { \"output_trigger\" \"2\"",
    ))
    .unwrap();
    let field = trigger().node().child("settings").child("output_trigger");
    assert!(field.put(&q, 0, "0").is_err());
    let q = Profile::parse(p.text.replace(
        "\"left_trigger active\"",
        "\"left_trigger active\" \"1\" \"left_trigger inactive\"",
    ))
    .unwrap();
    assert!(field.put(&q, 0, "0").is_err());
    assert_eq!(
        component(
            "key_press W, walk, item.png, custom, extra",
            2,
            "ghost_010_wpn_0070.png"
        )
        .unwrap(),
        "key_press W, walk, ghost_010_wpn_0070.png, custom, extra"
    );
    assert!(component("key_press F", 2, "bad,name.png").is_err());
}

#[test]
fn switching_and_reusing_virtual_menus_preserves_unrelated_settings() {
    let p = sample()
        .virtual_edit(0, 0, 0, "newmenu", "操作菜单")
        .unwrap();
    let p = p.virtual_edit(0, 0, 0, "vmcenter", "").unwrap();
    let p = p.virtual_edit(0, 0, 4, "vmpick", "key_press F").unwrap();
    let p = p
        .link_menu(0, "joystick", 0)
        .unwrap()
        .link_menu(0, "right_joystick", 0)
        .unwrap();
    let q = p.virtual_edit(0, 0, 0, "vmrename", "菜单 B").unwrap();
    assert!(q.text.contains("\"name\" \"菜单 B\""));
    assert!(q.text.contains("\"virtualmenu_center_bound\" \"1\""));
    assert_eq!(q.text.matches("\"referenced_mode\"").count(), 2);
    let q = q.virtual_edit(0, 0, 0, "vmunlink", "joystick").unwrap();
    assert!(q.virtual_edit(0, 0, 0, "vmdel", "").is_err());
    assert_eq!(q.linked_menu(0, "right_joystick"), Some(0));
    let q = q
        .virtual_edit(0, 0, 0, "vmunlink", "right_joystick")
        .unwrap();
    let q = q.virtual_edit(0, 0, 0, "vmdel", "").unwrap();
    assert!(q.menus().is_empty());
    assert!(!q.text.contains("\"referenced_mode\""));
    assert!(q.text.contains("key_press Q, old, icon.png, other"));
}

#[test]
fn creating_a_shift_never_activates_dormant_mouse_or_stick_mappings() {
    let p = Profile::parse(
        r#""controller_mappings" {
        "group" { "id" "4" "mode" "gyro_to_mouse" "settings" { "sensitivity" "457" } }
        "group" { "id" "5" "mode" "joystick_move" }
        "group" { "id" "6" "mode" "dpad" "inputs" { "dpad_north" {} } }
        "preset" { "id" "0" "name" "Play" "group_source_bindings" {
            "4" "gyro inactive" "5" "joystick inactive" "6" "joystick inactive"
        } }
    }"#
        .into(),
    )
    .unwrap();
    let q = p
        .set_mode_shift(0, "gyro", "左肩键", "gyro_to_mouse")
        .unwrap()
        .set_mode_shift(0, "joystick", "左肩键", "joystick_move")
        .unwrap();
    for item in [&q, &q.set_mode_shift(0, "gyro", "", "").unwrap()] {
        let root = read(&item.text).unwrap();
        let pre = preset(&root, item, 0).unwrap();
        for name in ["gyro", "joystick"] {
            let base = Zone::source(name).find(&root, pre).unwrap().unwrap();
            assert_eq!(base.text("mode"), "dpad");
            assert!(base.get("inputs").unwrap().children.is_empty());
        }
        assert!(
            item.text
                .contains(r#""4" "gyro inactive" "5" "joystick inactive" "6" "joystick inactive""#)
        );
    }
}

#[test]
fn shift_sources_and_modifiers_can_be_added_edited_and_removed_on_blank_presets() {
    let p = Profile::parse(
        r#""controller_mappings" { "preset" { "id" "0" "name" "Default" } }"#.into(),
    )
    .unwrap();
    let mut tested = 0;
    for &(source, _) in SOURCES {
        if !shiftable(source) {
            assert!(p.set_mode_shift(0, source, "左肩键", "dpad").is_err());
            continue;
        }
        let mode = if source.ends_with("_trigger") {
            "trigger"
        } else {
            "dpad"
        };
        for &key in MODIFIERS {
            let s = p
                .set_mode_shift(0, source, key, mode)
                .unwrap_or_else(|e| panic!("{source} with {key} {e}"));
            let shift = Zone::Source(source.into(), true);
            let field = shift.node().child("settings").child(if mode == "trigger" {
                "edge_binding_radius"
            } else {
                "deadzone"
            });
            let adjusted = field.put(&s, 0, "1024").unwrap();
            let root = read(&adjusted.text).unwrap();
            let pre = preset(&root, &adjusted, 0).unwrap();
            assert_eq!(field.value(&root, pre), Some("1024"));
            assert!(
                adjusted.mode_shift(0, source).is_some(),
                "{source} {key} {}",
                s.text
            );
            let off = adjusted.set_mode_shift(0, source, "", "").unwrap();
            assert!(!off.text.contains("mode_shift "), "{source} {key}");
            assert!(!off.text.contains("active modeshift"));
            tested += 1;
        }
    }
    println!("shift routing {tested} scenarios");
    assert_eq!(tested, 11 * MODIFIERS.len());
}

#[test]
fn linked_menu_survives_relink_from_each_supported_source() {
    let p = sample().virtual_edit(0, 0, 0, "newmenu", "Menu A").unwrap();
    for &(source, _) in SOURCES {
        if !menu_source(source, "radial_menu") {
            continue;
        }
        let s = p.link_menu(0, source, 0).unwrap();
        let s = s.virtual_edit(0, 0, 0, "vmunlink", source).unwrap();
        assert!(s.linked_menu(0, source).is_none());
        let back = s.link_menu(0, source, 0).unwrap();
        assert_eq!(back.linked_menu(0, source), Some(0));
        assert_eq!(back.menus().len(), 1);
    }
}

#[test]
fn grid_resize_never_discards_commands_or_unknown_children() {
    let p = sample()
        .virtual_edit(0, 1, 0, "newmenu", "Inventory")
        .unwrap();
    let mut q = p.clone();
    for &size in super::super::menus::TOUCH_SIZES {
        q = q.virtual_edit(0, 0, size, "vmgrid", "").unwrap();
        assert_eq!(q.menus()[0].1.len(), size);
    }
    assert!(q.virtual_edit(0, 0, 0, "vmadd", "").is_err());
    assert!(q.virtual_edit(0, 0, 14, "vmgrid", "").is_err());
    let filled = q.virtual_edit(0, 0, 15, "vmpick", "key_press N").unwrap();
    assert!(filled.virtual_edit(0, 0, 13, "vmgrid", "").is_err());
    assert!(filled.text.contains("key_press N"));
    let moved = filled.virtual_edit(0, 0, 15, "vmup", "").unwrap();
    assert!(moved.menus()[0].1[14].contains("key_press N"));
    assert_eq!(
        q.virtual_edit(0, 0, 4, "vmgrid", "").unwrap().menus()[0]
            .1
            .len(),
        4
    );
    let unknown = Profile::parse(q.text.replace(
        "\"touch_menu_button_15\" {",
        "\"touch_menu_button_15\" { \"future\" \"kept\" ",
    ))
    .unwrap();
    assert!(unknown.virtual_edit(0, 0, 2, "vmgrid", "").is_err());
}

#[test]
fn shifted_references_do_not_destroy_the_menu_or_its_normal_behavior() {
    let p = sample()
        .virtual_edit(0, 0, 0, "newmenu", "Hold Menu")
        .unwrap();
    let menu = read(&p.text)
        .unwrap()
        .all("group")
        .last()
        .unwrap()
        .text("id")
        .to_string();
    let p = p
        .set_quick_mode(0, "right_joystick", "joystick_mouse")
        .unwrap();
    let p = p
        .shift_to_menu(0, "right_joystick", "左肩键", &menu)
        .unwrap();
    assert_eq!(p.quick_mode(0, "right_joystick").unwrap(), "joystick_mouse");
    assert_eq!(
        p.mode_shift(0, "right_joystick").unwrap(),
        ("左肩键".into(), "Hold Menu".into())
    );
    assert!(p.virtual_edit(0, 0, 0, "vmdel", "").is_err());
    assert!(
        p.set_mode_shift(0, "right_joystick", "右肩键", "dpad")
            .is_err()
    );
    let rebound = p.rebind_shift(0, "right_joystick", "右肩键").unwrap();
    assert_eq!(
        rebound.mode_shift(0, "right_joystick").unwrap(),
        ("右肩键".into(), "Hold Menu".into())
    );
    assert_eq!(p.sets[0].shifts[0].id, rebound.sets[0].shifts[0].id);
    assert_eq!(rebound.text.matches("mode_shift right_joystick").count(), 1);
    let q = rebound.set_mode_shift(0, "right_joystick", "", "").unwrap();
    assert!(!q.text.contains("mode_shift "));
    assert!(!q.text.contains("\"referenced_mode\""));
    assert_eq!(q.menus()[0].0, "Hold Menu");
    assert_eq!(q.quick_mode(0, "right_joystick").unwrap(), "joystick_mouse");
    assert!(
        q.virtual_edit(0, 0, 0, "vmdel", "")
            .unwrap()
            .menus()
            .is_empty()
    );
}

#[test]
fn legacy_direct_links_and_legacy_names_remain_valid() {
    let p=Profile::parse(r#""controller_mappings" {
        "group" { "id" "2" "mode" "radial_menu"
            "inputs" { "touch_menu_button_7" { "extra" "kept" } }
            "settings" { "virtual_menu_name" "Old" }
        }
        "preset" { "id" "0" "group_source_bindings" { "2" "left_trackpad active" } }
        "preset" { "id" "1" "parent_preset" "0" "group_source_bindings" { "2" "left_trackpad inactive" } }
    }"#.into()).unwrap();
    let p = p.virtual_edit(0, 0, 0, "vmrename", "Label").unwrap();
    assert!(p.text.contains("\"virtual_menu_name\" \"Label\""));
    let q = p
        .virtual_edit(0, 0, 0, "vmunlink", "left_trackpad")
        .unwrap();
    assert!(q.virtual_edit(0, 0, 0, "vmdel", "").is_err());
    let restored = q.link_menu(0, "left_trackpad", 0).unwrap();
    assert_eq!(p.text, restored.text);
}

#[test]
fn hotbar_grid_keeps_other_modes_and_gyro_touch_menu_uses_an_independent_reference() {
    let original = sample();
    let p = original
        .virtual_edit(0, 2, 0, "newmenu", "Quick slots")
        .unwrap();
    let q = p.virtual_edit(0, 0, 9, "vmgrid", "").unwrap();
    assert_eq!(q.menus()[0].1.len(), 9);
    let q = q.link_menu(0, "left_trackpad", 0).unwrap();
    assert_eq!(q.linked_menu(0, "left_trackpad"), Some(0));
    assert!(q.link_menu(0, "gyro", 0).is_err());
    let q = q.create_linked_menu(0, "gyro", 1, "Tilt").unwrap();
    assert_eq!(q.linked_menu(0, "gyro"), Some(1));
    assert_eq!(q.linked_menu(0, "left_trackpad"), Some(0));
    let r = read(&q.text).unwrap();
    let g = r.all("group").find(|g| g.text("name") == "Tilt").unwrap();
    let key = Zone::Menu(g.text("id").into())
        .node()
        .child("settings")
        .child("gyro_ratchet_button_mask");
    let q = key.put(&q, 0, "140737488355456").unwrap();
    let r = read(&q.text).unwrap();
    assert_eq!(
        key.value(&r, preset(&r, &q, 0).unwrap()),
        Some("140737488355456")
    );
    assert_eq!(q.text.matches("140737488355456").count(), 1);
    let p = q.virtual_edit(0, 1, 0, "vmunlink", "gyro").unwrap();
    assert_eq!(p.linked_menu(0, "left_trackpad"), Some(0));
    assert_eq!(p.linked_menu(0, "gyro"), None);
    assert_eq!(p.menus().len(), 2);
}

#[test]
fn shifted_triggers_keep_normal_outputs_and_the_other_side_intact() {
    let base = sample();
    let mut p = base.clone();
    let original = |v: &Profile| {
        let tree = read(&v.text).unwrap();
        let g = trigger()
            .find(&tree, preset(&tree, v, 0).unwrap())
            .unwrap()
            .unwrap();
        v.text[g.span.clone()].to_owned()
    };
    for (s, soft, full) in [
        ("left_trigger", "key_press W", "key_press A"),
        ("right_trigger", "key_press S", "key_press D"),
    ] {
        assert!(p.set_mode_shift(0, s, "左肩键", "dpad").is_err());
        p = p.set_mode_shift(0, s, "左肩键", "trigger").unwrap();
        let z = Zone::Source(s.into(), true);
        for (slot, key) in [("edge", soft), ("click", full)] {
            p = Fire::New(z.node().child("inputs").child(slot), "Full_Press".into())
                .bind(&p, 0, key, "")
                .unwrap();
        }
        let root = read(&p.text).unwrap();
        let pre = preset(&root, &p, 0).unwrap();
        assert_eq!(
            Zone::source(s)
                .find(&root, pre)
                .unwrap()
                .unwrap()
                .text("mode"),
            "trigger"
        );
        let a = z.find(&root, pre).unwrap().unwrap();
        let body = &p.text[a.span.clone()];
        assert!(body.contains(soft) && body.contains(full));
        assert_eq!(original(&p), original(&base));
        assert!(p.text.contains(&format!("mode_shift {s} {}", a.text("id"))));
    }
    p = p.rebind_shift(0, "right_trigger", "右肩键").unwrap();
    p = Profile::parse(p.text).unwrap();
    assert_eq!(p.sets[0].shifts.len(), 2);
    assert_eq!(
        p.mode_shift(0, "left_trigger"),
        Some(("左肩键".into(), "trigger".into()))
    );
    assert_eq!(
        p.mode_shift(0, "right_trigger"),
        Some(("右肩键".into(), "trigger".into()))
    );
    p = p.set_mode_shift(0, "left_trigger", "", "").unwrap();
    assert!(p.text.contains("key_press S") && p.text.contains("key_press D"));
    assert!(!p.text.contains("key_press W") && !p.text.contains("mode_shift left_trigger"));
    p = p.set_mode_shift(0, "right_trigger", "", "").unwrap();
    assert_eq!(original(&p), original(&base));
    assert!(p.sets[0].shifts.is_empty());
    assert!(!p.text.contains("active modeshift") && !p.text.contains("mode_shift "));
}

#[test]
fn shift_mode_button_keeps_other_commands_and_times_when_changing_menus() {
    let profile = Profile::parse(r#""controller_mappings" {
      "group" { "id" "0" "mode" "switches" "inputs" { "left_bumper" { "activators" {
        "Long_Press" { "bindings" { "binding" "mode_shift joystick 2, hint, icon" "binding" "key_press K" }
          "settings" { "long_press_time" "421" "user_setting" "ok" } }
      } } } }
      "group" { "id" "1" "mode" "joystick_move" }
      "group" { "id" "2" "mode" "dpad"
        "inputs" { "dpad_north" { "activators" { "Full_Press" { "bindings" { "binding" "key_press B" } } } } }
        "settings" { "deadzone" "4521" "future" "keep" } }
      "group" { "id" "3" "mode" "radial_menu" "name" "Shared" }
      "group" { "id" "4" "mode" "touch_menu" "name" "Shared" }
      "preset" { "id" "0" "group_source_bindings" { "0" "switch active" "1" "joystick active" "2" "joystick active modeshift" } }
      "preset" { "id" "1" "group_source_bindings" { "0" "switch active" "1" "joystick active" "2" "joystick active modeshift" } }
    }"#.into()).unwrap();
    let zone = Zone::Source("joystick".into(), true);
    let linked = zone
        .retarget_shift(&profile, 0, "reference", Some("3"))
        .unwrap();
    let other = zone
        .retarget_shift(&linked, 0, "reference", Some("4"))
        .unwrap();
    assert_eq!(
        other.text,
        zone.retarget_shift(&other, 0, "reference", Some("4"))
            .unwrap()
            .text
    );
    assert!(other.text.contains(r#""referenced_mode" "4""#));
    let shifted = zone
        .retarget_shift(&other, 0, "joystick_mouse", None)
        .unwrap();
    let restored = zone.retarget_shift(&shifted, 0, "dpad", None).unwrap();
    for p in [&linked, &other, &shifted, &restored] {
        assert_eq!(p.sets[1].shifts[0].id, "2");
        assert_ne!(p.sets[0].shifts[0].id, "2");
        assert_eq!(p.sets[1].shifts[0].mode, "dpad");
        for group in &p.sets {
            assert_eq!(group.shifts[0].modifiers, vec!["左肩键"]);
        }
        for value in [
            "key_press K",
            "key_press B",
            "hint, icon",
            r#""long_press_time" "421""#,
            r#""future" "keep""#,
        ] {
            assert_eq!(p.text.matches(value).count(), 2, "{value}");
        }
        assert_eq!(p.menus().len(), 2);
        assert_eq!(
            p.quick_mode(0, "joystick").as_deref(),
            Some("joystick_move")
        );
    }
    assert!(!restored.text.contains("referenced_mode"));
    assert_eq!(restored.sets[0].shifts[0].mode, "dpad");
    assert!(
        zone.retarget_shift(&restored, 0, "reference", Some("1"))
            .is_err()
    );
}

#[test]
fn shift_mode_button_never_changes_an_ordinary_source_or_a_direct_menu() {
    let p=Profile::parse(r#""controller_mappings" {
      "group" { "id" "0" "mode" "switches" "inputs" { "left_bumper" { "activators" {
        "Full_Press" { "bindings" { "binding" "mode_shift joystick 2" } }
      } } } }
      "group" { "id" "1" "mode" "joystick_move" }
      "group" { "id" "2" "mode" "radial_menu" "name" "Keep me" "settings" { "option" "keep" } }
      "preset" { "id" "0" "group_source_bindings" { "0" "switch active" "1" "joystick active" "2" "joystick active modeshift" } }
    }"#.into()).unwrap();
    let zone = Zone::Source("joystick".into(), true);
    assert!(
        Zone::source("joystick")
            .retarget_shift(&p, 0, "dpad", None)
            .is_err()
    );
    assert!(zone.retarget_shift(&p, 0, "disabled", None).is_err());
    let out = zone.retarget_shift(&p, 0, "dpad", None).unwrap();
    assert_eq!(out.menus().len(), 1);
    assert_eq!(out.text.matches("Keep me").count(), 1);
    assert_eq!(out.text.matches(r#""option" "keep""#).count(), 1);
    assert_ne!(out.sets[0].shifts[0].id, "2");
    assert_eq!(out.sets[0].shifts[0].mode, "dpad");
    assert_eq!(out.sets[0].shifts[0].modifiers, vec!["左肩键"]);
    assert_eq!(
        out.quick_mode(0, "joystick").as_deref(),
        Some("joystick_move")
    );
}

//! Pointer-driven coverage. The caller owns a disposable in-memory Editor,
//! a detached file and a guard restoring the previous document and history.
use super::*;

const DEMO: &str = r##""controller_mappings"
{
    "controller_type" "controller_xbox360"
    "settings" { "left_trackpad_mode" "0" "right_trackpad_mode" "none" }
    "group" { "id" "9" "mode" "trigger"
        "inputs" { "click" { "activators" { "Full_Press" {
            "bindings" { "binding" "key_press E, full, kept.png, other" }
            "settings" { "toggle" "1" }
        } } } }
        "settings" { "output_trigger" "1" "edge_binding_radius" "9000" }
    }
    "group" { "id" "10" "mode" "four_buttons"
        "inputs" { "button_a" { "activators" { "Full_Press" {
            "bindings" { "binding" "key_press Q, first, kept.png, extra" }
        } } } }
    }
    "group" { "id" "11" "mode" "gyro_to_joystick_deflection"
        "settings" { "gyro_to_joystick_out_min" "140" }
    }
    "group" { "id" "12" "mode" "joystick_move" "settings" { "deadzone_enable_type" "2" "deadzone_adv_settings" "1" } }
    "preset" { "id" "0" "name" "Play"
        "settings" { "left_trackpad_mode" "1" "right_trackpad_mode" "2" }
        "group_source_bindings" { "9" "left_trigger active" "10" "button_diamond active"
        "11" "gyro active" "12" "right_joystick active" }
    }
    "actions" { "Play" {
        "Button" { "jump" "Jump" }
        "AnalogTrigger" { "fire" "Fire" }
    } }
    "preset" { "id" "6" "name" "ExistingLayer" "parent_preset" "0" "group_source_bindings" { "9" "left_trigger active" } }
}"##;

pub(super) fn verify(
    w: &Studio,
    state: &Rc<RefCell<Editor>>,
    sample: &Path,
    resize: &impl Fn(i32, i32),
    redraw: &impl Fn(),
    click: &impl Fn(f32, f32),
    shot: &impl Fn(&str) -> Result<(), Box<dyn std::error::Error>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut demo = Editor::from_profile(sample, Profile::parse(DEMO.to_owned())?);
    demo.origin = Origin::Local(sample.to_owned());
    demo.path = None;
    state.replace(demo);
    state.borrow().draw(w, 0);
    redraw();
    let act = |id: &str| w.invoke_operate(id.into(), 0);
    let has = |id: &str| w.get_tiles().iter().any(|t| t.action == id);
    let tap = |id: &str| {
        assert!(!has("native"), "Steam launcher still visible");
        let t = w
            .get_tiles()
            .iter()
            .filter(|t| t.action == id)
            .last()
            .unwrap_or_else(|| {
                panic!(
                    "Missing layout control {id}, status {}, actions {:?}",
                    w.get_status(),
                    w.get_tiles()
                        .iter()
                        .filter(|t| t.action.starts_with("le:"))
                        .map(|t| (t.action, t.label))
                        .collect::<Vec<_>>()
                )
            });
        click((t.x + t.w / 2) as f32, (t.y + t.h / 2) as f32);
    };
    let snapshot = || state.borrow().profile.text.clone();
    let marker = |name: &str| {
        let translated = crate::i18n::tr(name);
        // Inline labels are translated by Slint when painted. Verbatim
        // labels are already localized when the row is assembled.
        w.get_tiles().iter().any(|t| {
            if t.verbatim {
                t.label == translated
            } else {
                t.label == name && crate::i18n::tr(&t.label) == translated
            }
        })
    };
    let inspect = || {
        let buttons = w
            .get_tiles()
            .iter()
            .filter(|t| t.action.starts_with("le:"))
            .collect::<Vec<_>>();
        assert!(!buttons.is_empty());
        for (i, t) in buttons.iter().enumerate() {
            assert!(
                t.x >= 0
                    && t.y >= 0
                    && t.w >= 25
                    && t.h >= 25
                    && t.x + t.w <= w.get_frame_w()
                    && t.y + t.h <= w.get_frame_h(),
                "layout bounds {}",
                t.action
            );
            for b in &buttons[..i] {
                assert!(
                    b.x + b.w <= t.x || t.x + t.w <= b.x || b.y + b.h <= t.y || t.y + t.h <= b.y,
                    "overlap {} {}",
                    t.action,
                    b.action
                );
            }
        }
        assert!(!has("native"));
    };
    // Compare several independently named sets side by side, including
    // duplicate names, a shift, simultaneous outputs and a non-default press.
    let base = DEMO.replace("\"group\" { \"id\" \"9\"", r#"
      "group" { "id" "20" "mode" "four_buttons" "inputs" {
          "button_a" { "activators" {
              "Full_Press" { "bindings" { "binding" "xinput_button A, , " } }
              "Long_Press" { "bindings" { "binding" "key_press SPACE, , " } }
          } }
          "button_b" { "activators" { "Full_Press" { "bindings" { "binding" "key_press ESCAPE, , " } } } }
          "button_x" { "activators" { "Full_Press" { "bindings" { "binding" "key_press R, , " } } } }
      } }
      "group" { "id" "21" "mode" "four_buttons" "inputs" {
          "button_a" { "activators" { "Full_Press" { "bindings" {
              "binding" "key_press LEFT_SHIFT, , " "binding" "key_press W, , " } } } }
          "button_y" { "activators" { "Double_Press" { "bindings" { "binding" "mouse_button LEFT, , " } } } }
      } }
      "preset" { "id" "1" "name" "Default" "group_source_bindings" { "20" "button_diamond active" "9" "left_trigger active" } }
      "preset" { "id" "2" "name" "Racing" "group_source_bindings" { "21" "button_diamond active" "12" "right_joystick active" } }
      "group" { "id" "9""#);
    let mut fixture = Editor::from_profile(sample, Profile::parse(base.clone())?);
    fixture.path = None;
    fixture.origin = Origin::Local(sample.to_owned());
    let original = state.replace(fixture);
    state.borrow().draw(w, 0);
    redraw();
    tap("overview");
    shot("layout-home.png")?;
    if has("overview:right") {
        tap("overview:right");
        tap("overview:left");
    }
    assert_eq!(w.get_set_index(), 0);
    tap("overview:close");
    // The action-set palette uses the real preset IDs, not their position in
    // the list. One-way and held switches must keep independent semantics.
    tap("pad:0");
    tap("pair");
    assert!(!w.get_modal());
    assert!(
        w.get_tiles()
            .iter()
            .filter(|t| t.action.starts_with("commandset:") || t.action.starts_with("pairto:"))
            .all(|t| t.x >= w.get_frame_w() - 435 && t.x + t.w <= w.get_frame_w())
    );
    shot("layout-pair.png")?;
    tap("commandset:2");
    assert!(snapshot().contains("controller_action CHANGE_PRESET 1 1 1"));
    act("undo");
    assert_eq!(snapshot(), base);
    tap("pad:0");
    tap("pair");
    tap("pairto:1");
    assert!(state.borrow().profile.held_switch(0, "下方键").is_some());
    assert!(snapshot().contains("controller_action CHANGE_PRESET 3 0 0"));
    assert!(snapshot().contains("controller_action CHANGE_PRESET 2 0 0"));
    act("undo");
    assert_eq!(snapshot(), base);
    act("closequick");
    let mut wide = base;
    for n in 10..18 {
        wide.insert_str(wide.rfind('}').unwrap(), &format!(r#"
            "preset" {{ "id" "{n}" "name" "Page {n}" "group_source_bindings" {{ "21" "button_diamond active" }} }}
        "#));
    }
    let mut many = Editor::from_profile(sample, Profile::parse(wide.clone())?);
    many.path = None;
    many.origin = Origin::Local(sample.to_owned());
    state.replace(many);
    state.borrow().draw(w, 0);
    redraw();
    tap("pad:0");
    tap("pair");
    tap("cmdpage:next");
    assert!(has("cmdpage:prev"));
    tap("cmdpage:prev");
    tap("dismiss");
    act("closequick");
    assert_eq!(snapshot(), wide);
    tap("overview");
    for direction in ["right", "left"] {
        let id = format!("overview:{direction}");
        let mut pages = 0;
        while has(&id) {
            tap(&id);
            pages += 1;
            assert!(pages < 10);
        }
        assert!(pages >= 2);
        assert_eq!(w.get_set_index(), 0);
        assert_eq!(snapshot(), wide);
        if direction == "right" {
            assert!(marker("Page 17"));
        }
    }
    tap("overview:close");
    state.replace(original);
    state.borrow().draw(w, 0);
    redraw();

    // The top row belongs to the active editor. Its two buttons must be
    // siblings of the switch, never a continuation of the behavior menu.
    let shift_bar = |name: &str, on: bool| {
        assert!(!w.get_modal());
        let mut end = w.get_frame_w() - 435;
        for op in ["key", "mode", "toggle"] {
            let id = format!("shift:{op}:{name}");
            if !on && op != "toggle" {
                assert!(!has(&id), "inactive control still present: {id}");
                continue;
            }
            let t = w
                .get_tiles()
                .iter()
                .filter(|t| t.action == id)
                .last()
                .unwrap_or_else(|| panic!("Missing {id} for {}", w.get_input_name()));
            assert!(
                t.x >= end && t.y >= 97 && t.y + t.h <= 135 && t.x + t.w <= w.get_frame_w(),
                "bad placement of {id}"
            );
            if op == "toggle" {
                assert!(t.x >= w.get_frame_w() - 70 && t.w == 40);
            }
            end = t.x + t.w;
        }
    };
    let check_picker = |keys: bool| {
        let choices = w
            .get_tiles()
            .iter()
            .filter(|t| {
                t.action.starts_with("shift:button:") || t.action.starts_with("shift:choose:")
            })
            .collect::<Vec<_>>();
        assert!(!w.get_modal() && !has("shift:back"));
        if keys {
            assert_eq!(choices.len(), crate::advanced::layout::MODIFIERS.len());
            assert!(!has("shift:up") && !has("shift:down"));
        } else {
            assert!((1..=12).contains(&choices.len()));
        }
        let height = w.get_frame_h();
        let prefix = if keys {
            "shift:button:"
        } else {
            "shift:choose:"
        };
        assert!(
            choices.iter().all(|t| t.action.starts_with(prefix)),
            "mixed mode shift lists"
        );
        for (i, t) in choices.iter().enumerate() {
            assert!(
                t.x >= w.get_frame_w() - 435
                    && t.x + t.w <= w.get_frame_w()
                    && t.y >= 135
                    && t.y + t.h <= height - 65
                    && t.h >= 32,
                "choice {} out of bounds",
                t.action
            );
            for prev in &choices[..i] {
                assert!(
                    t.x + t.w <= prev.x
                        || prev.x + prev.w <= t.x
                        || t.y + t.h <= prev.y
                        || prev.y + prev.h <= t.y,
                    "choice overlap {} / {}",
                    t.action,
                    prev.action
                );
            }
        }
    };
    act("closequick");
    assert!(
        !w.get_tiles()
            .iter()
            .any(|t| t.action.starts_with("shift:toggle:"))
    );
    super::inline::verify(w, state, resize, redraw, &tap, shot)?;
    let mut demo = Editor::from_profile(sample, Profile::parse(DEMO.to_owned())?);
    demo.origin = Origin::Local(sample.to_owned());
    demo.path = None;
    state.replace(demo);
    state.borrow().draw(w, 0);
    redraw();

    tap("pad:9");
    assert!(
        !w.get_tiles()
            .iter()
            .any(|t| t.action.starts_with("shift:toggle:"))
    );
    tap("pad:0");
    shift_bar("button_diamond", false);
    shot("layout-shift-off.png")?;
    // An off switch must not leave clickable, invisible tabs in the header.
    for offset in [365, 216] {
        click((w.get_frame_w() - offset) as f32, 116.);
        shift_bar("button_diamond", false);
    }
    act("shift:key:button_diamond");
    act("shift:mode:button_diamond");
    shift_bar("button_diamond", false);
    let old_theme = w.get_theme_index();
    w.set_theme_index(1);
    redraw();
    shot("layout-shift-mist-off.png")?;
    tap("shift:toggle:button_diamond");
    shift_bar("button_diamond", true);
    check_picker(true);
    shot("layout-shift-mist-keys.png")?;
    tap("shift:button:左肩键");
    check_picker(true);
    act("shift:choose:0");
    assert_eq!(snapshot(), DEMO);
    tap("shift:mode:button_diamond");
    check_picker(false);
    shot("layout-shift-mist-modes.png")?;
    act("shift:button:右肩键");
    assert_eq!(snapshot(), DEMO);
    tap("shift:toggle:button_diamond");
    shift_bar("button_diamond", false);
    assert_eq!(snapshot(), DEMO);
    w.set_theme_index(old_theme);
    redraw();
    tap("shift:areas");
    for &(name, _) in crate::advanced::layout::SOURCES {
        assert_eq!(
            has(&format!("shift:area:{name}")),
            crate::advanced::layout::shiftable(name)
        );
    }
    shot("layout-areas.png")?;
    for &(name, _) in crate::advanced::layout::SOURCES {
        if !crate::advanced::layout::shiftable(name) {
            continue;
        }
        tap(&format!("shift:area:{name}"));
        shift_bar(name, false);
        tap(&format!("shift:toggle:{name}"));
        shift_bar(name, true);
        check_picker(true);
        if !name.ends_with("_trigger") {
            tap("shift:button:右肩键");
            check_picker(true);
        }
        tap(&format!("shift:mode:{name}"));
        check_picker(false);
        tap(&format!("shift:key:{name}"));
        check_picker(true);
        tap("shift:cancel");
        assert_eq!(snapshot(), DEMO);
        tap("shift:areas");
    }
    // A right panel on the smallest game window must fit even when a
    // trackpad has a second page of behaviors.
    tap("shift:area:center_trackpad");
    resize(1120, 720);
    redraw();
    shift_bar("center_trackpad", false);
    tap("shift:toggle:center_trackpad");
    check_picker(true);
    tap("shift:button:左肩键");
    check_picker(true);
    shot("layout-shift-keys-min.png")?;
    tap("shift:mode:center_trackpad");
    check_picker(false);
    tap("shift:down");
    check_picker(false);
    assert!(has("shift:choose:12") && !has("shift:choose:0"));
    tap("shift:key:center_trackpad");
    check_picker(true);
    act("pageup");
    tap("shift:mode:center_trackpad");
    assert!(has("shift:choose:12") && !has("shift:choose:0"));
    tap("shift:up");
    assert!(has("shift:choose:0"));
    shot("layout-shift-setup-min.png")?;
    tap("shift:cancel");
    assert_eq!(snapshot(), DEMO);
    resize(1400, 880);
    redraw();
    tap("shift:areas");
    tap("shift:area:button_diamond");
    assert!(!has("shift:input:button_diamond:2"));
    tap("shift:toggle:button_diamond");
    for &key in crate::advanced::layout::MODIFIERS {
        assert!(
            has(&format!("shift:button:{key}")),
            "missing modifier {key}"
        );
    }
    shot("layout-activate.png")?;
    for &key in crate::advanced::layout::MODIFIERS {
        tap(&format!("shift:button:{key}"));
        check_picker(true);
        assert_eq!(snapshot(), DEMO);
    }
    tap("shift:button:左肩键");
    tap("shift:mode:button_diamond");
    shot("layout-alternate.png")?;
    tap("shift:cancel");
    assert_eq!(snapshot(), DEMO);
    // A new mapping can start with either setting. Even when the mode is
    // chosen first, only the active tab's buttons are available.
    shift_bar("button_diamond", false);
    tap("shift:toggle:button_diamond");
    tap("shift:mode:button_diamond");
    tap("shift:choose:0");
    check_picker(false);
    assert_eq!(snapshot(), DEMO);
    tap("pad:9");
    assert_eq!(
        state.borrow().profile.mode_shift(0, "button_diamond"),
        Some(("左肩键".into(), "four_buttons".into()))
    );
    act("undo");
    assert_eq!(snapshot(), DEMO);
    tap("pad:0");
    tap("shift:toggle:button_diamond");
    tap("shift:button:左肩键");
    check_picker(true);
    tap("shift:mode:button_diamond");
    check_picker(false);
    tap("shift:choose:0");
    assert_eq!(
        state.borrow().profile.mode_shift(0, "button_diamond"),
        Some(("左肩键".into(), "four_buttons".into()))
    );
    assert!(has("shift:input:button_diamond:2") && !has("le:done") && !w.get_modal());
    act("undo");
    assert_eq!(snapshot(), DEMO);
    assert!(!has("le:done"));
    act("redo");
    tap("pad:0");
    let with_face = snapshot();
    // The header also lets the user leave the off confirmation without
    // deleting anything, and jump directly between both pickers.
    tap("shift:toggle:button_diamond");
    assert!(has("shift:remove") && !w.get_modal());
    tap("shift:key:button_diamond");
    assert!(has("shift:button:右肩键") && !has("shift:choose:2"));
    tap("shift:mode:button_diamond");
    assert_eq!(snapshot(), with_face);
    assert!(!has("shift:button:左肩键") && has("shift:choose:2") && !w.get_modal());
    shot("layout-shift-mode.png")?;
    tap("shift:choose:2");
    assert_eq!(
        state.borrow().profile.mode_shift(0, "button_diamond"),
        Some(("左肩键".into(), "dpad".into()))
    );
    act("undo");
    assert_eq!(snapshot(), with_face);
    tap("pad:0");
    tap("shift:key:button_diamond");
    tap("shift:button:右肩键");
    assert_eq!(
        state.borrow().profile.mode_shift(0, "button_diamond"),
        Some(("右肩键".into(), "four_buttons".into()))
    );
    assert!(snapshot().contains("key_press Q, first, kept.png, extra"));
    let before_keys = snapshot();
    // The switch and its adjacent modifier button remain available in the
    // right-hand picker, including when recording a physical keyboard key.
    tap("pad:0");
    tap("qsystem");
    tap("shift:key:button_diamond");
    assert!(has("shift:button:右肩键"));
    shot("layout-shift-rebind.png")?;
    tap("shift:cancel");
    assert_eq!(snapshot(), before_keys);
    tap("listen");
    tap("shift:key:button_diamond");
    assert!(has("shift:button:右肩键"));
    tap("shift:cancel");
    assert_eq!(snapshot(), before_keys);
    tap("shift:input:button_diamond:2");
    assert!(has("shiftpress:1") && !w.get_modal() && has("picktab:1"));
    tap("listen");
    assert!(w.invoke_capture("m".into()));
    assert!(
        snapshot().contains("key_press M,")
            && snapshot().contains("key_press Q, first, kept.png, extra")
    );
    assert!(has("shiftclear") && !w.get_block_sync() && has("shift:key:button_diamond"));
    let first_binding = snapshot();
    tap("listen");
    assert!(w.invoke_capture("k".into()));
    assert!(!snapshot().contains("key_press M,") && snapshot().contains("key_press K,"));
    tap("listen");
    assert!(w.invoke_capture("m".into()));
    assert_eq!(snapshot(), first_binding);
    tap("shiftpress:1");
    assert!(!has("shiftclear"));
    tap("listen");
    assert!(w.invoke_capture("h".into()));
    let mapped = snapshot();
    assert!(
        mapped.contains("key_press M,")
            && mapped.contains("key_press H,")
            && mapped.contains("Double_Press")
    );
    assert!(has("shiftclear"));
    tap("shift:key:button_diamond");
    tap("shift:button:左肩键");
    assert!(has("shiftclear") && has("shiftpress:1"));
    assert!(snapshot().contains("key_press M,") && snapshot().contains("key_press H,"));
    assert_eq!(
        state.borrow().profile.mode_shift(0, "button_diamond"),
        Some(("左肩键".into(), "four_buttons".into()))
    );
    act("undo");
    assert_eq!(snapshot(), mapped);
    tap("shift:input:button_diamond:2");
    tap("shiftclear");
    assert!(!snapshot().contains("key_press M,") && snapshot().contains("key_press H,"));
    act("undo");
    assert_eq!(snapshot(), mapped);
    for _ in 0..4 {
        act("undo");
    }
    assert_eq!(snapshot(), before_keys);
    // Use the actual source, modifier and behavior controls. All six groups
    // in the compact PS example must remain usable with the drawer open.
    let create = |src: &str, mode: &str| {
        let i = crate::advanced::layout::modes(src)
            .iter()
            .filter(|(m, _)| *m != "disabled")
            .position(|&(m, _)| m == mode)
            .unwrap();
        tap("shift:areas");
        tap(&format!("shift:area:{src}"));
        tap(&format!("shift:toggle:{src}"));
        tap("shift:button:左肩键");
        if src.ends_with("_trigger") {
            assert!(!w.get_modal() && !has("shift:choose:0"));
        } else {
            tap(&format!("shift:mode:{src}"));
            tap(&format!("shift:choose:{i}"));
        }
        assert!(has(&format!("shift:open:{src}")));
        let before = snapshot();
        tap(&format!("shift:open:{src}"));
        assert!(has("le:done") && has("le:back") && has("le:shiftmode") && !w.get_modal());
        for tile in w.get_tiles().iter().filter(|t| t.action.starts_with("le:")) {
            assert!(tile.x >= w.get_frame_w() - 435 && tile.x + tile.w <= w.get_frame_w());
        }
        tap("le:back");
        assert!(!w.get_modal() && has("le:done"));
        tap("le:done");
        assert_eq!(snapshot(), before);
    };
    for (src, mode) in [
        ("dpad", "dpad"),
        ("left_trigger", "trigger"),
        ("right_trigger", "trigger"),
        ("joystick", "dpad"),
        ("right_joystick", "dpad"),
    ] {
        create(src, mode);
    }
    tap("pad:0");
    assert!(!has("layoutedit:input") && !has("layoutedit:source"));
    shot("layout-shift-buttons.png")?;
    let original_theme = w.get_theme_index();
    w.set_theme_index(1);
    redraw();
    shot("layout-shift-mist.png")?;
    w.set_theme_index(original_theme);
    redraw();
    for src in ["dpad", "button_diamond"] {
        for part in 1..=4 {
            tap(&format!("shift:input:{src}:{part}"));
            assert!(has("shiftpress:0") && has(&format!("shift:key:{src}")));
        }
    }
    for src in ["left_trigger", "right_trigger"] {
        let id = format!("shift:input:{src}");
        tap(&id);
        assert!(has("shiftpull:5") && has("shiftpull:0"));
        let saved = snapshot();
        tap("shiftpull:5");
        tap("listen");
        assert!(w.invoke_capture("r".into()));
        tap(&id);
        assert!(!has("shiftclear"));
        tap("listen");
        assert!(w.invoke_capture("w".into()));
        assert!(snapshot().contains("key_press R,") && snapshot().contains("key_press W,"));
        assert!(snapshot().contains("key_press E, full, kept.png, other"));
        tap(&id);
        tap("shiftpull:5");
        assert!(has("shiftclear"));
        if src == "left_trigger" {
            shot("layout-shift-pull.png")?;
        }
        tap("dismiss");
        act("undo");
        act("undo");
        assert_eq!(snapshot(), saved);
    }
    // Hit a direction around each shifted stick using real pointer geometry.
    for src in ["joystick", "right_joystick"] {
        let id = format!("shift:input:{src}");
        assert!(!has("shiftpress:0"));
        tap(&id);
        assert!(!has("shiftpress:0"), "shifted stick center must be inert: {src}");
        let t = w.get_tiles().iter().find(|t| t.action == id).unwrap();
        click((t.x + t.w / 2) as f32, (t.y + t.h / 10) as f32);
        assert!(
            has("shiftpress:0")
                && w.get_tiles()
                    .iter()
                    .any(|t| t.action == id && t.selected_part == 1)
        );
        if src == "joystick" {
            shot("layout-shift-key.png")?;
        }
        tap("dismiss");
    }
    for (src, mode) in [
        ("gyro", "dpad"),
        ("left_gyro", "dpad"),
        ("left_trackpad", "single_button"),
        ("right_trackpad", "single_button"),
        ("center_trackpad", "single_button"),
    ] {
        create(src, mode);
    }
    assert_eq!(state.borrow().profile.sets[0].shifts.len(), 11);
    tap("shift:open:gyro");
    shot("layout-shift-gyro-dock.png")?;
    tap("le:shiftkey");
    assert!(has("shift:button:左肩键"));
    tap("shift:cancel");
    tap("shift:open:joystick");
    assert!(has("le:shiftmode") && !w.get_modal());
    tap("le:done");
    for id in [
        "gyro:2",
        "left_gyro:3",
        "left_trackpad",
        "center_trackpad",
        "right_trackpad",
    ] {
        tap(&format!("shift:input:{id}"));
        assert!(has("shiftpress:0") && !w.get_modal());
    }
    shot("layout-shift-all.png")?;
    let saved_model = w.get_physical_model();
    let before_resize = snapshot();
    for (width, height) in [(1120, 720), (1400, 880), (1920, 1080)] {
        resize(width, height);
        for (model, lt) in [
            ("DualShock 4", "L2"),
            ("DualSense Edge", "L2"),
            ("Xbox 360", "LT"),
            ("Switch 2 Pro", "ZL"),
        ] {
            w.set_physical_model(model.into());
            redraw();
            let controls = w
                .get_tiles()
                .iter()
                .filter(|t| {
                    t.action.starts_with("shift:input:") || t.action.starts_with("shift:open:")
                })
                .collect::<Vec<_>>();
            assert!(
                controls
                    .iter()
                    .any(|c| c.action == "shift:input:left_trigger" && c.label == lt)
            );
            assert_eq!(
                controls
                    .iter()
                    .filter(|t| t.action.starts_with("shift:input:"))
                    .count(),
                23
            );
            let primary = w
                .get_tiles()
                .iter()
                .filter(|t| {
                    t.action.starts_with("pad:")
                        || t.action == "quickgyro"
                        || t.action.starts_with("source:")
                        || matches!(t.action.as_str(), "qpad" | "qcenter")
                })
                .collect::<Vec<_>>();
            for (i, c) in controls.iter().enumerate() {
                assert!(
                    c.x >= 189
                        && c.x + c.w <= width - 435
                        && c.y >= 141
                        && c.y + c.h <= height - 131,
                    "out of bounds at {width} {model} {}",
                    c.action
                );
                for other in primary.iter().chain(&controls[..i]) {
                    assert!(
                        c.x + c.w <= other.x
                            || other.x + other.w <= c.x
                            || c.y + c.h <= other.y
                            || other.y + other.h <= c.y,
                        "overlap at {width} {model} {} and {}",
                        c.action,
                        other.action
                    );
                }
            }
            if width == 1120 && model == "DualSense Edge" {
                shot("layout-shift-min.png")?;
            }
            tap("shift:input:left_trigger");
            assert!(has("shiftpull:5"));
            tap("shift:input:button_diamond:2");
            assert!(has("shiftpress:0"));
        }
    }
    w.set_physical_model(saved_model);
    resize(1400, 880);
    redraw();
    assert_eq!(snapshot(), before_resize);
    tap("dismiss");
    for _ in 0..10 {
        act("undo");
    }
    assert_eq!(snapshot(), before_keys);
    tap("pad:0");
    act("closequick");
    tap("shift:open:button_diamond");
    assert!(has("le:shiftmode") && !w.get_modal());
    tap("le:shiftmode");
    assert!(has("shift:cancel") && has("shift:choose:0") && !has("le:done") && !w.get_modal());
    tap("shift:cancel");
    assert_eq!(snapshot(), before_keys);
    act("closequick");
    let before_remove = snapshot();
    tap("pad:0");
    tap("shift:toggle:button_diamond");
    tap("shift:cancel");
    assert_eq!(snapshot(), before_remove);
    tap("shift:toggle:button_diamond");
    tap("shift:remove");
    shift_bar("button_diamond", false);
    assert!(
        state
            .borrow()
            .profile
            .mode_shift(0, "button_diamond")
            .is_none()
    );
    for _ in 0..3 {
        act("undo");
    }
    assert_eq!(snapshot(), DEMO);
    tap("overview");
    assert!(has("overview:close") && w.get_modal() && !has("le:done") && !has("le:nav:gyro"));
    let old_version = state.borrow().version;
    for cmd in [
        "undo",
        "redo",
        "apply",
        "set:1",
        "le:undo",
        "layoutedit:menus",
        "pageup",
        "pagedown",
    ] {
        act(cmd);
    }
    assert_eq!(state.borrow().version, old_version);
    assert_eq!(w.get_set_index(), 0);
    assert!(!w.get_dirty() && !w.get_syncing() && has("overview:close"));
    tap("overview:close");
    tap("layoutedit:global");
    assert!(!has("le:nav:global") && !has("le:nav:menus") && !has("le:slide:0") && !has("le:2:0"));
    assert!(marker("光标显示时") && marker("光标隐藏时"));
    shot("layout-global.png")?;
    tap("le:0:0");
    tap("le:2:0");
    assert_eq!(state.borrow().profile.cursor()[0], 2);
    tap("le:undo");
    tap("le:done");
    assert_eq!(snapshot(), DEMO);
    tap("pad:15");
    tap("layoutedit:trigger");
    assert!(has("le:nav:left_trigger") && w.get_modal());
    inspect();
    for &(source, _) in crate::advanced::layout::SOURCES {
        tap(&format!("le:nav:{source}"));
        inspect();
    }
    tap("le:nav:switch");
    tap("le:next");
    inspect();
    tap("le:prev");
    assert!(!has("le:nav:global") && !has("le:nav:menus"));
    tap("le:nav:other");
    inspect();
    tap("le:done");
    assert!(!w.get_modal());
    assert_eq!(snapshot(), DEMO);
    assert!(!w.get_dirty());
    // Keep the physical key sidebar compact. Test structured editing by
    // navigating from the trigger's dedicated analog settings.
    tap("pad:0");
    assert!(!has("layoutedit:input") && !has("layoutedit:source"));
    tap("pad:15");
    tap("layoutedit:trigger");
    tap("le:nav:button_diamond");
    tap("le:0:0");
    tap("le:0:0");
    inspect();
    assert!(marker("触发设置"));
    tap("le:tab:0");
    assert!(marker("指令循环"));
    shot("layout-activator.png")?;
    tap("le:0:1");
    assert!(snapshot().contains("\"cycle\" \"1\""));
    tap("le:undo");
    assert_eq!(snapshot(), DEMO);
    tap("le:redo");
    assert!(snapshot().contains("\"cycle\" \"1\""));
    tap("le:undo");
    tap("le:back");
    tap("le:0:1");
    assert!(marker("选择图标"));
    tap("le:1:1");
    tap("le:category:1");
    tap("le:category:0");
    let wait_icons = || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(6);
        while !has("le:icon:0") && marker("正在读取图标…") && std::time::Instant::now() < deadline
        {
            std::thread::sleep(std::time::Duration::from_millis(15));
            redraw();
        }
        assert!(!marker("正在读取图标…"));
    };
    wait_icons();
    inspect();
    shot("layout-icons.png")?;
    assert!(!marker("正在读取图标…"));
    if has("le:icon:0") {
        if has("le:next") {
            tap("le:next");
            tap("le:prev");
            wait_icons();
        }
        tap("le:icon:0");
        assert!(
            snapshot().contains("key_press Q, first, ghost_") && snapshot().contains(".png, extra")
        );
        tap("le:undo");
        assert_eq!(snapshot(), DEMO);
    } else {
        assert!(
            marker("未找到本机 Steam 图标，返回后仍可填写文件名。") || marker("此类别没有可用图标")
        );
        tap("le:back");
    }
    tap("le:back");
    tap("le:0:0");
    assert!(has("le:more") && w.get_block_sync());
    tap("dismiss");
    assert!(has("le:done"));
    assert_eq!(snapshot(), DEMO);
    tap("le:0:0");
    tap("picktab:1");
    tap("listen");
    assert!(has("le:more") && w.invoke_capture("m".into()));
    assert!(snapshot().contains("key_press M, first, kept.png, extra"));
    tap("le:undo");
    assert_eq!(snapshot(), DEMO);
    tap("le:0:0");
    tap("picktab:3");
    w.set_entry("Offset".into());
    tap("special:8");
    w.set_entry("12, -7".into());
    tap("ok");
    assert!(snapshot().contains("mouse_delta 12 -7, Offset, kept.png, extra"));
    tap("le:undo");
    assert_eq!(snapshot(), DEMO);
    tap("le:0:0");
    tap("picktab:3");
    tap("special:7");
    w.set_entry("-21, 160".into());
    tap("mousereturn:on");
    assert_eq!(w.get_entry().as_str(), "-21, 160");
    assert_eq!(snapshot(), DEMO);
    shot("layout-mouse-return.png")?;
    tap("ok");
    assert!(snapshot().contains("MOUSE_POSITION -21 160 1, first, kept.png, extra"));
    tap("le:0:1");
    assert!(marker("结束后返回原位"));
    tap("le:2:0");
    w.set_entry("500, -4".into());
    tap("ok");
    assert!(snapshot().contains("MOUSE_POSITION 500 -4 1, first, kept.png, extra"));
    tap("le:3:1");
    assert!(snapshot().contains("MOUSE_POSITION 500 -4 0, first, kept.png, extra"));
    tap("le:3:0");
    assert!(snapshot().contains("MOUSE_POSITION 500 -4, first, kept.png, extra"));
    tap("le:back");
    for _ in 0..4 {
        tap("le:undo");
    }
    assert_eq!(snapshot(), DEMO);
    tap("le:0:0");
    tap("le:more");
    // Exercise the same path as the in-game overlay, including undo and
    // staying on the original mixed binding after each nested chooser.
    inspect();
    shot("layout-extra.png")?;
    for (category, row, target) in [
        (0, 0, "key_press MUTE"),
        (1, 0, "xinput_button LSTICK_UP"),
        (2, 2, "controller_action change_player_number 3"),
        (3, 0, "controller_action bigpicture_minimize"),
    ] {
        tap(&format!("le:{category}:0"));
        inspect();
        tap(&format!("le:{row}:0"));
        assert!(snapshot().contains(&format!("{target}, first, kept.png, extra")));
        tap("le:undo");
        assert_eq!(snapshot(), DEMO);
        tap("le:0:0");
        tap("le:more");
    }
    tap("le:3:0");
    tap("le:2:0");
    assert!(marker("确认更改"));
    assert_eq!(snapshot(), DEMO);
    tap("le:0:0"); // cancel, never dispatch a system action
    tap("le:back");
    if !has("le:4:0") {
        tap("le:next");
    }
    tap("le:4:0");
    inspect();
    assert!(marker("自定义颜色"));
    tap("le:tab:2");
    assert!(!marker("红、绿、蓝"));
    tap("le:tab:1");
    tap("le:0:0");
    w.set_entry("0 256 10".into());
    act("ok");
    assert_eq!(snapshot(), DEMO);
    w.set_entry("10, 20, 30".into());
    tap("ok");
    assert_eq!(snapshot(), DEMO);
    inspect();
    shot("layout-light.png")?;
    tap("le:3:0");
    assert!(
        snapshot().contains("controller_action set_led 10 20 30 100 255 1, first, kept.png, extra")
    );
    tap("le:undo");
    assert_eq!(snapshot(), DEMO);
    tap("le:0:0");
    tap("le:more");
    // Camera presets are drafts until Save. Verify the full serialized
    // command as well as the original name, icon and extra metadata.
    for (index, edit, input, save, command, capture) in [
        (
            5,
            0,
            "66",
            2,
            "camera_reset 180 66 90",
            "layout-camera-reset.png",
        ),
        (
            6,
            0,
            "-180",
            2,
            "dots_per_360_calibration_spin -180 250",
            "layout-camera-spin.png",
        ),
        (
            7,
            3,
            "440",
            4,
            "turn_to_face_direction 12 440 1",
            "layout-camera-face.png",
        ),
    ] {
        let enter = format!("le:{index}:1");
        if !has(&enter) {
            tap("le:next");
        }
        tap(&enter);
        if index == 7 {
            tap("le:0:1");
            tap("le:2:0");
        }
        tap(&format!("le:{edit}:0"));
        w.set_entry("1001".into());
        act("ok");
        assert_eq!(snapshot(), DEMO);
        w.set_entry(input.into());
        tap("ok");
        inspect();
        shot(capture)?;
        assert_eq!(snapshot(), DEMO);
        tap(&format!("le:{save}:0"));
        assert!(snapshot().contains(&format!(
            "controller_action {command}, first, kept.png, extra"
        )));
        tap("le:0:1");
        assert!(marker("视角参数"));
        tap("le:2:0");
        assert!(
            w.get_tiles()
                .iter()
                .any(|t| t.label == input || t.label.starts_with(&format!("{input} ")))
        );
        tap("le:back");
        tap("le:back");
        tap("le:undo");
        assert_eq!(snapshot(), DEMO);
        tap("le:0:0");
        tap("le:more");
    }
    tap("le:tab:2");
    tap("le:0:0");
    assert!(snapshot().contains("game_action Play jump, first, kept.png, extra"));
    tap("le:undo");
    assert_eq!(snapshot(), DEMO);
    tap("le:done");
    assert_eq!(w.get_input_name(), "左扳机");
    act("closequick");
    tap("pad:15");
    tap("layoutedit:trigger");
    assert!(marker("软拉") && marker("全拉"));
    shot("layout-trigger.png")?;
    tap("le:1:0");
    tap("le:0:0");
    inspect();
    assert!(marker("触发设置"));
    tap("le:back");
    tap("le:back");
    assert_eq!(snapshot(), DEMO);
    tap("le:tab:1");
    inspect();
    assert!(marker("软拉触发点"));
    shot("layout-travel.png")?;
    tap("le:slide:2");
    assert_ne!(snapshot(), DEMO);
    tap("le:undo");
    assert_eq!(snapshot(), DEMO);
    tap("le:2:0");
    w.set_entry("101".into());
    act("ok");
    assert_eq!(snapshot(), DEMO);
    w.set_entry("50".into());
    tap("ok");
    let p = Profile::parse(snapshot())?;
    assert_eq!(
        p.read_setting(0, 0, "left_trigger", "edge_binding_radius")
            .as_deref(),
        Some("16384")
    );
    assert!(p.text.contains("\"9\" \"left_trigger active\""));
    tap("le:undo");
    assert_eq!(snapshot(), DEMO);
    tap("le:back");
    tap("le:0:0");
    tap("le:0:0");
    assert!(has("picktab:1"));
    tap("picktab:1");
    shot("layout-picker.png")?;
    tap("key:0");
    assert!(snapshot().contains("\"edge\""));
    assert!(snapshot().contains("key_press E, full, kept.png, other"));
    tap("le:undo");
    assert_eq!(snapshot(), DEMO);
    tap("le:nav:gyro");
    tap("le:tab:1");
    inspect();
    shot("layout-gyro.png")?;
    tap("le:nav:right_joystick");
    tap("le:tab:1");
    inspect();
    shot("layout-stick.png")?;
    tap("le:done");
    tap("layoutedit:menus");
    tap("le:tab:0");
    w.set_entry("Tools".into());
    tap("ok");
    assert_eq!(state.borrow().profile.menus().len(), 1);
    tap("le:tab:3");
    assert_eq!(state.borrow().profile.menus()[0].1.len(), 5);
    tap("le:tab:4");
    assert_eq!(state.borrow().profile.menus()[0].1.len(), 6);
    inspect();
    shot("layout-virtual-menu.png")?;
    for i in 0..4 {
        tap(&format!("le:fire:{i}"));
        assert!(snapshot().contains(&format!(r#""touchmenu_button_fire_type" "{i}""#)));
        assert!(has("le:board") && !w.get_modal());
    }
    tap("le:fire:4");
    assert!(!snapshot().contains("touchmenu_button_fire_type"));
    let before_slot = snapshot();
    tap("le:0:0");
    assert!(has("le:board") && has("picktab:1") && has("shiftpress:2") && !w.get_modal());
    tap("shiftpress:2");
    tap("picktab:1");
    tap("listen");
    assert!(w.invoke_capture("m".into()));
    assert!(snapshot().contains("key_press M") && has("le:board"));
    shot("layout-menu-picker.png")?;
    tap("le:1:1");
    assert!(!has("le:advanced") && has("le:board") && has("picktab:1") && !w.get_modal());
    tap("dismiss");
    tap("le:undo");
    assert_eq!(snapshot(), before_slot);
    tap("le:tab:1");
    tap("le:0:0");
    assert_eq!(state.borrow().profile.linked_menu(0, "joystick"), Some(0));
    tap("le:1:0");
    assert_eq!(
        state.borrow().profile.linked_menu(0, "right_joystick"),
        Some(0)
    );
    shot("layout-links.png")?;
    // Both Done and the title-bar close leave only the current level.
    tap("le:done");
    assert!(has("le:board") && !w.get_modal());
    tap("le:exit");
    assert!(!has("le:board") && has("le:exit"));
    tap("le:exit");
    // Menu references on the normal and shifted paths must stay separate.
    tap("pad:15");
    tap("layoutedit:trigger");
    tap("le:nav:joystick");
    tap("le:tab:2");
    shift_bar("joystick", false);
    assert!(!has("shift:button:左肩键") && !has("le:done"));
    tap("shift:toggle:joystick");
    shift_bar("joystick", true);
    check_picker(true);
    shot("layout-shift.png")?;
    tap("shift:button:左肩键");
    tap("shift:mode:joystick");
    check_picker(false);
    let tools = w
        .get_tiles()
        .iter()
        .find(|t| t.action.starts_with("shift:choose:") && t.label.contains("Tools"))
        .unwrap();
    tap(tools.action.as_str());
    assert_eq!(
        state.borrow().profile.mode_shift(0, "joystick"),
        Some(("左肩键".into(), "Tools".into()))
    );
    assert_eq!(state.borrow().profile.linked_menu(0, "joystick"), Some(0));
    tap("shift:open:joystick");
    assert!(has("le:board") && has("shift:mode:joystick") && !w.get_modal());
    shot("layout-menu-side.png")?;
    tap("qbehavior");
    tap("qlink");
    let parent = w.get_tiles().iter().find(|t|t.action=="qlink").unwrap();
    let child = w.get_tiles().iter().find(|t|t.action=="qlinkto:0").unwrap();
    assert!(child.x + child.w <= parent.x && (child.y-parent.y).abs() <= 2);
    shot("layout-menu-cascade.png")?;
    act("escape");
    assert!(has("qlink") && !has("qlinkto:0"));
    act("dismiss");
    let menu_before = snapshot();
    tap("shift:mode:joystick");
    assert!(has("le:board") && has("shift:choose:4"));
    tap("shift:choose:4");
    assert_eq!(
        state.borrow().profile.mode_shift(0, "joystick"),
        Some(("左肩键".into(), "dpad".into()))
    );
    assert_eq!(state.borrow().profile.linked_menu(0, "joystick"), Some(0));
    act("undo");
    assert_eq!(snapshot(), menu_before);
    tap("layoutedit:menus");
    tap("le:0:0");
    tap("le:tab:1");
    assert!(marker("模式切换"));
    tap("le:done");
    assert!(has("le:board"));
    tap("le:back");
    assert!(!w.get_modal() && !has("le:board") && has("le:done"));
    tap("le:tab:1");
    w.set_entry("Grid".into());
    tap("ok");
    tap("le:tab:3");
    inspect();
    tap("le:3:0");
    assert_eq!(state.borrow().profile.menus()[1].1.len(), 7);
    shot("layout-touch-menu.png")?;
    tap("le:done");
    assert!(!w.get_modal() && !has("le:board") && has("le:done"));
    tap("le:tab:2");
    w.set_entry("Bar".into());
    tap("ok");
    tap("le:tab:0");
    assert!(marker("循环滚动"));
    inspect();
    shot("layout-hotbar.png")?;
    tap("le:done");
    assert!(has("le:board"));
    tap("le:done");
    assert!(!w.get_modal() && !has("le:board") && has("le:done"));
    inspect();
    let mut top = None;
    for i in 0..3 {
        let tab = w.get_tiles().iter().find(|t| t.action == format!("le:tab:{i}")).unwrap();
        let button = w.get_tiles().iter().find(|t| t.action == format!("le:{i}:0")).unwrap();
        assert!(button.x >= tab.x && button.x + button.w <= tab.x + tab.w);
        assert_eq!(*top.get_or_insert(button.y),button.y);
    }
    shot("layout-menu-columns.png")?;
    tap("le:2:0");
    assert!(has("le:board") && marker("Bar"));
    tap("le:back");
    tap("le:done");
    assert!(!w.get_modal());
    tap("pad:11");
    tap("qdevice");
    assert!(has("qinput:方向上") && has("qinput:方向右"));
    tap("qinput:方向右");
    tap("qbehavior");
    assert!(has("qvalue:1") && has("qnew:0") && !has("qnew:1") && has("qnew:2"));
    shot("layout-dpad-behaviors.png")?;
    tap("dismiss");
    tap("pad:0");
    tap("qdevice");
    assert!(has("qinput:上方键") && has("qinput:下方键"));
    tap("qinput:右方键");
    tap("qbehavior");
    assert!(has("qvalue:1") && has("qvalue:2"));
    assert!(has("qnew:0") && !has("qnew:1") && has("qnew:2"));
    tap("qlink");
    assert!(has("qlinkto:0") && !has("qlinkto:1") && has("qlinkto:2"));
    shot("layout-abxy-menus.png")?;
    tap("qlinkto:2");
    assert_eq!(state.borrow().profile.linked_menu(0,"button_diamond"),Some(2));
    act("undo");
    // A change arriving between drawing a row and clicking it must not
    // target the new profile at the old row index.
    tap("pad:15");
    tap("layoutedit:trigger");
    tap("le:tab:1");
    tap("le:2:0");
    w.set_entry("90".into());
    let before = snapshot();
    state.borrow_mut().version = version();
    act("ok");
    assert_eq!(snapshot(), before);
    assert!(!w.get_modal());
    assert!(state.borrow().path.is_none());
    assert!(!w.get_syncing());
    Ok(())
}

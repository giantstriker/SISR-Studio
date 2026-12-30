//! Exercise hit boxes and the resulting bindings against the offline fixture.
use super::*;
use slint::Model;

fn tile(w: &Studio, action: &str) -> ui::Tile {
    w.get_tiles()
        .iter()
        .filter(|t| t.action == action)
        .last()
        .unwrap_or_else(|| panic!("missing control {action}"))
}

pub(super) fn toolbar(w: &Studio) {
    let top = tile(w, "ma:15");
    let mid = tile(w, "ma:4");
    let end = tile(w, "ma:10");
    assert_eq!(top.label, "添加同时按下");
    assert_eq!(mid.label, "新建序列");
    assert!(top.y + top.h < mid.y && mid.y + mid.h < end.y);
    for id in ["simul", "ma:13", "delayadd", "delaybase", "preview"] {
        assert_eq!(tile(w, id).y, top.y, "{id}");
    }
    assert!(tile(w, "delayadd").clock);
    assert_eq!(tile(w, "ma:11").y, mid.y);
    assert_eq!(tile(w, "ma:5").y, end.y);
    let paste = w
        .get_tiles()
        .iter()
        .find(|t| t.label == "粘贴" && t.y == end.y)
        .unwrap();
    assert!(end.x + end.w < paste.x && paste.x + paste.w < tile(w, "ma:5").x);
    assert!(
        !w.get_tiles()
            .iter()
            .any(|t| matches!(t.action.as_str(), "ma:12" | "prev" | "next"))
    );
    assert!(
        w.get_tiles()
            .iter()
            .any(|t| t.kind == 6 && t.clock && t.label.ends_with("ms"))
    );
    let save = tile(w, "ma:2");
    assert!(save.x + save.w <= w.get_frame_w() && save.y + save.h <= w.get_frame_h());
    let expected: usize = (0..4).map(|t| desktop::choices(t).len()).sum();
    assert_eq!(
        w.get_tiles()
            .iter()
            .skip_while(|t| t.action != "ma:15")
            .filter(|t| t.action.starts_with("key:")
                && t.y > w.get_macro_top() + 306
                && t.y + t.h < save.y)
            .count(),
        expected
    );
}

pub(super) fn quick(
    w: &Studio,
    state: &Rc<RefCell<Editor>>,
    redraw: &impl Fn(),
    click: &impl Fn(f32, f32),
    shot: &impl Fn(&str) -> Result<(), Box<dyn std::error::Error>>,
    pref_dir: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let act = |id: &str| w.invoke_operate(id.into(), 0);
    let tap = |id: &str| {
        let t = tile(w, id);
        click((t.x + t.w / 2) as f32, (t.y + t.h / 2) as f32);
    };
    let open = || {
        w.invoke_select_row(0);
        redraw();
        let (a, b) = (tile(w, "macro"), tile(w, "qsystem"));
        assert!(a.y == b.y && a.x + a.w < b.x);
    };
    let original = state.borrow().profile.text.clone();
    let undo = || {
        act("undo");
        assert_eq!(state.borrow().profile.text, original);
    };
    let verify = |cmd: &str| {
        assert!(!w.get_modal());
        let row = w.get_selected();
        assert!(row >= 0, "no row after choosing {cmd}");
        let profile = &state.borrow().profile;
        assert_eq!(profile.command_label(0, row as usize).0, cmd);
        assert_eq!(profile.sets[0].rows[row as usize].source, "下方键");
    };
    open();
    tap("keys:3");
    shot("quick-numpad-test.png")?;
    tap("keys:0");
    tap("qsystem");
    assert!(!w.get_modal() && w.get_block_sync());
    assert!(
        w.get_tiles()
            .iter()
            .filter(|t| t.action.starts_with("syscmd:"))
            .all(|t| t.x >= w.get_frame_w() - 435 && t.x + t.w <= w.get_frame_w())
    );
    assert_eq!(
        w.get_tiles()
            .iter()
            .filter(|t| t.action.starts_with("syscmd:"))
            .count(),
        19
    );
    shot("visual-tests/picker-camera.png")?;
    act("escape");
    assert!(!w.get_modal() && !w.get_block_sync());
    assert_eq!(state.borrow().profile.text, original);
    for (i, (label, cmd)) in picker::system_view().enumerate() {
        open();
        tap("qsystem");
        let id = format!("syscmd:{i}");
        assert_eq!(tile(w, &id).label, label);
        tap(&id);
        if cmd == picker::PLAYER_NUMBER {
            w.set_entry("5".into());
            act("ok");
            assert_eq!(state.borrow().profile.text, original);
            w.set_entry("3".into());
            tap("ok");
            verify("controller_action change_player_number 3");
            tap("qsystem");
            tap(&id);
            assert_eq!(w.get_entry(), "3");
            act("cancelentry");
            act("dismiss");
        } else {
            verify(cmd);
        }
        assert!(
            state.borrow().profile.sets[0].rows[0]
                .output
                .contains(label),
            "{label}"
        );
        if cmd == "controller_action camera_reset" {
            tap("qsystem");
            assert_eq!(
                w.get_tiles()
                    .iter()
                    .filter(|t| t.action.starts_with("syscmd:") && t.kind == 5)
                    .count(),
                1
            );
            assert_eq!(tile(w, &id).kind, 5);
            shot("selected-system-test.png")?;
            act("dismiss");
        }
        undo();
    }
    for press in 1..6 {
        open();
        tap(&format!("trig:{press}"));
        tap("qsystem");
        tap("syscmd:18");
        verify("controller_action turn_to_face_direction");
        assert_eq!(w.get_trigger_index(), press);
        assert_eq!(
            state.borrow().profile.command_label(0, 0).0,
            "xinput_button A"
        );
        undo();
    }
    // Exercise one or more controls in each device group and check the VDF,
    // not just the displayed name. The second element is the visible keycap.
    for (tab, label, cmd) in [
        (0, "PgDn", "key_press PAGE_DOWN"),
        (0, "PrtSc", "key_press PRINT_SCREEN"),
        (0, "/", "key_press FORWARD_SLASH"),
        (0, "W", "key_press W"),
        (3, "7", "key_press KEYPAD_7"),
        (3, "+", "key_press KEYPAD_PLUS"),
        (3, "回车", "key_press KEYPAD_ENTER"),
        (1, "滚轮 ↑", "mouse_wheel SCROLL_UP"),
        (1, "侧键2", "mouse_button FORWARD"),
        (2, "↑", "xinput_button DPAD_UP"),
        (2, "R3", "xinput_button JOYSTICK_RIGHT"),
    ] {
        open();
        tap(&format!("keys:{tab}"));
        let key = w
            .get_tiles()
            .iter()
            .find(|t| t.action.starts_with("key:") && t.label == label)
            .unwrap();
        tap(key.action.as_str());
        verify(cmd);
        undo();
    }
    // Exercise the two parameterized actions through the compact mouse page,
    // including rejected edits, a fresh VDF parse and editing the same row.
    for (id, input, command, value, caption, image) in [
        (
            "mousecoord:0",
            "1234, 567",
            "controller_action MOUSE_POSITION 1234 567",
            "1234, 567",
            "鼠标定位 (1234, 567)",
            "quick-mouse-position-test.png",
        ),
        (
            "mousecoord:1",
            "-120， 35",
            "controller_action mouse_delta -120 35",
            "-120, 35",
            "鼠标偏移 (-120, 35)",
            "quick-mouse-delta-test.png",
        ),
    ] {
        open();
        tap("keys:1");
        tap(id);
        assert!(w.get_modal() && w.get_block_sync());
        assert_eq!(w.get_entry(), "0, 0");
        w.set_entry("12,".into());
        tap("ok");
        assert!(w.get_modal());
        assert_eq!(state.borrow().profile.text, original);
        w.set_entry(input.into());
        tap("ok");
        verify(command);
        let saved = state.borrow().profile.text.clone();
        let parsed = Profile::parse(saved.clone())?;
        assert_eq!(parsed.command_label(0, 0).0, command);
        assert_eq!(parsed.sets[0].rows[0].output, caption);
        tap("keys:1");
        assert_eq!(tile(w, id).kind, 5);
        // The editor composes the arrow with a translated value. The parsed
        // VDF above and the diagram callout below remain language-neutral.
        let value_label = crate::i18n::tr(caption);
        if crate::i18n::auditing_english() {
            let expected = if id == "mousecoord:0" {
                "Move to (1234, 567)"
            } else {
                "Move by (-120, 35)"
            };
            assert_eq!(value_label, expected);
        }
        let summary = format!("→   {value_label}");
        assert!(
            w.get_tiles()
                .iter()
                .any(|t| t.verbatim && t.label == summary.as_str())
        );
        let callout = if id == "mousecoord:0" {
            "定位 1234,567"
        } else {
            "偏移 -120,35"
        };
        assert!(w.get_tiles().iter().any(|t| t.label == callout));
        shot(image)?;
        tap(id);
        assert_eq!(w.get_entry(), value);
        if id == "mousecoord:1" {
            shot("quick-mouse-input-test.png")?;
        }
        w.set_entry("999, -999".into());
        tap("cancelentry");
        assert!(!w.get_modal());
        assert_eq!(state.borrow().profile.text, saved);
        undo();
    }
    // Add to an unbound trigger without replacing the existing regular press.
    for press in 1..6 {
        open();
        tap(&format!("trig:{press}"));
        tap("keys:1");
        let index = press % 2;
        tap(&format!("mousecoord:{index}"));
        w.set_entry("-10, 40".into());
        tap("ok");
        let cmd = picker::MOUSE_MOTIONS[index as usize].1;
        verify(&format!("{cmd} -10 40"));
        assert_eq!(w.get_trigger_index(), press);
        assert_eq!(
            state.borrow().profile.command_label(0, 0).0,
            "xinput_button A"
        );
        undo();
    }
    open();
    tap("qsystem");
    w.set_entry("Named output".into());
    tap("picksearch");
    w.set_entry("camera_reset".into());
    tap("ok");
    assert_eq!(w.get_entry(), "Named output");
    tap("syscmd:16");
    verify("controller_action camera_reset");
    assert_eq!(state.borrow().profile.command_label(0, 0).1, "Named output");
    undo();
    // The same page also remains reachable from an existing macro group.
    // A camera sub-command must not replace the first gamepad binding.
    open();
    tap("keys:0");
    tap("macro");
    assert!(w.get_timeline());
    w.invoke_drag(0, 0, 0);
    w.invoke_operate("block:0:0".into(), 2);
    assert!(w.get_choosing_command());
    w.invoke_drag(0, 1, 1);
    assert!(!w.get_choosing_command());
    w.invoke_drag(0, 0, 0);
    tap("simul");
    tap("picktab:3");
    tap("special:7");
    let field = tile(w, "mousereturn:on");
    assert!(field.y > w.get_macro_top() + 300);
    tap("cancelentry");
    tap("picktab:5");
    assert!(w.get_timeline() && !w.get_modal());
    let bottom = tile(w, "picktab:5");
    assert!(
        w.get_tiles()
            .iter()
            .filter(|t| t.action.starts_with("syscmd:"))
            .all(|t| t.y >= bottom.y + bottom.h)
    );
    shot("macro-system-test.png")?;
    assert_eq!(
        w.get_tiles()
            .iter()
            .filter(|t| t.action.starts_with("syscmd:"))
            .count(),
        19
    );
    tap("syscmd:16");
    assert!(w.get_timeline() && !w.get_modal());
    let block = w.get_blocks().row_data(0).unwrap();
    assert!(
        block.contains("手柄") && block.contains("重置视角"),
        "{block}"
    );
    tap("ma:2");
    assert!(!w.get_timeline());
    {
        let p = &state.borrow().profile;
        assert_eq!(p.command_label(0, 0).0, "xinput_button A");
        assert_eq!(p.command_label(0, 1).0, "controller_action camera_reset");
    }
    open();
    tap("macro");
    assert!(w.get_blocks().row_data(0).unwrap().contains("重置视角"));
    act("escape");
    undo();
    open();
    let prior_status = w.get_status();
    tap("macro");
    let normal = w.get_delay();
    tap("delaybase");
    w.set_entry("1001".into());
    act("ok");
    assert_eq!(w.get_delay(), normal);
    if w.get_modal() {
        act("cancelentry");
    }
    assert!(!w.get_tiles().iter().any(|t| t.action == "ma:16"));
    act("escape");
    act("nav:3");
    tap("extended_sequences");
    let stored = || -> bool {
        desktop::extends_sequences(
            &serde_json::from_slice(&std::fs::read(pref_dir.join("settings.json")).unwrap())
                .unwrap(),
        )
    };
    assert!(w.get_extended_sequences() && stored(), "{}", w.get_status());
    shot("settings-extended-test.png")?;
    act("nav:0");
    // A second input gets the same limit without any per-macro opt-in.
    w.invoke_select_row(1);
    redraw();
    tap("macro");
    tap("delaybase");
    w.set_entry("60000".into());
    tap("ok");
    assert_eq!(w.get_delay(), "60000");
    tap("ma:1");
    assert!(!w.get_timeline());
    assert_eq!(state.borrow().profile.text, original);
    open();
    tap("macro");
    tap("delaybase");
    w.set_entry("60001".into());
    act("ok");
    assert_eq!(w.get_delay(), normal);
    if w.get_modal() {
        act("cancelentry");
    }
    tap("delaybase");
    w.set_entry("3000".into());
    act("ok");
    assert_eq!(w.get_delay(), "3000");
    w.invoke_drag(0, 0, 0);
    tap("delayadd");
    assert_eq!(w.get_blocks().row_data(1).unwrap(), "3000 ms");
    w.invoke_operate("block:0:1".into(), 2);
    assert!(w.get_modal());
    w.set_entry("60000".into());
    act("ok");
    assert_eq!(w.get_blocks().row_data(1).unwrap(), "60000 ms");
    shot("extended-macro-test.png")?;
    tap("ma:2");
    assert!(!w.get_timeline(), "{}", w.get_status());
    assert_eq!(w.get_blocks().row_count(), 0);
    assert_eq!(w.get_delay(), normal);
    let saved = state.borrow().profile.text.clone();
    assert!(saved.contains(r#""delay_end" "60000""#));
    assert!(state.borrow().delays.has_rules());
    act("undo");
    assert_eq!(state.borrow().profile.text, original);
    assert!(!state.borrow().delays.has_rules());
    act("redo");
    assert_eq!(state.borrow().profile.text, saved);
    open();
    tap("macro");
    assert_eq!(w.get_blocks().row_data(1).unwrap(), "60000 ms");
    tap("delaybase");
    assert!(
        w.get_tiles()
            .iter()
            .any(|t| t.label.contains("60000 ms") && t.label.contains("范围"))
    );
    act("cancelentry");
    act("escape");
    // Simulate an external clamp in memory. Never touch a user's Steam layout.
    let clipped = saved.replace(r#""delay_end" "60000""#, r#""delay_end" "1000""#);
    state.borrow_mut().profile = Profile::parse(clipped.clone())?;
    state.borrow().draw(w, 0);
    open();
    tap("macro");
    assert_eq!(w.get_blocks().row_data(1).unwrap(), "1000 ms");
    shot("extended-recovery-test.png")?;
    tap("ma:17");
    assert_eq!(w.get_blocks().row_data(1).unwrap(), "60000 ms");
    act("escape");
    assert_eq!(state.borrow().profile.text, clipped);
    state.borrow_mut().profile = Profile::parse(saved.clone())?;
    act("nav:3");
    tap("extended_sequences");
    assert!(!w.get_extended_sequences() && !stored());
    act("nav:0");
    open();
    tap("macro");
    assert_eq!(w.get_blocks().row_data(1).unwrap(), "60000 ms");
    act("escape");
    assert_eq!(state.borrow().profile.text, saved);
    undo();
    open();
    // Invalidate an open picker as soon as an external revision replaces the rows.
    act("picker");
    assert!(!w.get_modal() && !w.get_block_sync() && tile(w, "picktab:0").w > 0);
    state.borrow().draw_external(w, 0);
    assert!(w.get_stale_mapping());
    act("key:0");
    assert_eq!(state.borrow().profile.text, original);
    assert!(!w.get_modal() && w.get_selected() == -1);
    assert!(w.get_status().contains("布局已由外部更新"));
    open();
    // This test leaves the original mapping active. Keep its deliberately
    // injected stale-edit warning out of unrelated visual fixtures.
    w.set_status(prior_status);
    Ok(())
}

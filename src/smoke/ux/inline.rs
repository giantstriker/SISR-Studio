//! Pointer checks for the shared mapping sidebar on a disposable layout.
use super::*;

pub(super) fn verify(
    w: &Studio,
    state: &Rc<RefCell<Editor>>,
    resize: &impl Fn(i32, i32),
    redraw: &impl Fn(),
    tap: &impl Fn(&str),
    shot: &impl Fn(&str) -> Result<(), Box<dyn std::error::Error>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let act = |id: &str| w.invoke_operate(id.into(), 0);
    let has = |id: &str| w.get_tiles().iter().any(|t| t.action == id);
    let snapshot = || state.borrow().profile.text.clone();
    // Exercise the shared mapping sidebar with real pointer clicks and
    // scroll events. No Steam process, controller or user layout is needed.
    let check_inline = || {
        for old in [
            "qadvanced",
            "qsettings",
            "advanced:gyro",
            "layoutedit:source",
            "layoutedit:gyro",
        ] {
            assert!(!has(old));
        }
        assert!(
            !w.get_modal() && w.get_vscroll_max() > 0 && w.get_vscroll_top() >= 135,
            "no inline scroll for {} / {}",
            w.get_input_name(),
            w.get_status()
        );
        let bottom = w.get_frame_h() - 65;
        assert_eq!(w.get_vscroll_top() + w.get_vscroll_view(), bottom);
        for t in w
            .get_tiles()
            .iter()
            .filter(|t| t.action.starts_with("inline:"))
        {
            assert!(t.y + t.crop_top >= w.get_vscroll_top() && t.y + t.h - t.crop_bottom <= bottom);
            assert!(
                t.crop_top + t.crop_bottom < t.h
                    && t.x >= w.get_frame_w() - 435
                    && t.x + t.w <= w.get_frame_w() - 15
            );
        }
    };
    let original_theme = w.get_theme_index();
    w.set_theme_index(1);
    w.invoke_hot("右摇杆上".into());
    redraw();
    check_inline();
    tap("qbehavior");
    tap("qvalue:3");
    check_inline();
    assert!(has("region-guide"));
    let current = snapshot();
    assert!(current.contains("mouse_region"));
    assert_eq!(w.get_vscroll_pos(), 0);
    shot("layout-inline-region.png")?;
    let shift_y = || {
        w.get_tiles()
            .iter()
            .find(|t| t.action == "qbehavior")
            .unwrap()
            .y
    };
    let fixed = shift_y();
    // Grab near the start (not the centre) and drag the real Slint thumb.
    let pointer = |y| slint::LogicalPosition::new((w.get_frame_w() - 9) as f32, y as f32);
    let from = pointer(w.get_vscroll_top() + 8);
    let to = pointer(w.get_vscroll_top() + 97);
    let button = PointerEventButton::Left;
    w.window()
        .dispatch_event(WindowEvent::PointerMoved { position: from });
    w.window().dispatch_event(WindowEvent::PointerPressed {
        position: from,
        button,
    });
    assert_eq!(w.get_vscroll_pos(), 0);
    w.window()
        .dispatch_event(WindowEvent::PointerMoved { position: to });
    w.window().dispatch_event(WindowEvent::PointerReleased {
        position: to,
        button,
    });
    assert!(w.get_vscroll_pos() > 0);
    assert_eq!(fixed, shift_y());
    assert_eq!(current, snapshot());
    w.invoke_vscroll_changed(0);
    w.invoke_scrolled(150, 410, 2);
    assert_eq!(w.get_vscroll_pos(), 0);
    w.invoke_scrolled(w.get_frame_w() - 170, 355, 3);
    check_inline();
    assert!(w.get_vscroll_pos() > 0);
    assert_eq!(shift_y(), fixed);
    let bar = inline_field(w, "slide", "position_x");
    tap(&bar);
    assert_eq!(
        state
            .borrow()
            .profile
            .read_setting(0, 0, "右摇杆", "position_x")
            .as_deref(),
        Some("50")
    );
    let stale = snapshot();
    act(&format!("{bar}:88000"));
    assert_eq!(stale, snapshot());
    let value = inline_field(w, "value", "position_x");
    tap(&value);
    let numeric = w.get_tiles().iter().find(|t| t.kind == 3).unwrap();
    assert!(
        numeric.x >= w.get_frame_w() - 435 && numeric.crop_top == 0 && numeric.crop_bottom == 0
    );
    w.set_entry("101".into());
    tap("ok");
    assert_eq!(snapshot(), stale);
    assert!(has("ok"));
    w.set_entry("73".into());
    tap("ok");
    assert_eq!(
        state
            .borrow()
            .profile
            .read_setting(0, 0, "右摇杆", "position_x")
            .as_deref(),
        Some("73")
    );
    let before_scroll = snapshot();
    w.invoke_vscroll_changed(336);
    check_inline();
    assert!(
        w.get_tiles()
            .iter()
            .any(|t| t.help_key == "field:position_x" && t.kind == 14 && t.seq == 73000)
    );
    assert_eq!(snapshot(), before_scroll);
    shot("layout-inline-scroll.png")?;
    let remove = inline_field(w, "unset", "position_x");
    tap(&remove);
    assert!(
        state
            .borrow()
            .profile
            .read_setting(0, 0, "右摇杆", "position_x")
            .is_none()
    );
    act("undo");
    assert_eq!(
        state
            .borrow()
            .profile
            .read_setting(0, 0, "右摇杆", "position_x")
            .as_deref(),
        Some("73")
    );
    w.invoke_hot("右摇杆上".into());
    redraw();
    let stable = snapshot();
    w.invoke_vscroll_changed(i32::MAX);
    check_inline();
    assert_eq!(w.get_vscroll_pos(), w.get_vscroll_max());
    assert_eq!(shift_y(), fixed);
    act("pageup");
    assert!(w.get_vscroll_pos() < w.get_vscroll_max());
    assert_eq!(stable, snapshot());
    tap("qbehavior");
    tap("qvalue:4");
    check_inline();
    assert_eq!(w.get_vscroll_pos(), 0);
    let choice = inline_field(w, "list", "deadzone_enable_type");
    tap(&choice);
    act("escape");
    assert!(has(&choice) && !w.get_modal());
    tap(&choice);
    let entry = w
        .get_tiles()
        .iter()
        .find(|t| {
            t.action.starts_with("inline:set:")
                && t.help_key == "field:deadzone_enable_type"
                && t.action.ends_with(":2")
        })
        .unwrap();
    tap(&entry.action);
    assert_eq!(
        state
            .borrow()
            .profile
            .read_setting(0, 0, "右摇杆", "deadzone_enable_type")
            .as_deref(),
        Some("2")
    );
    // The native anti-deadzone switch gates two dependent rows. It must
    // keep the editor in the same panel and never write the sliders on view.
    let custom = snapshot();
    let toggle = inline_field(w, "set", "deadzone_adv_settings");
    let key = toggle.rsplit_once(':').unwrap().0;
    tap(&format!("{key}:1"));
    // The fixture has fine tuning enabled. Selecting it twice is idempotent.
    assert_eq!(snapshot(), custom);
    let toggle = inline_field(w, "set", "deadzone_adv_settings");
    tap(&format!("{}:0", toggle.rsplit_once(':').unwrap().0));
    check_inline();
    assert_eq!(
        state
            .borrow()
            .profile
            .read_setting(0, 0, "右摇杆", "deadzone_adv_settings")
            .as_deref(),
        Some("0")
    );
    for pos in (0..w.get_vscroll_max() + 161).step_by(160) {
        w.invoke_vscroll_changed(pos);
        assert!(
            !w.get_tiles()
                .iter()
                .any(|t| t.help_key.starts_with("field:anti_deadzone"))
        );
    }
    let pos = w.get_vscroll_pos();
    for (action, value) in [("undo", "1"), ("redo", "0"), ("undo", "1")] {
        act(action);
        check_inline();
        assert_eq!(w.get_input_name(), "右摇杆上");
        assert_eq!(w.get_vscroll_pos(), pos);
        assert_eq!(
            state
                .borrow()
                .profile
                .read_setting(0, 0, "右摇杆", "deadzone_adv_settings")
                .as_deref(),
            Some(value)
        );
    }
    assert_eq!(snapshot(), custom);
    inline_field(w, "slide", "anti_deadzone");
    inline_field(w, "slide", "anti_deadzone_buffer");
    assert_eq!(snapshot(), custom);
    w.invoke_hot("中触控板".into());
    redraw();
    tap("qbehavior");
    tap("qvalue:3");
    check_inline();
    assert_eq!(w.get_vscroll_pos(), 0);
    shot("layout-inline-pad.png")?;
    w.invoke_vscroll_changed(w.get_vscroll_max());
    let extra = w
        .get_tiles()
        .iter()
        .find(|t| t.action.starts_with("inline:binding:"))
        .unwrap();
    let unmapped = snapshot();
    tap(&extra.action);
    assert!(has("le:done"));
    tap("le:done");
    assert!(has("qbehavior"));
    assert_eq!(snapshot(), unmapped);
    w.invoke_vscroll_changed(w.get_vscroll_max());
    tap("qinput:左触控板");
    assert_eq!(w.get_vscroll_pos(), 0);
    w.invoke_hot("左扳机".into());
    redraw();
    check_inline();
    w.invoke_vscroll_changed(w.get_vscroll_max());
    shot("layout-inline-trigger.png")?;
    act("quickgyro");
    check_inline();
    assert!(has("msbtn:open_calib"));
    w.invoke_vscroll_changed(w.get_vscroll_max());
    shot("layout-inline-gyro.png")?;
    let kept = snapshot();
    let ms_enabled = crate::motion_ms::enabled();
    crate::motion_ms::set_enabled_runtime(true);
    redraw();
    assert!(has("open_ms_gyro"));
    tap("open_ms_gyro");
    assert!(has("mnav:0") || has("dismiss"));
    act("dismiss");
    redraw();
    assert_eq!(kept, snapshot());
    w.invoke_vscroll_changed(318);
    assert!(has("msbtn:reset_defaults"));
    tap("msbtn:reset_defaults");
    assert!(has("msbtn:confirm_defaults") && w.get_vscroll_max() == 0);
    act("escape");
    check_inline();
    let curve = inline_field(w, "list", "ms_curve");
    assert!(has(&curve));
    let y = w
        .get_tiles()
        .iter()
        .find(|t| t.action == curve.as_str())
        .unwrap()
        .y;
    w.invoke_vscroll_changed(w.get_vscroll_pos() + y - w.get_vscroll_top() - 387);
    shot("layout-inline-ms.png")?;
    crate::motion_ms::set_enabled_runtime(ms_enabled);
    redraw();
    assert_eq!(kept, snapshot());
    resize(1120, 720);
    w.invoke_hot("右摇杆上".into());
    redraw();
    check_inline();
    let stable = snapshot();
    w.invoke_vscroll_changed(127);
    check_inline();
    shot("layout-inline-min.png")?;
    assert_eq!(stable, snapshot());
    act("closequick");
    assert_eq!(w.get_vscroll_max(), 0);
    // Walk all of the regular behavior selectors, including positions where
    // no group exists. Scrolling alone must never materialize VDF fields.
    let probe = |input: &str, mode: &str| {
        let kept = snapshot();
        let mut found = false;
        let max = w.get_vscroll_max();
        for pos in [0, max / 2, max] {
            w.invoke_vscroll_changed(pos);
            assert_eq!(w.get_vscroll_pos(), pos);
            let tiles = w.get_tiles();
            found |= tiles.iter().any(|t| {
                t.action.starts_with("inline:") && !t.action.starts_with("inline:binding:")
            });
            assert!(!has("qadvanced") && !has("qsettings") && !has("advanced:gyro"));
        }
        assert_eq!(found, mode != "disabled", "options {input} {mode}");
        assert_eq!(snapshot(), kept);
    };
    for (input, group) in [
        ("左摇杆上", "左摇杆"),
        ("右摇杆上", "右摇杆"),
        ("中触控板", "中触控板"),
        ("左触控板", "左触控板"),
        ("触控板", "触控板"),
    ] {
        w.invoke_hot(input.into());
        redraw();
        for (idx, (key, _)) in crate::advanced::quick_modes(group).iter().enumerate() {
            act("qbehavior");
            act(&format!("qvalue:{idx}"));
            assert_eq!(
                state.borrow().profile.quick_mode(0, group).as_deref(),
                Some(*key),
                "{input} {key}"
            );
            probe(input, key);
        }
    }
    for trigger in ["左扳机", "右扳机"] {
        w.invoke_hot(trigger.into());
        redraw();
        probe(trigger, "trigger");
    }
    act("quickgyro");
    for mode in 0..8 {
        act(&format!("gmode:{mode}"));
        assert_eq!(w.get_gyro(), mode);
        if mode == 6 {
            assert_eq!(w.get_input_name(), "陀螺仪上");
            for d in ["上", "下", "左", "右"] {
                act(&format!("gyrodir:{d}"));
                probe(&format!("gyro dpad {d}"), "dpad");
            }
            tap("gyro");
            assert_eq!(w.get_input_name(), "陀螺仪");
        }
        probe(
            &format!("gyro {mode} {}", w.get_input_name()),
            if mode == 0 { "disabled" } else { "on" },
        );
    }
    act("closequick");
    w.set_theme_index(original_theme);
    resize(1400, 880);
    Ok(())
}

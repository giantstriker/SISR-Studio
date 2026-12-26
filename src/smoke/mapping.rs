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
    assert!(w.get_modal() && w.get_block_sync());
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
        verify(cmd);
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
    // The same page also remains reachable from an existing macro group.
    // A camera sub-command must not replace the first gamepad binding.
    open();
    tap("keys:0");
    tap("macro");
    assert!(w.get_timeline());
    w.invoke_drag(0, 0, 0);
    tap("simul");
    tap("picktab:5");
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
    Ok(())
}

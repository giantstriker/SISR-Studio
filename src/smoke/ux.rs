//! Opt-in navigation and appearance checks for a disposable portable copy.
//! No access-mode, Steam editor, registration or device actions.
use super::*;
mod layout;
mod inline;
use slint::{
    Model,
    platform::{Key, PointerEventButton, WindowEvent},
};

// The rest of the appearance checks must see the original editor, including
// when a capture returns an error or a pointer assertion unwinds.
struct Restore<F: FnOnce()>(Option<F>);

impl<F: FnOnce()> Drop for Restore<F> {
    fn drop(&mut self) {
        if let Some(restore) = self.0.take() {
            restore();
        }
    }
}

fn controller_cards(w: &Studio, models: [&str; 3]) -> Vec<String> {
    w.get_tiles()
        .iter()
        .filter(|t| t.x < 189 && t.y >= w.get_frame_h() - 189)
        .filter(|t| models.contains(&t.label.as_str()))
        .map(|t| t.label.to_string())
        .collect()
}

fn touch_binding(
    w: &Studio,
    state: &Rc<RefCell<Editor>>,
    sample: &Path,
    resize: &impl Fn(i32,i32),
    redraw: &impl Fn(),
    click: &impl Fn(f32, f32),
    shot: &impl Fn(&str) -> Result<(), Box<dyn std::error::Error>>,
) -> Result<(), Box<dyn std::error::Error>> {
    // Edit an Xbox layout in memory. Keep the fixture, its undo/redo history
    // and the document labels used by the other previews intact.
    assert!(!w.get_syncing());
    let text = crate::catalog::physical_layout(&state.borrow().profile.text, "controller_xbox360")?;
    let mut demo = Editor::from_profile(sample, Profile::parse(text)?);
    demo.origin = Origin::Local(sample.to_owned());
    demo.path = None;
    let (file, path, kind) = (w.get_file(), w.get_document_path(), w.get_document_kind());
    let display = || {
        w.set_file(file.clone());
        w.set_document_path(path.clone());
        w.set_document_kind(kind.clone());
    };
    let (set, trigger, selection) = (w.get_set_index(), w.get_trigger_index(), w.get_selection());
    let (input, selected) = (w.get_input_name(), w.get_selected());
    let (status, entry, sync) = (w.get_status(), w.get_entry(), w.get_sync_result());
    let exported = w.get_exported_copy();
    let original = state.replace(demo);
    let _restore = Restore(Some(|| {
        state.replace(original);
        state.borrow().draw(w, set as usize);
        display();
        w.set_input_name(input);
        w.set_selected(selected);
        w.set_trigger_index(trigger);
        w.set_selection(selection);
        w.set_status(status);
        w.set_entry(entry);
        w.set_sync_result(sync);
        w.set_exported_copy(exported);
        redraw();
    }));
    state.borrow().draw(w, 0);
    redraw();
    let tile = |id: &str| {
        w.get_tiles()
            .iter()
            .find(|t| t.action == id && (id != "qcenter" || t.kind == 13))
            .unwrap_or_else(|| panic!("Missing touch mapping control {id}"))
    };
    let tap = |id: &str| {
        let t = tile(id);
        click((t.x + t.w / 2) as f32, (t.y + t.h / 2) as f32);
    };
    tap("qcenter");
    assert_eq!(w.get_input_name(), "中触控板");
    tap("qbehavior");
    // Tiles carry the source label. The view localizes it at draw time.
    let single = tile("qvalue:8");
    assert!(w.get_modal() && single.label.contains("单一按键"));
    assert!(crate::i18n::tr(&single.label).contains(crate::i18n::tr("单一按键").as_str()));
    tap("qvalue:8");
    tap("qbind:中触控板触摸");
    assert!(!w.get_modal() && !w.get_block_sync() && w.get_input_name() == "中触控板触摸");
    tap("picktab:0");
    let south = format!("key:{}", desktop::key_index(2, 0));
    assert_eq!(tile(&south).label, "A");
    tap(&south);
    display();
    redraw();
    assert!(!w.get_modal() && w.get_dirty());
    assert!(tile("qbind:中触控板触摸").label.contains('A'));
    let models = ["DualShock 4", "DualShock 4 (GIH)", "Xbox 360"];
    assert_eq!(controller_cards(w, models), models);
    assert_eq!(
        (w.get_mode(), w.get_target_mode(), w.get_virtual_model()),
        (0, -1, 1)
    );
    assert!(w.get_tiles().iter().any(|t| t.pad == 9 && t.label == "L1"));
    for id in ["qpad", "qcenter", "pad:17"] {
        assert!(w.get_tiles().iter().any(|t| t.kind == 13 && t.action == id));
    }

    // A is also bound to the face button in the fixture. Check the selected
    // touch row in both the edited VDF and its DS4 input-side conversion.
    let text = state.borrow().profile.text.clone();
    let ds4 = crate::catalog::physical_layout(&text, "controller_ps4")?;
    let row = usize::try_from(w.get_selected()).expect("selected touch mapping");
    // Only publish into a newly created directory inside the isolated QA
    // copy. Read back both files through the ordinary input-side publisher.
    let dir = sample.with_file_name("touch-output");
    fs::create_dir(&dir)?;
    let source = dir.join("gamepad.vdf");
    fs::write(&source, &text)?;
    crate::catalog::publish_physical(&source, &text, None, &ds4)?;
    for (path, expected, kind) in [
        (source, text, "controller_xbox360"),
        (dir.join("_studio_physical.vdf"), ds4, "controller_ps4"),
    ] {
        let encoded = fs::read_to_string(path)?;
        assert_eq!(encoded, expected);
        let profile = Profile::parse(encoded)?;
        assert_eq!(profile.controller, kind);
        assert_eq!(
            profile.quick_mode(0, "中触控板").as_deref(),
            Some("single_button")
        );
        assert_eq!(profile.sets[0].rows[row].source, "中触控板触摸");
        assert_eq!(profile.command_label(0, row).0, "xinput_button A");
    }
    shot("ds4-to-xbox-touch-bound.png")?;
    layout::verify(w, state, sample, resize, redraw, click, shot)
}

pub(super) fn check(
    w: &Studio,
    state: &Rc<RefCell<Editor>>,
    desk: &Rc<RefCell<desktop::Desk>>,
    root_dir: &Path,
    click: &impl Fn(f32, f32),
    shot: &impl Fn(&str) -> Result<(), Box<dyn std::error::Error>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = root();
    assert_eq!(root_dir, dir);
    assert!(
        dir.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("sisr-ux-qa-")
    );
    assert_eq!(crate::editor_files::root(), dir);
    desk.borrow_mut().fixture_settings = Some(dir.join("Data"));
    let scale: f32 = std::env::var("SISR_QA_SCALE")
        .unwrap_or_else(|_| "1".to_owned())
        .parse()?;
    assert!([1.0, 1.25, 1.5, 2.0].contains(&scale));
    let resize = |width: i32, height: i32| {
        let size = slint::LogicalSize::new(width as f32, height as f32);
        w.window().set_size(slint::PhysicalSize::new(
            (width as f32 * scale) as u32,
            (height as f32 * scale) as u32,
        ));
        w.window().dispatch_event(WindowEvent::ScaleFactorChanged {
            scale_factor: scale,
        });
        w.window().dispatch_event(WindowEvent::Resized { size });
        assert_eq!(w.window().scale_factor(), scale);
        assert_eq!((w.get_frame_w(), w.get_frame_h()), (width, height));
    };
    resize(1400, 880);
    let sample = dir.join("controller-test.vdf");
    assert_eq!(state.borrow().path.as_deref(), Some(sample.as_path()));
    let bytes = fs::read(&sample)?;
    let original = state.borrow().profile.text.clone();
    let act = |id: &str| w.invoke_operate(id.into(), 0);
    let key = |k: Key| {
        let text: slint::SharedString = k.into();
        w.window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        w.window().dispatch_event(WindowEvent::KeyReleased { text });
    };
    let tile = |id: &str| {
        w.get_tiles()
            .iter()
            .filter(|t| t.action == id)
            .last()
            .unwrap_or_else(|| panic!("Missing control {id}"))
    };
    let tap = |id: &str| {
        let t = tile(id);
        click((t.x + t.w / 2) as f32, (t.y + t.h / 2) as f32);
    };
    let right_click = |id: &str| {
        let t = tile(id);
        let position = slint::LogicalPosition::new((t.x + t.w / 2) as f32, (t.y + t.h / 2) as f32);
        let button = PointerEventButton::Right;
        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            w.window().dispatch_event(event);
        }
    };
    let has = |id: &str| w.get_tiles().iter().any(|t| t.action == id);
    let bounds = |ids: &[&str]| {
        assert!(!has("more"), "removed overflow menu is still reachable");
        let mut rects = vec![];
        for &id in ids {
            let t = w
                .get_tiles()
                .iter()
                .find(|t| t.action == id && t.y <= 144)
                .unwrap_or_else(|| panic!("Missing toolbar button {id}"));
            assert!(
                t.x >= 189 && t.x + t.w <= w.get_frame_w() && t.h >= 19 && t.w >= 18,
                "out of bounds {id}"
            );
            if id == "apply" {
                assert_eq!(t.x + t.w, w.get_frame_w() - 12, "unexpected toolbar gap");
            }
            for &(x, y, r, b, other) in &rects {
                assert!(
                    t.x + t.w <= x || t.x >= r || t.y >= b || t.y + t.h <= y,
                    "overlap: {id} and {other}"
                );
            }
            rects.push((t.x, t.y, t.x + t.w, t.y + t.h, id));
        }
    };
    w.set_game_mode(false);
    w.set_syncing(false);
    w.set_file("gamepad.vdf".into());
    w.set_document_path(r"C:\Steam\controller_config\SISR Studio\gamepad.vdf".into());
    w.set_document_kind("studio".into());
    w.set_status("请点击手柄按键开始映射".into());
    act("closequick");
    let init = w.get_theme_index();
    if std::env::var_os("SISR_QA_REOPEN").is_some() {
        assert_eq!(init, 2);
        assert!(
            w.get_extended_sequences(),
            "global macro setting lost on restart"
        );
        shot("reopened.png")?;
        return Ok(());
    }
    assert_eq!(init, 0);
    assert!(
        !w.get_extended_sequences(),
        "must start with standard timing"
    );
    // The physical controller and game output may differ during a reconnect.
    let old = (
        w.get_mode(),
        w.get_target_mode(),
        w.get_physical_count(),
        w.get_physical_model(),
        w.get_virtual_model(),
        w.get_first_visit(),
    );
    let redraw = || desk.borrow_mut().paint_now(w, &state.borrow().profile);
    // Dispatch real pointer events. A large card must stay absent on a pass-by
    // and after leaving the control, even if a delayed timer is still pending.
    let move_to = |x: i32, y: i32| {
        w.window().dispatch_event(WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(x as f32, y as f32),
        });
        slint::platform::update_timers_and_animations();
    };
    let hover = |id: &str| {
        let t = tile(id);
        move_to(t.x + t.w / 2, t.y + t.h / 2);
    };
    let dwell = || {
        std::thread::sleep(std::time::Duration::from_millis(745));
        slint::platform::update_timers_and_animations();
    };
    act("nav:3");
    redraw();
    assert!(tile("close_to_tray").x > tile("extended_sequences").x);
    assert!(!crate::tray::enabled());
    for expected in [true, false] {
        tap("close_to_tray");
        assert_eq!(crate::tray::enabled(), expected);
        assert_eq!(desktop::prefs()["CloseToTray"].as_bool(), Some(expected));
        redraw();
    }
    let notice = w.get_notice();
    w.set_notice("".into());
    hover("steam_polling");
    assert_eq!(w.get_help_slot(), -1);
    move_to(0, 0);
    dwell();
    assert_eq!(w.get_help_slot(), -1);
    hover("extended_sequences");
    assert_eq!(w.get_help_slot(), -1);
    dwell();
    assert!(
        w.get_help_slot() >= 0,
        "no hint, hover {} visible {}",
        w.get_hover_slot(),
        w.window().is_visible()
    );
    assert!(w.get_help_card().what.contains("60") && w.get_notice().is_empty());
    shot("settings-hint.png")?;
    tap("extended_sequences");
    assert!(w.get_extended_sequences() && w.get_help_slot() == -1);
    assert!(desktop::extends_sequences(&desktop::prefs()));
    move_to(0, 0);
    assert_eq!(w.get_help_slot(), -1);
    act("nav:0");
    redraw();
    hover("pad:0");
    dwell();
    assert!(w.get_help_slot() >= 0);
    let first_tip=w.get_help_card().what;
    hover("pad:1");
    dwell();
    assert!(w.get_help_slot() >= 0 && first_tip != w.get_help_card().what);
    shot("layout-button-help.png")?;
    hover("overview");
    dwell();
    assert!(w.get_help_slot() >= 0);
    shot("layout-hint.png")?;
    tap("overview");
    assert!(w.get_modal() && has("overview:close") && w.get_help_slot() == -1);
    act("dismiss");
    redraw();
    w.set_notice(notice);
    assert_eq!(state.borrow().profile.text, original);
    let before_output = (
        w.get_running(),
        w.get_output_active(),
        w.get_output_stage(),
        w.get_virtual_readback(),
    );
    let relay = desk.borrow().replay_relay;
    let selection = (
        w.get_input_name(),
        w.get_trigger_index(),
        w.get_selected(),
        w.get_selection(),
        w.get_entry(),
    );
    let restore = Restore(Some(|| {
        desk.borrow_mut().replay_relay = relay;
        w.set_mode(old.0);
        w.set_target_mode(old.1);
        w.set_physical_count(old.2);
        w.set_physical_model(old.3);
        w.set_virtual_model(old.4);
        w.set_first_visit(old.5);
        w.set_running(before_output.0);
        w.set_output_active(before_output.1);
        w.set_output_stage(before_output.2);
        w.set_virtual_readback(before_output.3);
        w.set_input_name(selection.0);
        w.set_trigger_index(selection.1);
        w.set_selected(selection.2);
        w.set_selection(selection.3);
        w.set_entry(selection.4);
    }));
    w.set_running(true);
    w.set_output_active(true);
    w.set_output_stage(4);
    w.set_virtual_readback(true);
    w.set_first_visit(false);
    w.set_physical_count(1);
    w.set_physical_model(crate::hid::gordon::NAME.into());
    w.set_target_mode(-1);
    redraw();
    for key in ["qpad", "pad:17", "source:左背键", "source:右背键", "quickgyro", "pad:7"] {
        assert!(has(key), "Gordon missing {key}");
    }
    assert!(!has("pad:8"));
    shot("gordon.png")?;
    let old_inputs = desk.borrow_mut().replay_inputs.replace(vec![
        ("qa-gordon".into(), crate::hid::gordon::NAME.into(), true),
        ("qa-sony".into(), "DualSense".into(), false),
    ]);
    let restore_inputs = Restore(Some(|| desk.borrow_mut().replay_inputs = old_inputs));
    let check_picker = |right: i32| {
        let active = tile("physicalpick:0:0");
        let other = tile("physicalpick:0:1");
        assert!(active.label.contains("Steam Controller") && active.label.starts_with("●"));
        assert!(other.label.contains("DualSense") && !other.label.starts_with("●"));
        assert!(active.x >= 189 && active.x + active.w <= other.x && other.x + other.w <= right);
        let devices = [active, other];
        let signals = w.get_tiles().iter().find(|t| t.kind == 10 && t.seq == 0).unwrap();
        let area = tile("shift:areas");
        for pad in devices {
            assert!(area.y + area.h <= pad.y && pad.y + pad.h <= signals.y);
        }
    };
    redraw();
    check_picker(1400);
    shot("gordon-multi.png")?;
    tap("qpad");
    assert_eq!(w.get_input_name(), "左触控板");
    resize(1120, 720);
    redraw();
    check_picker(1120 - 435);
    shot("gordon-multi-min.png")?;
    resize(1400, 880);
    drop(restore_inputs);
    redraw();
    assert!(!has("qinput:中触控板"));
    tap("pad:17");
    assert_eq!(w.get_input_name(), "触控板");
    act("closequick");
    redraw();
    for (pad, shoulder, touch) in [
        ("DualShock 4", "L1", true),
        ("DualSense", "L1", true),
        ("DualSense Edge", "L1", true),
        ("Xbox 360", "LB", false),
        ("Switch Pro", "L", false),
        ("Switch 2 Pro", "L", false),
    ] {
        w.set_physical_model(pad.into());
        // Only the presentation layer sees this relay. No device is attached.
        let controller = crate::controller::Controller::from_name(pad).unwrap();
        desk.borrow_mut().replay_relay = Some(controller);
        for mode in 0..3 {
            w.set_mode(mode);
            let output = crate::ps::wanted(mode) + 1;
            w.set_virtual_model(output);
            for target in [-1, (mode + 1) % 3] {
                w.set_target_mode(target);
                redraw();
                let relay_label = format!("{pad} (GIH)");
                let models = [pad, relay_label.as_str(), crate::pads::model_name(output)];
                let cards = controller_cards(w, models);
                assert_eq!(cards, models, "{pad} -> {mode}, pending {target}");
                if target == -1 {
                    assert_eq!(
                        w.get_tiles()
                            .iter()
                            .filter(|t| t.x < 189 && t.label == "已连接")
                            .count(),
                        3,
                        "{pad} -> {mode} should show three connected controllers"
                    );
                }
                let button = w
                    .get_tiles()
                    .iter()
                    .find(|t| t.pad == 9)
                    .expect("left shoulder");
                assert_eq!(
                    button.label.as_str(),
                    shoulder,
                    "{pad} -> {mode}, pending {target}"
                );
                for action in ["qpad", "qcenter", "pad:17"] {
                    assert_eq!(has(action), touch, "{action} on {pad} -> {mode}");
                }
                for (action, name, visible) in [
                    (
                        "source:左背键",
                        "左背键",
                        matches!(pad, "DualSense Edge" | "Switch 2 Pro"),
                    ),
                    (
                        "source:右背键",
                        "右背键",
                        matches!(pad, "DualSense Edge" | "Switch 2 Pro"),
                    ),
                    ("source:截屏键", "截屏键", pad.starts_with("Switch")),
                ] {
                    assert_eq!(has(action), visible, "{action} on {pad} -> {mode}");
                    if visible && mode == 0 && target == -1 {
                        if name == "截屏键" {
                            let square = w
                                .get_tiles()
                                .iter()
                                .find(|t| t.action == action && t.w < 50 && t.w == t.h)
                                .expect("Capture on the controller illustration");
                            click(
                                (square.x + square.w / 2) as f32,
                                (square.y + square.h / 2) as f32,
                            );
                            assert_eq!(w.get_input_name(), name);
                            act("closequick");
                            redraw();
                        }
                        tap(action);
                        assert_eq!(w.get_input_name(), name);
                        redraw();
                        if name == "左背键" {
                            shot(if pad == "DualSense Edge" {
                                "edge-to-xbox.png"
                            } else {
                                "switch2-to-xbox.png"
                            })?;
                        }
                        act("closequick");
                        redraw();
                        right_click(action);
                        assert_eq!(w.get_input_name(), name);
                        assert!(!w.get_modal() && has("picktab:0") && has("picksearch"));
                        key(Key::Escape);
                        assert!(!w.get_modal());
                        act("closequick");
                    }
                }
                if pad == "DualShock 4" && mode == 0 && target == -1 {
                    shot("ds4-to-xbox.png")?;
                    for (action, name) in [
                        ("qpad", "左触控板"),
                        ("qcenter", "中触控板"),
                        ("pad:17", "触控板"),
                    ] {
                        let t = w
                            .get_tiles()
                            .iter()
                            .find(|t| t.kind == 13 && t.action == action)
                            .unwrap();
                        click((t.x + t.w / 2) as f32, (t.y + t.h / 2) as f32);
                        assert_eq!(w.get_input_name().as_str(), name);
                        redraw();
                        assert!(has("qdevice"));
                        if action == "qcenter" {
                            shot("ds4-to-xbox-touch.png")?;
                        }
                        act("closequick");
                        redraw();
                    }
                    tap("pad:0");
                    assert_eq!(w.get_input_name(), "下方键");
                    shot("ds4-to-xbox-quick.png")?;
                    act("closequick");
                    touch_binding(w, state, &sample, &resize, &redraw, click, shot)?;
                    assert_eq!(state.borrow().profile.text, original);
                    assert_eq!(fs::read(&sample)?, bytes);
                }
                if pad == "Switch Pro" && mode == 1 && target == -1 {
                    shot("switch-to-ps.png")?;
                }
                if pad == "Xbox 360" && mode == 2 && target == -1 {
                    shot("xbox-to-switch.png")?;
                }
                // Start on a stick. A touchpad's own tabs would otherwise
                // make these controls visible even with a broken menu.
                act("pad:18");
                tap("qdevice");
                assert!(w.get_modal() && has("qinput:右摇杆上"));
                for action in ["qinput:左触控板", "qinput:中触控板", "qinput:触控板"] {
                    assert_eq!(
                        has(action),
                        touch,
                        "{pad} -> {mode}, pending {target}: {action}"
                    );
                }
                act("dismiss");
                act("closequick");
                assert_eq!(w.get_mode(), mode);
                assert_eq!(w.get_target_mode(), target);
            }
        }
    }
    assert_eq!(state.borrow().profile.text, original);
    // Read a pre-existing chord by clicking its physical button directly.
    // Change only an in-memory copy, leaving history, sync and the file alone.
    let rows = w.get_rows();
    let mut preview: Vec<_> = rows.iter().collect();
    let east = preview.iter().position(|r| r.source == "右方键").unwrap();
    let chord = state
        .borrow()
        .profile
        .update_cmd(0, east, "changeact", "5")?
        .write_setting(0, east, "", "chord_button", "button_a")?;
    assert_eq!(chord.sets[0].rows[east].chord_mask, Some(128));
    assert!(chord.sets[0].rows[east].chord_button.is_none());
    preview[east].trigger = chord.sets[0].rows[east].trigger.as_str().into();
    let profile = std::mem::replace(&mut state.borrow_mut().profile, chord);
    let restore_chord = Restore(Some(|| {
        state.borrow_mut().profile = profile;
        w.set_rows(rows);
    }));
    w.set_rows(slint::ModelRc::from(preview.as_slice()));
    for (pad, mode, shoulder, south) in [
        ("DualShock 4", 0, "L1", "×"),
        ("Switch Pro", 1, "L", "B"),
        ("Xbox 360", 2, "LB", "A"),
    ] {
        w.set_physical_model(pad.into());
        desk.borrow_mut().replay_relay = crate::controller::Controller::from_name(pad);
        w.set_mode(mode);
        w.set_virtual_model(crate::ps::wanted(mode) + 1);
        w.set_target_mode(-1);
        redraw();
        tap("pad:2");
        tap("trig:5");
        assert_eq!(w.get_selected(), -1);
        tap("chord");
        assert_eq!(tile("modifier:0").label.trim(), shoulder);
        assert_eq!(tile("modifier:6").label.trim(), south);
        tap("modifier:0");
        assert!(!w.get_modal());
        assert!(
            tile("chord")
                .label
                .split_whitespace()
                .any(|s| s == shoulder)
        );
        act("closequick");
        for target in [-1, (mode + 1) % 3] {
            w.set_target_mode(target);
            redraw();
            tap("pad:1");
            assert_eq!(w.get_input_name(), "右方键");
            assert_eq!(w.get_selected(), east as i32);
            assert_eq!(w.get_trigger_index(), 5);
            let label = tile("chord").label;
            assert!(
                label.split_whitespace().any(|s| s == south),
                "{pad}: {label}"
            );
            act("closequick");
        }
    }
    drop(restore_chord);
    drop(restore);
    redraw();
    assert_eq!(state.borrow().profile.text, original);
    for (idx, theme) in ["steam", "mist", "eclipse"].iter().enumerate() {
        act("nav:3");
        tap("themes");
        assert!(w.get_modal());
        if idx == 0 {
            key(Key::Tab);
            let index = w.get_focus_slot();
            assert!(index >= 0, "Tab must reach a visible control");
            let target = w.get_tiles().row_data(index as usize).unwrap();
            assert_eq!(target.action, "dismiss", "focus escaped the dialog");
            shot("theme-focus.png")?;
            key(Key::Return);
            assert!(!w.get_modal());
            tap("themes");
        }
        shot(&format!("{theme}-picker.png"))?;
        tap(&format!("theme:{theme}"));
        assert!(!w.get_modal());
        assert_eq!(w.get_theme_index(), idx as i32);
        assert_eq!(state.borrow().profile.text, original);
        // Selection and hover can change the border, never the title or
        // description style. Verify the final colors after theme conversion.
        let look = |key: &str| {
            let row = w.get_tiles().iter().find(|t| t.help_key == key).unwrap();
            let tiles = w.get_tiles();
            let mut text = tiles.iter().filter(|t| {
                t.x == row.x + 17 && t.y >= row.y && t.y < row.y + row.h && !t.label.is_empty()
            });
            let title = text.next().unwrap();
            let note = text.next().unwrap();
            (
                title.ink, title.font, title.bold, note.ink, note.font, note.bold,
            )
        };
        assert_eq!(look("steam_polling"), look("ms_gyro_toggle"));
        assert_eq!(look("steam_polling"), look("extended_sequences"));
        let ms_row = w.get_tiles().iter().find(|t| t.help_key == "ms_gyro_toggle" && t.h == 46).unwrap();
        assert!(tile("steam_polling").y < ms_row.y);
        assert!(ms_row.y < tile("extended_sequences").y);
        assert!(w.get_tiles().iter().any(|t| t.action == "ms_gyro_toggle"));
        w.invoke_operate("ms_gyro_toggle".into(), 0);
        assert!(crate::motion_ms::enabled());
        assert_eq!(state.borrow().profile.text, original);
        w.invoke_operate("ms_gyro_toggle".into(), 0);
        assert!(!crate::motion_ms::enabled());
        assert_eq!(state.borrow().profile.text, original);
        shot(&format!("{theme}-settings.png"))?;
        if idx == 1 {
            let original_games = std::mem::replace(
                &mut desk.borrow_mut().custom_games,
                (1..=11)
                    .map(|i| format!("D:/QA/Example {i}/Game-{i:02}.exe"))
                    .collect(),
            );
            tap("customgames");
            assert!(has("links:0") && has("gamenext") && !has("links:7"));
            tap("gamenext");
            shot("customgames.png")?;
            tap("links:10");
            assert!(has("backgames") && !has("usegroup:0"));
            shot("associations.png")?;
            tap("backgames");
            assert!(has("links:10"));
            key(Key::Escape);
            desk.borrow_mut().custom_games = original_games;
            act("nav:1");
            assert!(has("accessrefresh") && has("duplicatehelp"));
            shot("access.png")?;
            tap("duplicatehelp");
            assert!(w.get_modal());
            shot("double-input.png")?;
            key(Key::Escape);
            act("nav:5");
            for id in ["test","game","sets","buttons","left","right","reset","brand_xbox","brand_ps","brand_ns"] {
                assert!(has(&format!("rumb:{id}")), "missing motor control {id}");
            }
            shot("rumble.png")?;
            let saved_model = w.get_virtual_model();
            w.set_virtual_model(1);
            act("nav:6");
            tap("scope:output");
            assert!(has("scope:start") && !has("scope:stop"));
            assert_eq!(
                w.get_scope_text().row_data(1).unwrap(),
                crate::i18n::tr("虚拟 Xbox 360 没有六轴传感器").as_str()
            );
            shot("motion-idle.png")?;
            w.set_virtual_model(saved_model);
        }
        act("nav:0");
        for &(width, height) in &[(1120, 720), (1400, 880), (1920, 1080)] {
            resize(width, height);
            act("closequick");
            assert_eq!((w.get_frame_w(), w.get_frame_h()), (width, height));
            let ids = [
                "files",
                "apply",
                "savechanges",
                "sets",
                "layoutedit:global",
                "layoutedit:menus",
                "skin:0",
                "psmodels",
                "nsmodels",
                "overview",
            ];
            bounds(&ids);
            shot(&format!("{theme}-{width}.png"))?;
            if width == 1120 {
                tap("overview");
                assert!(has("overview:close") && !has("le:done"));
                shot(&format!("{theme}-summary.png"))?;
                tap("overview:close");
                tap("pad:15");
                tap("layoutedit:trigger");
                tap("le:tab:1");
                assert!(has("le:slide:2") && has("le:next"));
                shot(&format!("{theme}-layout.png"))?;
                tap("le:next");
                tap("le:prev");
                tap("le:done");
                act("closequick");
                assert!(!w.get_modal() && !has("native"));
                assert_eq!(state.borrow().profile.text, original);
            }
            if idx == 0 && width == 1120 {
                let file = w.get_file();
                w.set_file("SISR Studio • 2026 • Silver City • Controller with very long name and two action sets • 02.vdf".into());
                act("closequick");
                let index = w
                    .get_tiles()
                    .iter()
                    .position(|t| t.action == "files")
                    .unwrap();
                w.set_focus_slot(index as i32);
                shot("long-filename.png")?;
                w.set_focus_slot(-1);
                w.set_file(file);
                act("closequick");
            }
            w.invoke_hot("下方键".into());
            shot(&format!("{theme}-{width}-quick.png"))?;
            bounds(&ids);
            tap("listen");
            key(Key::Escape);
            assert!(!w.get_input_name().is_empty());
            if width == 1120 {
                tap("macro");
                assert!(w.get_timeline() && has("ma:2"));
                shot(&format!("{theme}-macro.png"))?;
                key(Key::Escape);
                assert!(!w.get_timeline());
            }
            assert_eq!(state.borrow().profile.text, original);
            act("closequick");
        }
        resize(1400, 880);
        act("closequick");
        w.set_first_visit(true);
        shot(&format!("{theme}-welcome.png"))?;
        tap("guide:0");
        assert!(w.get_modal() && !w.get_first_visit());
        for tab in 0..3 {
            act(&format!("guide:{tab}"));
            shot(&format!("{theme}-help{tab}.png"))?;
        }
        key(Key::Escape);
        assert!(!w.get_modal() && !w.get_game_mode());
        tap("details");
        assert!(w.get_modal() && has("copyinfo:status"));
        shot(&format!("{theme}-details.png"))?;
        if idx == 0 {
            let other = state.borrow().profile.replace(0, 0, "key_press F5")?;
            let stamp = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1797918368);
            let mut info = crate::sync::conflict::Conflict::new(
                &state.borrow(),
                &other.text,
                Some(&other),
                Some(stamp),
            );
            info.local.time = Some(stamp - std::time::Duration::from_secs(4));
            info.selection = crate::sync::conflict::Selection::Disk;
            info.copy = Some(PathBuf::from(
                r"C:\SISR Studio\Backups\session\draft-1048-20-gamepad.vdf",
            ));
            state.borrow_mut().conflict = Some(info);
            state.borrow().describe_conflict(w);
            act("details");
            assert!(has("ackconflict") && has("copyinfo:conflict"));
            shot("conflict.png")?;
            tap("ackconflict");
            assert!(w.get_conflict_summary().is_empty() && state.borrow().conflict.is_none());
        }
        key(Key::Escape);
        if idx == 0 {
            let status = w.get_status();
            notify(w, -1, "请先在 Steam 完成编辑，再保存 Studio 草稿");
            w.set_status(status);
            act("closequick");
            tap("lastissue");
            assert!(has("copyinfo:issue") && has("clearissue"));
            shot("last-issue.png")?;
            key(Key::Escape);
            assert!(has("lastissue"));
            tap("lastissue");
            tap("clearissue");
            assert!(!has("lastissue"));
        }
        w.set_panel_app(480);
        w.set_panel_name("Spacewar".into());
        w.set_game_mode(true);
        w.set_game("Spacewar".into());
        w.set_layout_game_id(480);
        w.set_document_app(480);
        w.set_document_kind("game".into());
        w.set_sync_result(3);
        shot(&format!("{theme}-panel.png"))?;
        assert!(has("applyreturn") && has("panelback") && !has("skin:0"));
        w.set_game_mode(false);
        w.set_panel_app(0);
        w.set_document_app(0);
        w.set_document_kind("studio".into());
        w.set_sync_result(0);
        act("nav:0");
    }
    assert_eq!(fs::read(&sample)?, bytes);
    assert_eq!(state.borrow().profile.text, original);
    let before = state.borrow().version;
    act("help");
    act("guide:2");
    tap("guide:practice");
    assert_eq!(w.get_document_kind(), "local");
    assert!(state.borrow().path.is_none());
    assert!(state.borrow().version != before);
    assert_eq!(state.borrow().profile.text, original);
    assert!(has("apply") && !has("savechanges"));
    assert_eq!(fs::read(&sample)?, bytes);
    shot("local-copy.png")?;
    Ok(())
}

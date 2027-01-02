//! UI regression scenarios, executed only by the --smoke entry point.
use super::*;
mod mapping;
mod signals;
mod gyro_zero;
mod game_panel;
mod ux;

type LayoutList = Rc<RefCell<Vec<(String, PathBuf)>>>;

// Keep all refreshes, including menu actions, on a deterministic catalogue.
// No live Steam layout names should appear in portable UI captures.
pub(super) struct TestCatalog(pub PathBuf);

const SAMPLE_LAYOUTS: [(&str, &str); 2] = [
    ("gamepad.vdf", include_str!("../templates/gamepad.vdf")),
    ("keyboard-mouse-fps.vdf", include_str!("../templates/keyboard-mouse-fps.vdf")),
];

impl TestCatalog {
    pub(super) fn new() -> std::io::Result<Self> {
        // Windows may reuse a process ID after an interrupted test. Reserve
        // a new name atomically and never reuse or delete the old directory.
        let path = loop {
            let path = std::env::temp_dir().join(format!("sisr-qa-{}-{}", std::process::id(), version()));
            match fs::create_dir(&path) {
                Ok(()) => break path,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        };
        let fixture = Self(path);
        let folder = fixture.0.join(PRODUCT_NAME);
        fs::create_dir(&folder)?;
        for (name, contents) in SAMPLE_LAYOUTS {
            fs::write(folder.join(name), contents)?;
        }
        Ok(fixture)
    }
}

impl Drop for TestCatalog {
    fn drop(&mut self) {
        let data = self.0.join("Data");
        let _ = fs::remove_file(data.join("settings.json"));
        let _ = fs::remove_dir(data);
        let folder = self.0.join(PRODUCT_NAME);
        for (name, _) in SAMPLE_LAYOUTS {
            let _ = fs::remove_file(folder.join(name));
        }
        let _ = fs::remove_dir(folder);
        let _ = fs::remove_dir(&self.0);
    }
}

#[test]
fn smoke_uses_an_isolated_catalogue_on_every_refresh() {
    let fixture = TestCatalog::new().unwrap();
    for _ in 0..2 {
        let (dirs, layouts) = catalog::smoke_inventory(&fixture.0);
        assert_eq!(dirs.len(), 1);
        assert_eq!(layouts.len(), 2);
        for ((label, path), (name, _)) in layouts.iter().zip(SAMPLE_LAYOUTS) {
            assert_eq!(label, &format!("{PRODUCT_NAME}   /   {name}"));
            assert_eq!(*path, fixture.0.join(PRODUCT_NAME).join(name));
        }
    }
    let path = fixture.0.clone();
    drop(fixture);
    assert!(!path.exists());
}

// Find an unclipped control in the same scrollable sidebar the user sees.
fn inline_field(w: &Studio, op: &str, key: &str) -> String {
    use slint::Model;
    let id = format!("inline:{op}:");
    let help = format!("field:{key}");
    for pos in (0..w.get_vscroll_max() + 161).step_by(160) {
        w.invoke_vscroll_changed(pos);
        if let Some(t) = w.get_tiles().iter().find(|t| {
            t.action.starts_with(&id)
                && t.help_key == help.as_str()
                && t.crop_top == 0
                && t.crop_bottom == 0
        }) {
            return t.action.to_string();
        }
    }
    panic!("missing {key}/{op}, {}", w.get_status());
}

pub(super) fn run(
    w: Studio,
    args: &[std::ffi::OsString],
    desk: Rc<RefCell<desktop::Desk>>,
    state: Rc<RefCell<Editor>>,
    files: LayoutList,
    destinations: LayoutList,
) -> Result<(), Box<dyn std::error::Error>> {
    // The fixture exercises editing Steam's gyro sliders and byte-exact
    // undo. Keep it independent of the user's MS setting and never convert
    // the supplied VDF. Restore the actual launch mode for the UI probes.
    let launch_ms = motion_ms::enabled();
    motion_ms::set_enabled_runtime(false);
    // A random sandbox path should not change a pixel comparison. Only the
    // label passed to the real renderer is fixed, never a filesystem path.
    desk.borrow_mut().snapshot_backup_label = Some(PathBuf::from(r"C:\SISR Studio QA\Backups"));
    w.show()?;
    w.window().set_size(slint::LogicalSize::new(1400., 880.));
    w.invoke_refresh();
    w.set_page(2);
    w.set_page(0);
    w.invoke_hot("下方键".into());
    assert_eq!(w.get_selected(), 0);
    w.invoke_follow("上方键".into(), true);
    assert_eq!(w.get_set_index(), 1);
    w.invoke_follow("上方键".into(), false);
    assert_eq!(w.get_set_index(), 0);
    let preview = |mode| {
        assert!(!w.get_running() && !w.get_stopping(), "smoke must remain offline");
        w.invoke_change_mode(mode);
        assert_eq!(w.get_mode(), mode, "preview did not switch to the requested family");
    };
    w.set_syncing(true);
    preview(2);
    preview(0);
    preview(1);
    w.invoke_change_set(1);
    assert!(w.get_syncing());
    w.set_syncing(false);
    assert_eq!(w.get_set_index(), 1);
    w.invoke_change_set(0);
    w.invoke_select_row(0);
    let captions = std::cell::RefCell::new(Vec::new());
    let shot = |file: &str| -> Result<(), Box<dyn std::error::Error>> {
        desk.borrow_mut().paint_now(&w, &state.borrow().profile);
        let image = w.window().take_snapshot()?;
        if std::env::var_os("SISR_QA_HINTS").is_some() {
            let hints=desk.borrow().check_hints(&w,file);
            let mut out=fs::OpenOptions::new().create(true).append(true)
                .open(root().join("qa-hints.log"))?;
            use std::io::Write;
            writeln!(out, "{}", serde_json::json!([file,hints]))?;
        }
        if crate::i18n::auditing_english() {
            use slint::Model;
            for t in w.get_tiles().iter().filter(|t| !t.icon && !t.verbatim && !t.label.is_empty()) {
                captions.borrow_mut().push((
                    file.to_string(), t.label.to_string(), crate::i18n::tr(t.label.as_str()),
                    t.w - if t.clock {18} else {0}, t.h, t.font, t.bold, t.action.to_string()
                ));
            }
        }
        let mut encoder = png::Encoder::new(
            fs::File::create(root().join(file))?,
            image.width(),
            image.height(),
        );
        encoder.set_color(png::ColorType::Rgba);
        encoder.write_header()?.write_image_data(image.as_bytes())?;
        Ok(())
    };
    let backup_editor = if let Some(file) = args.get(1) {
        let sample = Editor::load(Path::new(file))?;
        let old = state.replace(sample);
        state.borrow().draw(&w, 0);
        w.invoke_hot("下方键".into());
        w.set_game_mode(true);
        Some(old)
    } else {
        None
    };
    let mut stick_log = String::new();
    let redraw = || desk.borrow_mut().paint_now(&w, &state.borrow().profile);
    shot("layout-test.png")?;
    if backup_editor.is_some() {
        use slint::platform::{PointerEventButton, WindowEvent};
        let click = |x: f32, y: f32| {
            let position = slint::LogicalPosition::new(x, y);
            w.window()
                .dispatch_event(WindowEvent::PointerMoved { position });
            w.window().dispatch_event(WindowEvent::PointerPressed {
                position,
                button: PointerEventButton::Left,
            });
            w.window().dispatch_event(WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Left,
            });
        };
        if std::env::var_os("SISR_QA_DELETE_MENU").is_some() {
            use slint::Model;
            let mut p = state.borrow().profile.clone();
            let base = p.menus().len();
            for kind in 0..3 {
                p = p.virtual_edit(0, kind, 0, "newmenu", &format!("QA {kind}"))?;
            }
            state.borrow_mut().profile = p;
            state.borrow().draw(&w, 0);
            let act = |id: &str| { w.invoke_operate(id.into(), 0); redraw(); };
            act("pad:9");
            let tap_hold = |id: &str| {
                let tile=w.get_tiles().iter().find(|t| t.action==id).unwrap_or_else(||panic!("missing {id}"));
                assert!(tile.x>=w.get_frame_w()-435 && tile.x+tile.w<=w.get_frame_w());
                click((tile.x+tile.w/2) as f32,(tile.y+tile.h/2) as f32);
                redraw();
                assert!(!w.get_modal());
            };
            tap_hold("hold:open");
            shot("layout-hold-areas.png")?;
            tap_hold("hold:area:1");
            shot("layout-hold-menus.png")?;
            let menu=w.get_tiles().iter().find(|t| t.action.starts_with("hold:use:")).unwrap();
            tap_hold(menu.action.as_str());
            tap_hold("hold:fire:2");
            shot("layout-hold-linked.png")?;
            tap_hold("hold:remove");
            tap_hold("hold:back");
            act("escape");
            assert!(w.get_tiles().iter().any(|t|t.action=="hold:open"));
            act("closequick");
            act("sets");
            act("setmenu:0");
            act("rename:0");
            act("dismiss");
            assert!(w.get_tiles().iter().any(|t| t.action == "rename:0"));
            act("escape");
            assert!(w.get_tiles().iter().any(|t| t.action == "rename"));
            act("dismiss");
            act("layoutedit:menus");
            for i in (base..base+3).rev() {
                act(&format!("le:{i}:0"));
                for button in ["le:0:1", "le:0:0"] {
                    act(button);
                    assert!(!w.get_modal());
                    for key in ["le:board", "picktab:1", "shiftpress:2"] {
                        assert!(w.get_tiles().iter().any(|t| t.action == key), "{key}");
                    }
                    act("dismiss");
                }
                act("le:0:0");
                act("picktab:1");
                act("listen");
                assert!(w.invoke_capture("m".into()));
                redraw();
                let save = |name: &str| {
                    w.set_entry(name.into());
                    let t = w.get_tiles().iter().find(|t| t.action == "savelabel").unwrap();
                    click((t.x + t.w / 2) as f32, (t.y + t.h / 2) as f32);
                    redraw();
                };
                let name = format!("123123中文菜单{i}");
                save(&name);
                let path = root().join("qa-menu-name.vdf");
                fs::write(&path, &state.borrow().profile.text)?;
                let loaded = Editor::load(&path)?;
                assert!(loaded.profile.text.contains(&format!("key_press M, {name},")), "{}", w.get_status());
                act("dismiss");
                act("le:0:0");
                assert_eq!(w.get_entry().as_str(), name.as_str());
                act("le:0:1");
                assert!(w.get_modal());
                let close = w.get_tiles().iter().find(|t| t.action == "dismiss" && t.w == 34 && t.h == 31).unwrap();
                click((close.x+17) as f32, (close.y+15) as f32);
                redraw();
                assert!(!w.get_modal() && w.get_tiles().iter().any(|t| t.action == "le:board"));
                act("le:0:0");
                assert_eq!(w.get_entry().as_str(), name.as_str());
                save("");
                assert!(!state.borrow().profile.text.contains(&name));
                act("dismiss");
                act("le:back");
                let id = format!("le:{i}:1");
                assert!(w.get_tiles().iter().any(|t| t.action == id.as_str()));
                let old = state.borrow().profile.text.clone();
                act(&id);
                act("le:0:0");
                assert_eq!(state.borrow().profile.text, old);
                act(&id);
                act("le:0:1");
                assert_eq!(state.borrow().profile.menus().len(), i);
            }
            w.hide()?;
            return Ok(());
        }
        if std::env::var_os("SISR_QA_PICK_LABEL").is_some() {
            use slint::Model;
            let act = |id: &str| w.invoke_operate(id.into(), 0);
            let initial = state.borrow().profile.command_label(0, 0);
            act("bind:0");
            assert!(w.get_tiles().iter().any(|t| t.action == "savelabel"));
            w.set_entry("测试显示名".into());
            act("savelabel");
            assert_eq!(state.borrow().profile.command_label(0, 0), (initial.0.clone(), "测试显示名".into()));
            act("dismiss");
            act("bind:0");
            assert_eq!(w.get_entry().as_str(), "测试显示名");
            w.set_entry("".into());
            act("savelabel");
            assert_eq!(state.borrow().profile.command_label(0, 0), (initial.0, String::new()));
            w.hide()?;
            return Ok(());
        }
        if let Some(dir) = std::env::var_os("SISR_QA_UX") {
            ux::check(&w, &state, &desk, Path::new(&dir), &click, &shot)?;
            w.hide()?;
            if !captions.borrow().is_empty() {
                fs::write(root().join("qa-ui-metrics.json"),serde_json::to_vec(&*captions.borrow())?)?;
            }
            return Ok(());
        }
        for (x, tab) in [(1132., 3), (1235., 1), (1337., 2), (1030., 0)] {
            use slint::Model;
            let id = format!("keys:{tab}");
            let tile = w.get_tiles().iter().find(|t| t.action == id).unwrap();
            assert!((tile.x as f32..(tile.x + tile.w) as f32).contains(&x));
            click(x, (tile.y + tile.h/2) as f32);
            assert_eq!(w.get_category(), tab, "quick palette tab {tab}");
        }
        let act = |id: &str| w.invoke_operate(id.into(), 0);
        // Opt-in pointer replay only in a disposable copy of the application.
        // An ordinary --smoke run must never save a curve or change a user file.
        if let Some(dir) = std::env::var_os("SISR_QA_MS_RESET") {
            use slint::Model;
            let folder = root();
            let fixture = folder.join("controller-test.vdf");
            assert_eq!(folder, PathBuf::from(dir));
            assert!(folder.file_name().unwrap().to_string_lossy().starts_with("sisr-curve-qa-"));
            assert_eq!(state.borrow().path.as_deref(), Some(fixture.as_path()));
            let key = motion_ms::profiles::vdf_profile_key(&fixture);
            let file = motion_ms::profiles::sidecar_path_for(&folder, &key);
            let initial = motion_ms::config();
            let reloaded = file.is_file();
            assert_eq!(initial.passes_through(), reloaded);
            let tap = |id: &str| {
                redraw();
                let b = w.get_tiles().iter().find(|t| t.action == id && t.h > 0).unwrap();
                click((b.x + b.w / 2) as f32, (b.y + b.h / 2) as f32);
                redraw();
            };
            let untouched = state.borrow().profile.text.clone();
            gyro_zero::check(&w, &act, &tap, &shot)?;
            assert_eq!(state.borrow().profile.text, untouched);
            assert_eq!(motion_ms::config(), initial);
            for mode in [1, 2, 3, 5] {
                act("quickgyro");
                act(&format!("gmode:{mode}"));
                assert_eq!(w.get_gyro(), mode);
                let original = state.borrow().profile.text.clone();
                motion_ms::set_enabled_runtime(true);
                if mode == 5 {
                    w.window().set_size(slint::LogicalSize::new(1120., 720.));
                }
                redraw();
                assert!(!w.get_modal() && w.get_vscroll_max() > 0);
                let sensitivity = inline_field(&w, "slide", "ms_sens");
                w.invoke_vscroll_changed(318);
                let pos = w.get_vscroll_pos();
                assert!(pos > 0 && w.get_tiles().iter().any(|t|
                    t.action == "msbtn:reset_defaults" && t.crop_top == 0 && t.crop_bottom == 0));
                shot(&format!("curve-{mode}.png"))?;
                tap("msbtn:reset_defaults");
                assert!(w.get_block_sync() && w.get_vscroll_max() == 0);
                shot(&format!("confirm-{mode}.png"))?;
                // The confirmation must block real sidebar edits and shortcuts.
                act(&format!("{sensitivity}:80000"));
                if mode == 2 {
                    let cancel = w.get_tiles().iter().find(|t| t.action == "dismiss" && t.label == "取消").unwrap();
                    click((cancel.x + cancel.w / 2) as f32, (cancel.y + cancel.h / 2) as f32);
                    redraw();
                } else {
                    act("escape");
                }
                assert!(!w.get_block_sync());
                assert_eq!(motion_ms::config(), initial);
                assert_eq!(w.get_vscroll_pos(), pos);
                assert_eq!(file.is_file(), reloaded);
                // First restore the non-default profile in the smallest window.
                // After reopening, confirm again for all four gyro behaviors.
                if mode == 5 || reloaded {
                    tap("msbtn:reset_defaults");
                    tap("msbtn:confirm_defaults");
                    assert!(motion_ms::enabled() && !w.get_block_sync());
                    assert_eq!(motion_ms::config(), motion_ms::MsGyroConfig::default());
                    assert!(file.is_file() && w.get_vscroll_pos() == pos);
                    assert!(w.get_tiles().iter().filter(|t| t.kind == 14)
                        .all(|t| t.y + t.crop_top >= w.get_vscroll_top()));
                    if !reloaded {
                        shot("restored.png")?;
                        inline_field(&w, "list", "ms_curve");
                        shot("unity-curve.png")?;
                    }
                }
                assert_eq!(state.borrow().profile.text, original);
                act("closequick");
                motion_ms::set_enabled_runtime(false);
                act("undo");
            }
            w.hide()?;
            return Ok(());
        }
        for live in [true, false] {
            use slint::Model;
            w.set_syncing(live);
            for loaded in [false, true] {
                w.set_layout_loaded(loaded);
                act("dismiss");
                let has = |id: &str| w.get_tiles().iter().any(|t| t.action == id);
                assert!(!has("gyro"));
                assert_eq!(has("sets"), loaded);
                for id in ["layoutedit:global","layoutedit:menus","overview"] {
                    assert_eq!(has(id), loaded);
                }
                assert!(!has("cursor") && !has("layoutedit"));
                assert!(has("apply"));
                assert_eq!(has("savechanges"), loaded, "a detached preview only offers export");
                let expected = if loaded { "应用到 Steam" } else { "另存副本" };
                assert!(w.get_tiles().iter().any(|tile| tile.action=="apply" && tile.label==expected));
                if !loaded {
                    for mouse in [0, 1] {
                        w.invoke_operate("sets".into(), mouse);
                        assert!(!has("set:0") && !has("newset"));
                    }
                }
            }
        }
        w.set_layout_loaded(state.borrow().path.is_some());
        act("dismiss");
        let folder = root().join("visual-tests");
        fs::create_dir_all(&folder)?;
        let show = |name: &str| shot(&format!("visual-tests/{name}.png"));
        crate::pads::verify_event_queue()?;
        game_panel::check(&w,&state,&shot,&click)?;
        for (idx, skin) in ["xbox", "ps", "switch"].iter().enumerate() {
            act("closequick");
            preview(idx as i32);
            show(skin)?;
            for &model in [[1u8].as_slice(),&[2,4,5],&[3,6]][idx] {
                for hardware in 0..3 {
                    signals::capture(&w,model,hardware,||{
                        if hardware==1 {show(&format!("signals-{model}"))?;}
                        Ok(())
                    })?;
                }
            }
            if idx==0 {
                signals::capture(&w,0,0,||show("signals-kbm"))?;
                signals::capture(&w,7,0,||show("signals-steam"))?;
            }
            w.invoke_hot("下方键".into());
            show(&format!("{skin}-quick"))?;
            if idx==2 {
                signals::capture(&w,6,1,||{
                    show("signals-quick")?;
                    assert!(w.get_signal_more().hidden_count>0);
                    assert!(w.get_signal_more().held.contains("Ctrl"));
                    for (x,y,save) in [(937.,833.,true),(195.,50.,false)]{
                        w.window().dispatch_event(WindowEvent::PointerMoved{
                            position:slint::LogicalPosition::new(x,y)
                        });
                        if save {show("signals-overflow")?;}
                    }
                    Ok(())
                })?;
            }
            // The WPF reference enumerates gamepad, keyboard, mouse.
            for (j, tab) in [2, 0, 1].into_iter().enumerate() {
                act(&format!("keys:{tab}"));
                show(&format!("{skin}-palette-{j}"))?;
            }
            act("keys:0");
        }
        preview(1);
        let pref_dir = desk.borrow().fixture_settings.clone().unwrap();
        mapping::quick(&w, &state, &redraw, &click, &shot, &pref_dir)?;
        stick_log.push_str("SDL queue + KBM-only + Steam slot + quick PASS\n");
        stick_log.push_str("Output replay 6 models x 3 physical skins + short tap + keyboard + mouse PASS\n");
        stick_log.push_str("Extended delays + limits + manual recovery + undo + stale selection PASS\n");
        stick_log.push_str("System/camera 19 commands + six activators + four mapping panels + byte-exact undo PASS\n");
        for (j, name) in edit::TRIGGERS.iter().enumerate() {
            act(&format!("trig:{j}"));
            show(&format!("trigger-{name}"))?
        }
        act("trig:0");
        for (cmd, s) in [
            ("sets", "set-list"),
            ("setmenu", "set-menu"),
            ("rename", "set-name"),
            ("pair", "set-switch"),
            ("layoutedit:global", "cursor-rules"),
        ] {
            act(cmd);
            show(s)?;
            act("dismiss");
        }
        act("macro");
        assert!(w.get_timeline());
        w.invoke_drag(0, 1, 1);
        act(&format!("key:{}", desktop::key_index(2, 1)));
        w.invoke_drag(0, 1, 1);
        act("delayadd");
        w.invoke_drag(0, 0, 0);
        act("laneflag:0:activator_invert_input:1");
        assert!(w.get_status().contains("序列 1"));
        mapping::toolbar(&w);
        show("macro")?;
        w.invoke_drag(0, 2, 2);
        w.invoke_operate("block:0:2".into(), 2);
        show("macro-delay")?;
        act("cancelentry");
        {
            use slint::Model;
            let drag = |a: i32, b: i32, c: i32, d: i32| {
                let point = |x, y| {
                    slint::LogicalPosition::new(
                        (w.get_macro_left() + x) as f32,
                        (w.get_macro_top() + y) as f32,
                    )
                };
                let position = point(a, b);
                w.window()
                    .dispatch_event(WindowEvent::PointerMoved { position });
                w.window().dispatch_event(WindowEvent::PointerPressed {
                    position,
                    button: PointerEventButton::Left,
                });
                let position = point(c, d);
                w.window()
                    .dispatch_event(WindowEvent::PointerMoved { position });
                w.window().dispatch_event(WindowEvent::PointerReleased {
                    position,
                    button: PointerEventButton::Left,
                });
            };
            act("ma:4");
            act("ma:4");
            act("lane:1");
            for _ in 0..3 {
                act("delayadd");
            }
            assert_eq!(w.get_blocks().row_count(), 3);
            drag(2, 70, 252, 120);
            assert!(
                w.get_tiles().iter().any(|v| v.label.contains("已选 3 块")),
                "missing marquee"
            );
            assert_eq!(w.get_lane_count(), 3);
            assert!(!w.invoke_macro_hit(26, 95).is_empty());
            drag(26, 95, 30, 166);
            assert_eq!(
                w.get_lane(),
                2,
                "status {} modal {}",
                w.get_status(),
                w.get_modal()
            );
            assert_eq!(w.get_blocks().row_count(), 3);
            act("ma:10");
            assert_eq!(w.get_blocks().row_count(), 3);
            act("ma:14");
            assert_eq!(w.get_blocks().row_count(), 6);
            act("ma:5");
            assert_eq!(w.get_blocks().row_count(), 3);
            for _ in 0..12 {
                act("delayadd");
            }
            assert!(w.get_macro_max() > 0);
            w.invoke_macro_scroll(0);
            let end = w.get_macro_width() - 5;
            drag(8, 291, end, 291);
            assert_eq!(w.get_macro_pos(), w.get_macro_max());
            drag(end, 291, 1, 291);
            assert_eq!(w.get_macro_pos(), 0);
            drag(2, 137, 250, 185);
            show("macro-selection")?;
            act("lane:1");
            act("ma:15");
            act("key:28");
            act("key:29");
            assert_eq!(w.get_blocks().row_count(), 2);
            assert!(w.get_blocks().row_data(0).unwrap().contains(" + "));
            act("laneflag:1:interruptable:0");
            act("laneflag:1:toggle");
            act("laneflag:1:toggle");
            act("laneflag:0:cycle");
            assert_eq!(w.get_lane(), 1);
            show("macro-combo")?;
            act("ma:15");
            let shortcut = |letter: &str| {
                let ctrl: slint::SharedString = slint::platform::Key::Control.into();
                w.window()
                    .dispatch_event(WindowEvent::KeyPressed { text: ctrl.clone() });
                w.window().dispatch_event(WindowEvent::KeyPressed {
                    text: letter.into(),
                });
                w.window().dispatch_event(WindowEvent::KeyReleased {
                    text: letter.into(),
                });
                w.window()
                    .dispatch_event(WindowEvent::KeyReleased { text: ctrl });
            };
            shortcut("c");
            assert_eq!(w.get_blocks().row_count(), 2);
            shortcut("v");
            assert_eq!(w.get_blocks().row_count(), 4);
            assert_eq!(w.get_blocks().row_data(0), w.get_blocks().row_data(2));
            act("key:30");
            assert_eq!(w.get_blocks().row_count(), 6);
        }
        act("dismiss");
        redraw();
        {
            use slint::Model;
            let tiles = w.get_tiles();
            assert!(
                tiles
                    .iter()
                    .any(|t| t.action == "overview" && t.w > 0 && t.h > 0)
            );
            assert!(
                !tiles
                    .iter()
                    .any(|t| t.action.starts_with("section:") || t.action == "view:1" || t.action == "native")
            );
            stick_log.push_str("Studio layout settings PASS\n");
        }
        act("props:0");
        show("binding-settings")?;
        let snapshot = state.borrow().profile.text.clone();
        w.set_entry("测试按键".into());
        act("savelabel");
        assert_eq!(state.borrow().profile.command_label(0, 0).1, "测试按键");
        act("dismiss");
        act("bind:0");
        assert_eq!(w.get_entry().as_str(), "测试按键");
        w.set_entry("新名称".into());
        act("savelabel");
        assert_eq!(state.borrow().profile.command_label(0, 0).1, "新名称");
        w.set_entry("".into());
        act("savelabel");
        assert_eq!(state.borrow().profile.command_label(0, 0).1, "");
        act("dismiss");
        act("undo");
        act("undo");
        act("undo");
        assert_eq!(state.borrow().profile.text, snapshot);
        act("props:0");
        act("vibration");
        act("vibrate:3");
        assert_eq!(
            state
                .borrow()
                .profile
                .read_setting(0, 0, "", "haptic_intensity")
                .as_deref(),
            Some("3")
        );
        act("dismiss");
        act("undo");
        assert_eq!(state.borrow().profile.text, snapshot);
        act("groupmode:左摇杆按下");
        act("groupvalue:7");
        assert_eq!(
            state
                .borrow()
                .profile
                .describe_group(0, "左摇杆按下")
                .unwrap()
                .1,
            "joystick_mouse"
        );
        act("undo");
        assert_eq!(state.borrow().profile.text, snapshot);
        for (src, name) in [
            ("方向上", "dpad"),
            ("下方键", "four_buttons"),
            ("左摇杆按下", "joystick_move"),
            ("触控板", "single_button"),
            ("菜单", "switches"),
            ("左扳机", "trigger"),
        ] {
            act(&format!("group:{src}"));
            show(&format!("group-{name}"))?;
            act("dismiss");
        }
        act("picker");
        for (idx, name) in [
            "pad",
            "keyboard",
            "numpad",
            "mouse",
            "actionset",
            "system",
        ]
        .iter()
        .enumerate()
        {
            act(&format!("picktab:{idx}"));
            show(&format!("picker-{name}"))?
        }
        act("dismiss");
        for (j, name) in ["gamepad-access", "backup", "settings", "setup"]
            .iter()
            .enumerate()
        {
            act(&format!("nav:{}", j + 1));
            // A background HID scan can finish on either side of this snapshot.
            // Fix only its display input, leaving access probes and actions live.
            desk.borrow_mut().snapshot_native_connected = (j == 0).then_some(true);
            show(name)?;
            desk.borrow_mut().snapshot_native_connected = None;
        }
        if args.iter().any(|arg| arg == "--check-backup-ui") {
            use slint::Model;
            let has = |id: &str| w.get_tiles().iter().any(|t| t.action == id);
            let press = |id: &str, button: PointerEventButton| {
                let tile = w
                    .get_tiles()
                    .iter()
                    .filter(|t| t.action == id)
                    .last()
                    .unwrap_or_else(|| panic!("missing tile {id}"));
                let position = slint::LogicalPosition::new(
                    (tile.x + tile.w / 2) as f32,
                    (tile.y + tile.h / 2) as f32,
                );
                w.window()
                    .dispatch_event(WindowEvent::PointerMoved { position });
                w.window()
                    .dispatch_event(WindowEvent::PointerPressed { position, button });
                w.window()
                    .dispatch_event(WindowEvent::PointerReleased { position, button });
            };
            let right_click = |id: &str| press(id, PointerEventButton::Right);
            let left = |id: &str| press(id, PointerEventButton::Left);
            // Refresh the v2 inventory without changing any rules. Stop at the confirmation
            // dialog, even when the physical hardware test is available.
            act("nav:1");
            assert!(!has("manage:1") && has("accessrefresh"));
            for _ in 0..3 {
                left("accessrefresh");
            }
            if has("accessrules") {
                left("accessrules");
                assert!(w.get_modal());
                show("access-list")?;
                act("dismiss");
            }
            if has("accesspad:0") {
                assert!(!has("shield"));
                left("accesspad:0");
                if has("shield") {
                    left("shield");
                    assert!(has("accesscommit"));
                    show("access-confirm")?;
                    act("dismiss");
                    assert!(!has("accesscommit"));
                }
                left("accesspad:0");
                assert!(!has("shield"));
            }
            // Only inspect menu actions. Do not confirm deletion or call Steam.
            let menu_root = std::env::temp_dir().join(format!(
                "sisr-menu-{}-{}",
                std::process::id(),
                version()
            ));
            fs::create_dir(&menu_root)?;
            let menu_fixture = menu_root.join("SISR Studio QA");
            fs::create_dir(&menu_fixture)?;
            let layout_suffixes = ["PS", "NS", "Xbox"];
            for label in layout_suffixes {
                fs::write(
                    menu_fixture.join(format!("sample__{label}.vdf")),
                    include_str!("../templates/gamepad.vdf"),
                )?;
            }
            act("nav:2");
            assert!(!has("normalize"));
            *destinations.borrow_mut() = vec![("SISR Studio".into(), menu_fixture.clone())];
            w.set_folders(ModelRc::from(
                [SharedString::from("SISR Studio")].as_slice(),
            ));
            w.set_catalog(ModelRc::from(
                [SharedString::from("SISR Studio   /   sample__PS.vdf")].as_slice(),
            ));
            *files.borrow_mut() = vec![(
                "SISR Studio   /   sample__PS.vdf".into(),
                menu_fixture.join("sample__PS.vdf"),
            )];
            act("folder:0");
            assert!(has("layout:0"));
            right_click("folder:0");
            assert!(!has("pastefile") && !has("pastelive") && !has("pastesnap"));
            left("layout:0");
            assert_eq!(w.get_page(), 2);
            assert!(has("copylive") && !has("pastelive") && !has("snapcopy"));
            left("liveoptions:0");
            assert!(has("trash") && has("backupone") && has("applyfile"));
            act("dismiss");
            right_click("layout:0");
            assert!(has("trash") && has("copylive") && has("applyfile") && !has("snapcopy"));
            show("backup-live-menu")?;
            left("trash");
            assert!(has("confirmdelete"));
            for label in layout_suffixes {
                assert_eq!(
                    w.get_tiles()
                        .iter()
                        .any(|t| t.label == format!("sample__{label}.vdf")),
                    label == "PS"
                );
            }
            show("backup-delete-confirm")?;
            act("dismiss");
            let snapshot_tile = |suffix: &str| {
                w.get_tiles()
                    .iter()
                    .find(|t| t.action.starts_with("snap:") && t.label.ends_with(suffix))
                    .unwrap_or_else(|| panic!("missing snapshot {suffix}"))
            };
            let manual = snapshot_tile(".046");
            let deleted = snapshot_tile(".051");
            assert!(manual.y < snapshot_tile(".045").y);
            assert!(deleted.y < snapshot_tile(".050").y);
            assert!(manual.x > deleted.x + deleted.w);
            show("backup-sections")?;
            left("snaplegacy");
            assert!(
                has("snapmanual") && has(deleted.action.as_str()) && !has(manual.action.as_str())
            );
            let latest = snapshot_tile(".067");
            assert!(latest.y < snapshot_tile(".066").y);
            if has("snapdown:2") {
                left("snapdown:2");
                assert!(has(deleted.action.as_str()) && !has(latest.action.as_str()));
            }
            left("snapmanual");
            assert!(has(manual.action.as_str()) && has(deleted.action.as_str()));
            let opens_file = |suffix: &str| {
                w.get_tiles()
                    .iter()
                    .any(|t| t.action == "snapfile:0" && t.label.ends_with(suffix))
            };
            left(deleted.action.as_str());
            assert!(opens_file("Deleted-1.vdf"));
            left(manual.action.as_str());
            assert!(opens_file("sample__PS.vdf"));
            assert!(has("layout:0") && has("snapfile:0"));
            left("snapgame");
            assert!(has("snapgroup:0"));
            left("snapgroup:0");
            left("snapfile:0");
            assert!(has("copysnap") && !has("snapcopy") && !has("pastesnap"));
            assert!(has("restoreselected") && has("history"));
            show("backup-panes")?;
            assert_eq!(w.get_page(), 2);
            left("snapoptions:0");
            assert!(has("readbackup") && has("restoreone"));
            act("dismiss");
            right_click("snapfile:0");
            assert!(
                has("copysnap")
                    && has("restoreone")
                    && has("revealbackup")
                    && has("trash")
                    && !has("snapcopy")
                    && !has("applyfile")
            );
            show("backup-snapshot-menu")?;
            left("copysnap");
            assert!(has("pastelive") && has("pastesnap"));
            right_click("livepane");
            assert!(has("pastelive"));
            act("dismiss");
            right_click("snappane");
            assert!(has("pastesnap"));
            act("dismiss");
            right_click("snapfile:0");
            left("trash");
            assert!(has("confirmdelete"));
            act("dismiss");
            act("nav:0");
            let mode = w.get_game_mode();
            w.set_game_mode(false);
            act("mode");
            desk.borrow_mut().preview_games(vec![
                (518030, "Aim Hero".into()),
                (824270, "KovaaK’s".into()),
            ]);
            redraw();
            assert!(has("selectgame:518030") && has("selectgame:824270"));
            assert!(has("game") && has("global"));
            show("running-games")?;
            act("dismiss");
            act("files");
            assert!(has("import") && has("create"));
            show("layout-files")?;
            let was_dirty = w.get_dirty();
            w.set_dirty(false);
            left("create");
            assert!(has("template:0") && has("template:1"));
            left("template:0");
            left("ok"); // Empty names must never publish a file.
            assert!(has("template:1"));
            left("template:1");
            w.set_entry("手柄布局示例".into());
            show("new-layout")?;
            act("dismiss");
            assert!(!has("template:0"));
            w.set_dirty(was_dirty);
            act("files");
            assert!(!w.get_tiles().iter().any(|t| t.label.contains("旧目录")));
            // Historical suffixes must not hide a file in another mode.
            let rows: Vec<_> = layout_suffixes
                .iter()
                .map(|suffix| {
                    let name = format!("sample__{suffix}.vdf");
                    (format!("SISR Studio   /   {name}"), menu_fixture.join(name))
                })
                .collect();
            let labels: Vec<_> = rows
                .iter()
                .map(|(label, _)| SharedString::from(label.as_str()))
                .collect();
            let old_files = files.replace(rows);
            w.set_catalog(ModelRc::from(labels.as_slice()));
            redraw();
            assert!(has("pick:0") && has("pick:1") && has("pick:2"));
            let initial = w.get_file();
            right_click("pick:0");
            assert!(
                has("trash") && has("openlayoutdir") && has("applyfile") && w.get_file() == initial
            );
            show("layout-delete-menu")?;
            left("trash");
            assert!(has("confirmdelete"));
            act("dismiss");
            files.replace(old_files);
            for label in layout_suffixes {
                fs::remove_file(menu_fixture.join(format!("sample__{label}.vdf")))?;
            }
            fs::remove_dir(menu_fixture)?;
            fs::remove_dir(menu_root)?;
            w.invoke_refresh();
            act("pick:999999");
            w.set_game_mode(mode);
            assert!(w.get_notice_kind() < 0 && w.get_notice().contains("失败"));
            show("switch-error")?;
            w.set_notice("".into());
            act("view:0");
            let fixture = Editor::load(Path::new(&args[1]))?;
            let original = state.replace(fixture);
            state.borrow().draw(&w, 0);
            {
                let mut e = state.borrow_mut();
                let p = e
                    .profile
                    .manage_set(0, 1, "临时操作集")
                    .unwrap()
                    .manage_set(0, 1, "保留操作集")
                    .unwrap();
                e.apply(&w, 0, Ok(p), "临时布局");
            }
            redraw();
            left("sets");
            right_click("set:0");
            assert!(!has("delset:0"));
            act("dismiss");
            left("sets");
            left("pickdelete");
            assert!(has("delset:1") && has("delset:2") && !has("delset:0"));
            left("delset:2");
            assert!(has("confirmdelete"));
            act("dismiss");
            assert_eq!(w.get_sets().row_count(), 3);
            left("sets");
            right_click("set:1");
            assert!(has("delset:1"));
            assert_eq!(w.get_set_index(), 0);
            show("set-row-menu")?;
            left("delset:1");
            assert!(has("confirmdelete"));
            left("confirmdelete");
            assert_eq!(w.get_sets().row_count(), 2);
            assert_eq!(w.get_sets().row_data(1).unwrap(), "保留操作集");
            act("undo");
            assert_eq!(w.get_sets().row_count(), 3);
            act("undo");
            w.set_notice("".into());
            act("skin:1");
            act("closequick");
            for (key, name) in [("pad:7", "左摇杆按下"), ("pad:8", "右摇杆按下")] {
                left(key);
                assert_eq!(w.get_input_name(), name);
                assert!(has("trig:0") && has("keys:0") && !has("qbehavior") && !has("qdevice"));
                if key == "pad:7" {
                    show("quick-stick-click")?;
                }
            }
            diagnostic::click_stick(&w, 18, 0.78, 0.);
            redraw();
            assert!(has("qbehavior") && !has("qinput:左摇杆按下"));
            left("qbehavior");
            assert!(has("qvalue:6") && has("qnew:2") && !has("qshift"));
            show("quick-stick-behaviors")?;
            left("qvalue:1");
            assert!(!has("qbind:左摇杆上") && !has("keys:0"));
            assert!(!has("qsettings") && !has("qadvanced") && !has("layoutedit:source"));
            assert!(w.get_vscroll_max() > 0 && w.get_vscroll_top() > 135 && !w.get_modal());
            show("quick-mouse-panel")?;
            let input = inline_field(&w, "value", "sensitivity");
            show("stick-mouse-inline")?;
            left(&input);
            w.set_entry("105".into());
            left("ok");
            assert_eq!(
                state
                    .borrow()
                    .profile
                    .read_setting(0, 0, "左摇杆", "sensitivity")
                    .as_deref(),
                Some("105")
            );
            assert_eq!(w.get_input_name(), "左摇杆上");
            assert_eq!(
                state
                    .borrow()
                    .profile
                    .quick_mode(0, "左摇杆按下")
                    .as_deref(),
                Some("joystick_mouse")
            );
            assert!(!has("shift:key:joystick") && !has("shift:mode:joystick"));
            left("shift:toggle:joystick");
            assert!(has("shift:button:左肩键") && !has("shift:choose:4"));
            left("shift:mode:joystick");
            assert!(!has("shift:button:左肩键") && has("shift:choose:4") && !w.get_modal());
            left("shift:choose:4");
            left("shift:key:joystick");
            assert!(!has("shift:choose:4"));
            left("shift:button:左肩键");
            assert_eq!(w.get_input_name(), "左摇杆上");
            assert_eq!(
                state
                    .borrow()
                    .profile
                    .mode_shift(0, "左摇杆按下")
                    .unwrap()
                    .1,
                "dpad"
            );
            act("closequick");
            left("qcenter");
            assert_eq!(w.get_input_name(), "中触控板");
            let mut touch = hid::Touch::default();
            touch.add(0.22, 0.23);
            pads::display_touch(&w, touch);
            show("touch-contact")?;
            touch.click = true;
            pads::display_touch(&w, touch);
            show("touch-click")?;
            touch.click = false;
            touch.add(0.79, 0.68);
            pads::display_touch(&w, touch);
            show("touch-dual")?;
            pads::display_touch(&w, hid::Touch::default());
            left("qbehavior");
            left("qvalue:7");
            assert!(has("qbind:中触控板触摸") && has("qbind:中触控板上"));
            assert!(!has("qsettings") && !has("qadvanced") && !has("layoutedit:source"));
            assert!(w.get_vscroll_max() > 0);
            w.invoke_vscroll_changed(w.get_vscroll_max());
            assert!(w.get_tiles().iter().any(|t| t.action.starts_with("inline:")));
            show("touch-inline")?;
            assert!(has("qinput:左触控板"));
            left("qinput:左触控板");
            assert_eq!(w.get_input_name(), "左触控板");
            left("qinput:中触控板");
            assert!(has("qbind:中触控板上"));
            left("qpad");
            assert_eq!(w.get_input_name(), "左触控板");
            left("qdevice");
            left("qinput:右摇杆上");
            assert_eq!(w.get_input_name(), "右摇杆上");
            left("pad:17");
            assert_eq!(w.get_input_name(), "触控板");
            left("qbehavior");
            assert!(has("qvalue:10") && has("qnew:2"));
            show("quick-touch-behaviors")?;
            left("qvalue:7");
            assert!(has("qbind:右触控板上"));
            show("quick-touch-panel")?;
            left("qbind:右触控板上");
            left("keys:0");
            left("key:28");
            assert!(has("macro") && !has("extra"));
            for (_, key) in crate::timeline::FLAGS {
                assert!(!has(&format!("flag:{key}")));
            }
            assert!(
                state.borrow().profile.sets[0]
                    .rows
                    .iter()
                    .any(|r| r.source == "右触控板上")
            );
            left("qbehavior");
            left("qnew:0");
            w.set_entry("测试菜单".into());
            act("ok");
            assert!(has("qslot:0"));
            left("qadd");
            assert!(has("qslot:4"));
            show("quick-touch-radial")?;
            state.replace(original);
            state.borrow().draw(&w, 0);
            redraw();
        }
        act("nav:0");
        act("view:0");
        diagnostic::verify_sticks(&w, redraw, &mut stick_log)?;
        assert_eq!(state.borrow().profile.text, snapshot);
        for i in stick::FIRST..stick::COUNT {
            diagnostic::click_stick(&w, i, 0.78, 0.);
            act("keys:0");
            act("key:28");
            let source = pads::NAMES[i];
            {
                let e = state.borrow();
                assert_eq!(e.profile.describe_group(0, source).unwrap().1, "dpad");
                assert!(
                    e.profile.sets[0]
                        .rows
                        .iter()
                        .enumerate()
                        .any(|(idx, r)| r.source == source
                            && e.profile
                                .command_label(0, idx)
                                .0
                                .eq_ignore_ascii_case("key_press W")),
                    "{source} not mapped: {}",
                    w.get_status()
                );
            }
            act("undo");
            assert_eq!(state.borrow().profile.text, snapshot);
        }
        stick_log.push_str("VDF 8 directional bindings + byte-exact undo PASS\n");
        for i in stick::FIRST..stick::COUNT {
            diagnostic::click_stick(&w, i, 0.78, 0.);
            act("key:28");
            assert!(w.get_dirty());
        }
        let assigned = state.borrow().profile.text.clone();
        diagnostic::verify_sticks(&w, redraw, &mut stick_log)?;
        assert_eq!(state.borrow().profile.text, assigned);
        for _ in stick::FIRST..stick::COUNT {
            act("undo");
        }
        assert_eq!(state.borrow().profile.text, snapshot);
        stick_log.push_str("All 8 bindings active and undo PASS\n");
        act("quickgyro");
        assert_eq!(w.get_input_name().as_str(), "陀螺仪");
        for (m, name, key) in [
            (1, "gyro-mouse", "gyro_speed_deadzone"),
            (4, "gyro-region", "position_x"),
        ] {
            act(&format!("gmode:{m}"));
            let slider = inline_field(&w, "slide", key);
            assert!(!w.get_modal());
            show(name)?;
            act(&format!("{slider}:50000"));
            assert_eq!(
                state
                    .borrow()
                    .profile
                    .read_setting(0, 0, "gyro", key)
                    .as_deref(),
                Some("50")
            );
            act("closequick");
            act("undo");
            act("undo");
            assert_eq!(state.borrow().profile.text, snapshot);
            act("quickgyro");
        }
        for (m, name) in [(2, "gyro-view"), (5, "gyro-deflection")] {
            act(&format!("gmode:{m}"));
            w.invoke_vscroll_changed(430);
            assert!(!w.get_modal() && w.get_vscroll_pos() > 0);
            show(name)?;
            act("closequick");
            act("undo");
            assert_eq!(state.borrow().profile.text, snapshot);
            act("quickgyro");
        }
        act("gmode:6");
        assert_eq!(w.get_input_name(), "陀螺仪上");
        act("gyrodir:右");
        assert_eq!(w.get_input_name(), "陀螺仪右");
        show("gyro-direction")?;
        act("undo");
        assert_eq!(state.borrow().profile.text, snapshot);
        act("quickgyro");
        act("gmode:3");
        assert_eq!(w.get_gyro(), 3);
        assert_eq!(w.get_input_name().as_str(), "陀螺仪");
        shot("quick-gyro-test.png")?;
        act("gyrokey:2");
        act("gyrokey:3");
        assert_eq!(w.get_input_name().as_str(), "陀螺仪");
        show("gyro-picker")?;
        w.invoke_vscroll_changed(430);
        assert!(!w.get_modal() && w.get_vscroll_pos() > 0);
        show("gyro-picker-settings")?;
        act("closequick");
        act("undo");
        act("undo");
        act("undo");
        assert_eq!(state.borrow().profile.text, snapshot);
        w.invoke_hot("下方键".into());
        act("trig:0");
        assert!(!w.get_dirty());
        assert!(!w.get_timeline());
    }
    motion_ms::set_enabled_runtime(launch_ms);
    preview(2);
    shot("switch-test.png")?;
    preview(0);
    // Model selection belongs to Global mode. The backup fixture leaves Game mode active.
    w.set_game_mode(false);
    shot("xbox-test.png")?;
    preview(1);
    w.invoke_operate("layoutedit:global".into(), 0);
    shot("sets-test.png")?;
    w.invoke_operate("dismiss".into(), 0);
    for (id, name) in [
        ("nav:1", "shield"),
        ("nav:2", "backup"),
        ("nav:3", "settings"),
        ("nav:5", "rumble"),
        ("nav:6", "motion"),
        ("nav:7", "credits"),
        ("nav:4", "install"),
        ("nav:0", "main"),
        ("view:0", "quick"),
        ("picker", "picker"),
    ] {
        w.invoke_operate(id.into(), 0);
        shot(&format!("{name}-test.png"))?;
        if id=="nav:3" && std::env::var_os("SISR_QA_LANGUAGE_TEST").is_some() {
            use slint::Model;
            let raw=state.borrow().profile.text.clone();
            let template = crate::i18n::prepare_folder()?.join("en-US.example.json");
            assert_eq!(fs::read_to_string(&template)?, include_str!("i18n/en-US.json"));
            assert_eq!(crate::i18n::count(), 4, "should ignore examples, invalid and duplicate packs");
            let previous_status=w.get_status();
            let old=std::env::var("SISR_QA_LANGUAGE").unwrap_or_else(|_|"zh-CN".into());
            for (key,name,label) in [("zh-CN","zh","应用设置"),("en-US","en","Settings"),("qa-QA","custom","Test settings")] {
                w.invoke_operate("languages".into(),0);
                shot(&format!("settings-menu-{name}.png"))?;
                let action=format!("uilang:{key}");
                assert!(w.get_tiles().iter().any(|t| t.action==action.as_str()));
                w.invoke_operate(action.into(),0);
                shot(&format!("settings-{name}.png"))?;
                assert_eq!(crate::i18n::tr("应用设置"),label);
                if key=="qa-QA" {
                    assert_eq!(crate::i18n::tr("已识别 12 个布局文件"),"12 layouts found");
                }
                assert!(w.get_tiles().iter().any(|t|t.label=="应用设置"));
                assert_eq!(state.borrow().profile.text,raw,"UI locale changed layout data");
            }
            w.invoke_operate("languages".into(),0);
            w.invoke_operate(format!("uilang:{old}").into(),0);
            w.set_status(previous_status);
        }
        if id == "nav:0" {
            use slint::Model;
            w.invoke_operate("psmodels".into(), 0);
            shot("psmodels-test.png")?;
            assert!(!w.get_tiles().iter().any(|t| t.action == "psmodel:0"));
            for action in ["psmodel:1", "psmodel:2", "psmodel:3"] {
                assert!(
                    w.get_tiles().iter().any(|t| t.action == action),
                    "missing {action}"
                );
            }
            w.invoke_operate("dismiss".into(), 0);
            w.invoke_operate("nsmodels".into(), 0);
            shot("nsmodels-test.png")?;
            for action in ["nsmodel:1", "nsmodel:2"] {
                assert!(
                    w.get_tiles().iter().any(|t| t.action == action),
                    "missing {action}"
                );
            }
            w.invoke_operate("dismiss".into(), 0);
        }
        if id == "nav:6" {
            use slint::Model;
            assert_eq!(w.get_page(), 6);
            assert!(!desk.borrow().motion_running());
            let policy = "Steam 直连";
            assert!(!w.get_tiles().iter().any(|t| t.action == "scope:relay" || t.label == "中转手柄"));
            for key in ["start", "physical", "output", "top", "side", "auto", "12"] {
                assert!(w.get_tiles().iter().any(|t| t.action == format!("scope:{key}").as_str()));
            }
            let before = state.borrow().profile.text.clone();
            for key in ["output", "physical", "12", "6", "3", "top", "side", "front"] {
                w.invoke_operate(format!("scope:{key}").into(), 0);
                assert!(!desk.borrow().motion_running());
                assert_eq!(motion_ms::enabled(), launch_ms);
                assert!(w.get_tiles().iter().any(|t| t.label == policy));
            }
            w.invoke_operate("scope:start".into(), 0);
            assert!(desk.borrow().motion_running());
            desk.borrow_mut().motion_fixture(&w);
            shot("motion-sampling.png")?;
            assert_eq!(w.get_scope_text().row_data(2).unwrap().as_str(), "1000");
            w.invoke_operate("scope:stop".into(), 0);
            assert!(!desk.borrow().motion_running());
            assert_eq!(w.get_scope_text().row_data(2).unwrap().as_str(), "1000");
            shot("motion-stopped.png")?;
            w.invoke_operate("scope:reset".into(), 0);
            assert_eq!(w.get_scope_text().row_data(2).unwrap().as_str(), "—");
            w.invoke_operate("scope:start".into(), 0);
            w.invoke_operate("nav:5".into(), 0);
            assert!(!desk.borrow().motion_running());
            assert_eq!(w.get_scope_text().row_count(), 0);
            assert_eq!(w.get_scope_pose().size().width, 0);
            assert_eq!(w.get_scope_gyro().size().width, 0);
            assert_eq!(w.get_scope_accel().size().width, 0);
            assert_eq!(state.borrow().profile.text, before);
        }
        if id == "nav:7" {
            use slint::Model;
            assert_eq!(w.get_page(), 7);
            let tiles = w.get_tiles();
            let nav = tiles.iter().find(|t| t.action == "nav:7").unwrap();
            assert!(tiles.iter().filter(|t| t.action.starts_with("nav:") && t.x == 0)
                .all(|t| t.y <= nav.y));
            let keys = ["sisr", "viiper", "motionstudio", "sdl", "hidhide", "licenses"];
            assert_eq!(tiles.iter().filter(|t| t.action.starts_with("credit:")).count(), keys.len());
            for key in keys {
                let action = format!("credit:{key}");
                assert_eq!(tiles.iter().filter(|t| t.action == action.as_str()).count(), 1, "{action}");
            }
            assert!(tiles.iter().all(|t| !t.action.starts_with("scope:")));
            assert!(!desk.borrow().motion_running());
        }
        if id == "nav:5" {
            use slint::Model;
            assert_eq!(w.get_page(), 5);
            for action in [
                "rumb:test",
                "rumb:game",
                "rumb:sets",
                "rumb:buttons",
                "rumb:left",
                "rumb:right",
            ] {
                assert!(
                    w.get_tiles().iter().any(|t| t.action == action),
                    "missing {action}"
                );
            }
        }
    }
    w.invoke_operate("dismiss".into(), 0);
    w.set_page(0);
    w.invoke_macro_action(0, 0);
    assert!(w.get_timeline());
    w.invoke_assign(55);
    shot("macro-test.png")?;
    if let Some(old) = backup_editor {
        w.invoke_macro_action(1, 0);
        state.replace(old);
        state.borrow().draw(&w, 0);
        w.invoke_follow("上方键".into(), true);
        assert_eq!(w.get_set_index(), 1);
        w.invoke_follow("上方键".into(), false);
        assert_eq!(w.get_set_index(), 0);
        w.invoke_select_row(0);
        w.invoke_macro_action(0, 0);
        w.invoke_assign(55);
    }
    w.invoke_macro_action(2, 0);
    assert!(w.get_dirty());
    w.invoke_undo();
    assert!(!w.get_dirty());
    w.invoke_operate("redo".into(), 0);
    assert!(w.get_dirty());
    w.invoke_undo();
    w.invoke_select_row(0);
    w.invoke_assign(57);
    assert!(w.get_dirty());
    w.invoke_undo();
    assert!(!w.get_dirty());
    w.invoke_select_row(0);
    w.invoke_assign(57);
    w.invoke_save();
    assert!(!w.get_dirty());
    // The export itself is checked on disk by verify-portable. Keep the
    // random sandbox path out of the additional high-DPI screenshots.
    if w.get_status().starts_with("副本已校验") {
        w.set_status("副本已校验  ·  Exports".into());
    }
    use slint::platform::WindowEvent;
    w.window().set_size(slint::PhysicalSize::new(1400, 900));
    w.window()
        .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.25 });
    w.window().dispatch_event(WindowEvent::Resized {
        size: slint::LogicalSize::new(1120., 720.),
    });
    assert_eq!(w.get_frame_w(), 1120);
    assert_eq!(w.get_frame_h(), 720);
    w.invoke_hot("下方键".into());
    shot("minimum-dpi-test.png")?;
    let previous_tab = w.get_category();
    w.invoke_operate("keys:1".into(), 0);
    shot("minimum-mouse-test.png")?;
    {
        use slint::Model;
        let tiles = w.get_tiles();
        let footer = tiles.iter().find(|t| t.action == "pair").unwrap();
        let moves: Vec<_> = tiles.iter().filter(|t| t.action.starts_with("mousecoord:")).collect();
        assert_eq!(moves.len(), 2);
        assert!(moves.iter().all(|t| t.y + t.h < footer.y && t.x + t.w <= w.get_frame_w()));
    }
    w.invoke_operate(format!("keys:{previous_tab}").into(), 0);
    w.invoke_operate("qsystem".into(), 0);
    assert!(!w.get_modal() && w.get_block_sync());
    shot("minimum-system-test.png")?;
    w.invoke_operate("escape".into(), 0);
    w.invoke_operate("macro".into(), 0);
    assert!(w.get_timeline());
    w.invoke_operate("delayadd".into(), 0);
    mapping::toolbar(&w);
    shot("minimum-macro-test.png")?;
    w.invoke_operate("escape".into(), 0);
    assert!(!w.get_timeline());
    w.invoke_operate("nav:1".into(), 0);
    shot("access-minimum.png")?;
    w.invoke_operate("nav:6".into(), 0);
    assert!(!desk.borrow().motion_running());
    w.invoke_operate("scope:start".into(), 0);
    desk.borrow_mut().motion_fixture(&w);
    shot("motion-minimum.png")?;
    let before_credits = state.borrow().profile.text.clone();
    w.invoke_operate("nav:7".into(), 0);
    shot("credits-minimum.png")?;
    assert!(!desk.borrow().motion_running());
    assert_eq!(w.get_scope_gyro().size().width, 0);
    assert_eq!(state.borrow().profile.text, before_credits);
    w.invoke_operate("nav:3".into(), 0);
    shot("settings-minimum.png")?;
    {
        use slint::Model;
        let tiles = w.get_tiles();
        let mut last = 0;
        for action in ["steamdir", "backupdir", "confirm", "gamepanel", "steam_polling", "ms_gyro_toggle", "extended_sequences"] {
            let tile = tiles.iter().find(|t| t.action == action ||
                (action == "ms_gyro_toggle" && t.help_key == action && t.h == 46)).expect("missing setting");
            assert!(tile.y > last && tile.x >= 189 && tile.x + tile.w <= w.get_frame_w());
            last = tile.y + tile.h;
            assert!(last <= w.get_frame_h() - 29);
        }
        let mut right = 189;
        for action in ["panelscope", "customgames", "panelrecord", "paneldefault", "gamepanel"] {
            let tile = tiles.iter().find(|t| t.action == action).expect("missing shortcut control");
            assert!(tile.x >= right && tile.x + tile.w <= w.get_frame_w());
            right = tile.x + tile.w;
        }
        w.invoke_operate("panelscope".into(), 0);
        for i in 0..2 {
            let id = format!("scopechoice:{i}");
            assert!(w.get_tiles().iter().any(|tile| tile.action == id.as_str()));
        }
        assert!(!w.get_tiles().iter().any(|tile| tile.action == "scopechoice:2"));
        shot("settings-scope.png")?;
        w.invoke_operate("dismiss".into(), 0);
        w.invoke_operate("customgames".into(), 0);
        assert!(w.get_tiles().iter().any(|tile| tile.action == "gameadd"));
        let original = std::mem::replace(&mut desk.borrow_mut().custom_games,
            (1..=103).map(|n| format!("D:/Games/Example {n}/Binaries/Win64/Game{n}.exe")).collect());
        redraw();
        let visible = |id: &str| w.get_tiles().iter().any(|tile| tile.action == id);
        assert!(visible("gameremove:0") && !visible("gameremove:7"));
        w.invoke_operate("gamenext".into(), 0);
        assert!(visible("gameremove:7") && !visible("gameremove:6"));
        w.invoke_scrolled(500, 350, 1);
        assert!(visible("gameremove:8") && !visible("gameremove:7"));
        w.invoke_scrolled(500, 350, 500);
        assert!(visible("gameremove:102") && !visible("gameremove:95"));
        assert!(visible("gameadd") && visible("gameprev") && !visible("gamenext"));
        shot("custom-games-list.png")?;
        w.invoke_scrolled(500, 350, -500);
        assert!(visible("gameremove:0") && !visible("gameprev"));
        desk.borrow_mut().custom_games = original;
        w.invoke_operate("dismiss".into(), 0);
        w.invoke_operate("panelrecord".into(), 0);
        assert!(w.get_panel_recording());
        w.invoke_operate("panelrecord".into(), 0);
        assert!(!w.get_panel_recording());
        // A smoke invocation must never contact Steam, even via an explicit UI command.
        w.invoke_operate("steam_polling".into(), 0);
        assert!(!desk.borrow().polling.enabled);
    }
    w.invoke_operate("nav:0".into(), 0);
    diagnostic::verify_sticks(&w, redraw, &mut stick_log)?;
    fs::write(root().join("stick-check.txt"), stick_log)?;
    w.invoke_operate("view:0".into(), 0);
    redraw();
    diagnostic::verify_pointer_cancel(&w);
    signals::capture(&w,6,0,||shot("signal-row.png"))?;
    // A lost virtual handle must clear even a full row, regardless of raw input.
    let old = w.get_pressed();
    let old_rows = w.get_rows();
    let old_mode = w.get_game_mode();
    w.set_game_mode(true);
    w.set_rows(ModelRc::from(
        [ui::Mapping {
            source: pads::NAMES[0].into(),
            trigger: "普通按压".into(),
            output: "键盘 · SPACE".into(),
        }]
        .as_slice(),
    ));
    w.set_pressed(ModelRc::from([true; stick::COUNT].as_slice()));
    let mut monitor = signal_row::Monitor::default();
    monitor.tick(&w, None, None);
    assert_eq!(slint::Model::row_count(&w.get_signals()), 0);
    assert!(slint::Model::row_count(&w.get_physical_signals()) > 0);
    w.set_rows(old_rows);
    w.set_game_mode(old_mode);
    w.set_pressed(old);
    w.invoke_operate("layoutedit:global".into(), 0);
    shot("minimum-dialog-test.png")?;
    w.hide()?;
    if !captions.borrow().is_empty() {
        fs::write(root().join("qa-ui-metrics.json"),serde_json::to_vec(&*captions.borrow())?)?;
    }
    Ok(())
}

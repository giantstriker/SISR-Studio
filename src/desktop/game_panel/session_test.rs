//! Complete panel session test. Called on the private desktop after the
//! native WM_HOTKEY check, using a temporary catalog and no Steam connection.
use super::*;
use slint::Model;
use std::{fs, path::Path};

pub(super) fn check(u: &Studio, key: &Shortcut, target: Target) {
    let root = std::env::temp_dir().join(format!(
        "sisr-panel-session-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let trial =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(u, key, target, &root)));
    assert_eq!(root.parent(), Some(std::env::temp_dir().as_path()));
    fs::remove_dir_all(&root).unwrap();
    if let Err(err) = trial {
        std::panic::resume_unwind(err);
    }
}

fn run(u: &Studio, key: &Shortcut, target: Target, root: &Path) {
    let game = GameIdentity { app: 480, user: 42 };
    catalog::GAME_FIXTURE.replace(Some((root.to_owned(), 42, vec![480])));
    catalog::select_foreground(game).unwrap();
    let dir = catalog::target(true).unwrap();
    assert!(dir.starts_with(root));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        root.join("steamapps/appmanifest_480.acf"),
        r#""AppState" { "name" "Private demo" }"#,
    )
    .unwrap();
    let path = dir.join("layout.vdf");
    let source = include_str!("../../../templates/gamepad.vdf");
    fs::write(&path, source).unwrap();
    let state = Rc::new(RefCell::new(catalog::read_foreground(game, &path).unwrap()));
    let mut d = Desk::default();
    u.set_page(3);
    u.set_mode(0);
    u.set_target_mode(-1);
    u.set_game_mode(false);
    let has = |action: &str| u.get_tiles().iter().any(|t| t.action == action);
    let open = |desk: &mut Desk| Session::open(u, desk, &state, key, target, Some(game)).unwrap();
    let panel = open(&mut d);
    assert_eq!(u.get_panel_prompt(), CHOOSE);
    assert!(has("panelgame") && has("panelglobal"));
    assert!(prompt_action(u, "panelglobal"));
    assert_eq!(u.get_panel_prompt(), 0);
    assert!(!u.get_game_mode());
    panel.close(u, &mut d, &state, true);
    assert_eq!(u.get_page(), 3);
    u.set_game_mode(true);
    u.set_layout_game_id(730);
    u.set_dirty(true);
    let panel = open(&mut d);
    assert_eq!(u.get_panel_prompt(), BLOCKED);
    assert_eq!(u.get_layout_game_id(), 730);
    assert!(has("panelretry"));
    panel.close(u, &mut d, &state, true);
    u.set_dirty(false);
    let panel = open(&mut d);
    assert_eq!(
        (
            u.get_panel_app(),
            u.get_layout_game_id(),
            u.get_page(),
            u.get_panel_prompt()
        ),
        (480, 480, 0, 0)
    );
    assert_eq!(u.get_panel_name().as_str(), "Private demo");
    assert!(has("panelback") && has("apply") && !has("min"));
    assert!(!d.live.borrow().pending_write());
    assert_eq!(state.borrow().path.as_deref(), Some(path.as_path()));
    panel.close(u, &mut d, &state, true);
    assert_eq!((u.get_panel_app(), u.get_page()), (0, 3));
    assert!(has("gamepanel") && !has("panelback"));
    assert_eq!(fs::read_to_string(&path).unwrap(), source);
    u.set_game_mode(false);
    let before = state.borrow().profile.text.clone();
    let local = Session::open(u, &mut d, &state, key, target, None).unwrap();
    assert_eq!((u.get_panel_app(), u.get_panel_prompt()), (-1, 0));
    assert_eq!(state.borrow().profile.text, before);
    assert_eq!(state.borrow().path.as_deref(), Some(path.as_path()));
    local.close(u, &mut d, &state, true);
    assert_eq!(u.get_panel_app(), 0);
    // Use two games with identically named files and a newer inactive layout.
    let home = catalog::target(false).unwrap().join("home.vdf");
    assert!(home.starts_with(root));
    fs::create_dir_all(home.parent().unwrap()).unwrap();
    fs::write(&home, source).unwrap();
    let other = path.with_file_name("inactive.vdf");
    fs::write(&other, source.replace("xinput_button A,", "key_press Q,")).unwrap();
    catalog::shared::confirmed(game.app, &path);
    assert_eq!(catalog::preferred(true), Some(path.clone()));
    let second = GameIdentity { user: 42, app: 730 };
    catalog::GAME_FIXTURE.replace(Some((root.to_owned(), 42, vec![480, 730])));
    let second_path = catalog::apps().unwrap().join("730/layout.vdf");
    fs::create_dir_all(second_path.parent().unwrap()).unwrap();
    fs::write(&second_path, source.replace("xinput_button A,", "key_press V,")).unwrap();
    let mut ed = catalog::mapped(&home).unwrap();
    let mut sync = d.live.borrow_mut();
    u.set_running(true);
    u.set_paused(false);
    u.set_dirty(false);
    u.set_layout_game_id(0);
    u.set_mode(0);
    catalog::shared::follow(u, &mut ed, &mut sync, Some(game)).unwrap();
    assert!(catalog::shared::attached());
    assert!(catalog::shared::runtime(ed.path.as_deref().unwrap()));
    assert!(!u.get_game_mode() && u.get_running());
    assert!(!ed.base.contains("key_press Q,"));
    assert!(catalog::shared::choose(u, &mut ed, &mut sync, &second_path).is_err());
    catalog::shared::choose(u, &mut ed, &mut sync, &other).unwrap();
    assert!(ed.base.contains("key_press Q,"));
    catalog::shared::activated(ed.path.as_deref().unwrap());
    assert_eq!(catalog::preferred(true), Some(other.clone()));
    catalog::shared::choose(u, &mut ed, &mut sync, &path).unwrap();
    catalog::shared::activated(ed.path.as_deref().unwrap());
    assert_eq!(catalog::preferred(true), Some(path.clone()));
    let projection = ed.path.clone().unwrap();
    ed.profile = crate::profile::Profile::parse(ed.base.replace("xinput_button A,", "key_press Z,")).unwrap();
    catalog::shared::follow(u, &mut ed, &mut sync, Some(second)).unwrap();
    assert_eq!(ed.path.as_ref(), Some(&projection));
    catalog::save_family(&mut ed, false, 0, &root.join("backups")).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), source.replace("xinput_button A,", "key_press Z,"));
    assert_eq!(fs::read_to_string(&home).unwrap(), source);
    catalog::shared::follow(u, &mut ed, &mut sync, Some(second)).unwrap();
    assert!(ed.base.contains("key_press V,"));
    assert!(!projection.exists());
    let revision = source.replace("xinput_button A,", "key_press R,");
    fs::write(&second_path, &revision).unwrap();
    ed.profile = crate::profile::Profile::parse(ed.base.replace("key_press V,", "key_press B,")).unwrap();
    assert!(catalog::save_family(&mut ed, false, 0, &root.join("backups")).is_err());
    assert_eq!(fs::read_to_string(&second_path).unwrap(), revision);
    assert!(ed.profile.text.contains("key_press B,"));
    ed.profile = crate::profile::Profile::parse(ed.base.clone()).unwrap();
    catalog::shared::follow(u, &mut ed, &mut sync, Some(second)).unwrap();
    assert!(ed.base.contains("key_press R,"));
    catalog::shared::follow(u, &mut ed, &mut sync, None).unwrap();
    assert_eq!(ed.path.as_ref(), Some(&home));
    drop(sync);
    let custom=home.with_file_name("custom.vdf");
    let xbox=source.replace("controller_ps4","controller_xbox360");
    fs::write(&custom,&xbox).unwrap();
    let exe=normalized(r"C:\Games\Demo.exe");
    d.bindings=serde_json::json!({exe.clone():[custom.clone()]});
    assert!(d.linked_to(&exe,&custom));
    assert!(!d.linked_to(&exe,&home));
    assert!(!d.linked_to(&normalized(r"D:\Games\Demo.exe"),&custom));
    *state.borrow_mut()=catalog::mapped(&home).unwrap();
    d.custom_games=vec![exe.clone()];
    for _ in 0..5 {
        d.enter_custom(u,&state,&exe).unwrap();
        assert_eq!(state.borrow().path.as_ref(),Some(&custom));
        assert_eq!(d.live.borrow().custom_pin.as_ref(),Some(&custom));
        d.restore_custom(u,&state,"").unwrap();
        assert_eq!(state.borrow().path.as_ref(),Some(&home));
        assert!(d.live.borrow().custom_pin.is_none());
    }
    d.enter_custom(u,&state,&exe).unwrap();
    d.restore_custom(u,&state,"C:/games/demo.exe").unwrap();
    assert_eq!(state.borrow().path.as_ref(),Some(&custom));
    u.set_dirty(true);
    d.restore_custom(u,&state,"").unwrap();
    assert!(d.custom_return.is_some());
    u.set_dirty(false);
    d.restore_custom(u,&state,"").unwrap();
    assert_eq!(state.borrow().path.as_ref(),Some(&home));
    assert!(d.custom_return.is_none());
    assert_eq!(fs::read_to_string(&custom).unwrap(),xbox);
    u.set_page(0);
    u.set_panel_app(-1);
    d.overlay_exe=exe.clone();
    d.group_exe=exe;
    d.menu_xy=(201,89);
    u.set_panel_name("SilverPalace".into());
    let labels=["SISR Studio   /   custom.vdf","SISR Studio   /   home.vdf"];
    *d.files.borrow_mut()=vec![(labels[0].into(),custom.clone()),(labels[1].into(),home.clone())];
    u.set_catalog(slint::ModelRc::from(labels.map(slint::SharedString::from).as_slice()));
    d.popup="files".into();
    repaint(u,&mut d,&state);
    assert!(has("usegroup:0") && !has("usegroup:1") && !has("gamegroup:0") && has("linkadd") && has("linkremove"));
    d.action(u,&state,"linkadd",0).unwrap();
    repaint(u,&mut d,&state);
    assert!(has("bindfile:1") && !has("bindfile:0"));
    d.action(u,&state,"files",0).unwrap();
    repaint(u,&mut d,&state);
    d.action(u,&state,"linkremove",0).unwrap();
    repaint(u,&mut d,&state);
    assert!(has("unbindfile:0") && !has("unbindfile:1"));
    d.action(u,&state,"files",0).unwrap();
    repaint(u,&mut d,&state);
    state.borrow_mut().path=None;
    d.action(u,&state,"usegroup:0",0).unwrap();
    assert_eq!(state.borrow().path.as_ref(),Some(&custom));
    assert_eq!(d.live.borrow().custom_pin.as_ref(),Some(&custom));
    repaint(u,&mut d,&state);
    d.restore_custom(u,&state,"").unwrap();
    assert!(d.custom_return.is_none());
    d.popup="files".into();
    u.set_panel_app(0);
    repaint(u,&mut d,&state);
    assert!(has("gamegroup:0") && has("pick:1") && !has("pick:0"));
    d.popup="linked".into();
    repaint(u,&mut d,&state);
    let row=|cmd:&str|u.get_tiles().iter().filter(|t|t.action==cmd).last().unwrap();
    let parent=row("gamegroup:0");
    let child=row("files");
    assert!(child.x>=parent.x+parent.w);
    assert_eq!(parent.y,child.y);
    d.popup.clear();
    u.set_panel_app(0);
    assert!(!catalog::shared::attached());
    u.set_running(false);
    crate::desktop::library::check_async_inventory(u);
    catalog::GAME_FIXTURE.replace(None);
}

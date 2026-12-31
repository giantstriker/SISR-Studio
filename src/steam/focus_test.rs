//! Two independent game folders, one account and no live Steam client.
//! Run in a child to confine Slint's thread ownership and the cached game list.
use super::*;
use crate::{catalog::GameIdentity, desktop::game_panel::follow};
use std::{cell::RefCell, fs, os::windows::process::CommandExt, rc::Rc};

const A: GameIdentity = GameIdentity { app: 730, user: 42 };
const B: GameIdentity = GameIdentity {
    app: 824270,
    user: 42,
};

#[test]
fn switch_vdf_without_losing_drafts_or_writing_the_wrong_game() {
    const CHILD: &str = "SISR_GAME_FOCUS_QA_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "steam::focus_test::switch_vdf_without_losing_drafts_or_writing_the_wrong_game",
                "--test-threads=1",
                "--nocapture",
            ])
            .env(CHILD, std::process::id().to_string())
            .env("RUST_MIN_STACK", "8388608")
            .creation_flags(0x08000000)
            .output()
            .unwrap();
        assert!(
            out.status.success()
                && String::from_utf8_lossy(&out.stdout).contains("1 passed; 0 failed;"),
            "{:?} {} {}",
            out.status,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        return;
    }
    let root = std::env::temp_dir().join(format!(
        "sisr-game-focus-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let test = std::panic::catch_unwind(|| fixture(&root));
    assert_eq!(root.parent(), Some(std::env::temp_dir().as_path()));
    fs::remove_dir_all(&root).unwrap();
    if let Err(err) = test {
        std::panic::resume_unwind(err);
    }
}

fn fixture(root: &Path) {
    catalog::GAME_FIXTURE.replace(Some((root.to_owned(), A.user, vec![A.app, B.app])));
    let parent: u32 = std::env::var("SISR_GAME_FOCUS_QA_CHILD")
        .unwrap()
        .parse()
        .unwrap();
    let log = root.join("logs/gameprocess_log.txt");
    fs::create_dir_all(log.parent().unwrap()).unwrap();
    let exe = std::env::current_exe().unwrap().canonicalize().unwrap();
    let events = format!(
        r#"[2099-12-22 18:44:02] AppID 824270 adding PID {parent} as a tracked process ""{}" test""#,
        exe.display()
    );
    fs::write(&log, &events).unwrap();
    assert_eq!(catalog::game_for_pid(parent), Some(B));
    assert_eq!(catalog::game_for_pid(std::process::id()), None);
    fs::write(
        &log,
        format!("{events}\n[2099-12-22 18:45:03] Remove 824270 from running list"),
    )
    .unwrap();
    assert_eq!(catalog::game_for_pid(parent), None);
    let apps = catalog::apps().unwrap();
    assert!(apps.starts_with(root));
    let file = |game: GameIdentity| apps.join(game.app.to_string()).join("profile.vdf");
    let a = file(A);
    let b = file(B);
    let backup = b.with_file_name("other.vdf");
    let source = include_str!("../../templates/gamepad.vdf");
    let text_a = source.replace("标准手柄", "A profile");
    let text_b = source.replace("标准手柄", "B profile");
    let inactive = source.replace("标准手柄", "B newer local copy");
    for (game, path, text) in [(A, &a, &text_a), (B, &b, &text_b)] {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
        fs::write(
            root.join(format!("steamapps/appmanifest_{}.acf", game.app)),
            format!(r#""AppState" {{ "name" "Demo {}" }}"#, game.app),
        )
        .unwrap();
    }
    fs::write(&backup, &inactive).unwrap();
    // Deliberately make the active selection older than an unused copy.
    fs::File::options()
        .write(true)
        .open(&b)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - Duration::from_secs(3600))
        .unwrap();
    assert!(is_newer_than(&backup, &b));
    catalog::select_foreground(A).unwrap();
    let u = Studio::new().unwrap();
    u.set_mode(0);
    u.set_game_mode(true);
    u.set_layout_game_id(A.app as i32);
    u.set_target_mode(-1);
    u.set_syncing(true);
    let state = Rc::new(RefCell::new(catalog::read_foreground(A, &a).unwrap()));
    let live = Rc::new(RefCell::new(Sync::default()));
    let check = |game: GameIdentity, path: &Path| {
        assert_eq!(catalog::selected_game(), Some(game.app));
        assert!(game.current());
        assert_eq!(u.get_layout_game_id(), game.app as i32);
        assert_eq!(state.borrow().path.as_deref(), Some(path));
        assert!(catalog::is_current_layout(path, true));
    };
    let switch = |game| follow(&u, &state, &live, game).unwrap();
    let held = || {
        switch(B);
        check(A, &a);
    };
    u.set_game_mode(false);
    held();
    u.set_game_mode(true);
    u.set_timeline(true);
    held();
    u.set_timeline(false);
    u.set_modal(true);
    held();
    u.set_modal(false);
    u.set_pointer_owner(1);
    held();
    u.set_pointer_owner(0);
    u.set_dirty(true);
    held();
    u.set_dirty(false);
    state.borrow_mut().profile.text.push('\n');
    held();
    state.borrow_mut().profile.text.pop();
    live.borrow_mut().protect_native_editor();
    live.borrow().update_editor_notice(&u);
    assert!(u.get_steam_editor_busy() && u.get_notice().contains("关闭"));
    let notice = u.get_notice_id();
    live.borrow().update_editor_notice(&u);
    assert_eq!(u.get_notice_id(), notice);
    held();
    live.borrow_mut().native_seen = None;
    live.borrow().update_editor_notice(&u);
    assert!(!u.get_steam_editor_busy());
    assert!(!u.get_notice().contains("Steam 控制器布局窗口"));
    let ver = state.borrow().version;
    live.borrow_mut().pending = Some((A.app, a.clone(), ver));
    held();
    live.borrow_mut().cancel();
    assert!(follow(&u, &state, &live, GameIdentity { user: 99, ..B }).is_err());
    check(A, &a);
    assert!(follow(&u, &state, &live, GameIdentity { app: 9999, ..B }).is_err());
    check(A, &a);
    switch(B);
    check(B, &backup);
    assert_eq!(u.get_game().as_str(), "Demo 824270");
    assert!(!live.borrow().pending_write());
    assert!(resolve_steam_vdf("usercloud://730/profile", true, B.app).is_none());
    let active = resolve_steam_vdf("usercloud://824270/profile", true, B.app).unwrap();
    assert!(
        live.borrow_mut()
            .read_focused(&u, &mut state.borrow_mut(), B.app, &active)
    );
    check(B, &b);
    assert!(!live.borrow().pending_write());
    assert_eq!(state.borrow().profile.text, text_b);
    let loaded = state.borrow().version;
    switch(B);
    assert_eq!(state.borrow().version, loaded);
    switch(A);
    check(A, &a);
    assert!(!current(
        loaded,
        state.borrow().version,
        B.app,
        catalog::selected_game()
    ));
    for _ in 0..8 {
        switch(B);
        check(B, &backup);
        switch(A);
        check(A, &a);
    }
    assert_eq!(fs::read_to_string(&a).unwrap(), text_a);
    assert_eq!(fs::read_to_string(&b).unwrap(), text_b);
    assert_eq!(fs::read_to_string(&backup).unwrap(), inactive);
    switch(B);
    let active = resolve_steam_vdf("usercloud://824270/profile", true, B.app).unwrap();
    assert!(
        live.borrow_mut()
            .read_focused(&u, &mut state.borrow_mut(), B.app, &active)
    );
    check(B, &b);
    let edit = state.borrow().profile.text.replace("B profile", "Edited B");
    state.borrow_mut().profile = crate::profile::Profile::parse(edit).unwrap();
    catalog::save_family(&mut state.borrow_mut(), true, 0, &root.join("backups")).unwrap();
    assert!(fs::read_to_string(&b).unwrap().contains("Edited B"));
    assert_eq!(fs::read_to_string(&a).unwrap(), text_a);
    assert_eq!(fs::read_to_string(&backup).unwrap(), inactive);
    // When a game really is empty, keep the original provisioning behavior.
    // An unrelated user file (even empty) must never be truncated.
    let c = GameIdentity {
        app: 480,
        user: A.user,
    };
    let untouched = apps.join("480/controller.vdf");
    fs::create_dir_all(untouched.parent().unwrap()).unwrap();
    fs::write(&untouched, b"").unwrap();
    fs::write(
        root.join("steamapps/appmanifest_480.acf"),
        r#""AppState" { "name" "Demo 480" }"#,
    )
    .unwrap();
    catalog::GAME_FIXTURE.with_borrow_mut(|f| f.as_mut().unwrap().2.push(c.app));
    switch(c);
    check(c, &untouched.with_file_name("controller (2).vdf"));
    assert_eq!(fs::read(&untouched).unwrap().len(), 0);
    assert!(live.borrow().pending_write());
    live.borrow_mut().cancel();
    switch(B);
    let active = resolve_steam_vdf("usercloud://824270/profile", true, B.app).unwrap();
    assert!(
        live.borrow_mut()
            .read_focused(&u, &mut state.borrow_mut(), B.app, &active)
    );
    check(B, &b);
    catalog::GAME_FIXTURE.with_borrow_mut(|f| f.as_mut().unwrap().1 = 43);
    assert!(!B.current());
    assert!(catalog::read_foreground(B, &b).is_err());
    assert!(catalog::save_family(&mut state.borrow_mut(), true, 0, &root.join("backups")).is_err());
}

use super::super::OPTIONS;
use super::super::slot;
use super::format::{NAME, plan, verify};
use super::*;
use std::{cell::Cell, path::PathBuf};
fn target() -> &'static Path {
    Path::new(r"C:\游戏 工具\SISR Studio.exe")
}

fn fixture(rows: &[(&str, &str, &str)]) -> Vec<u8> {
    let mut data = b"\0shortcuts\0".to_vec();
    for (ix, (title, exe, args)) in rows.iter().enumerate() {
        data.extend_from_slice(format!("\0{}\0\x02appid\0", ix * 2 + 1).as_bytes());
        data.extend_from_slice(&(0xf1234567u32 + ix as u32).to_le_bytes());
        data.extend_from_slice(format!("\x01AppName\0{title}\0\x01Exe\0\"C:\\Old\\{exe}\"\0\x01StartDir\0C:\\Old\0\x01LaunchOptions\0{args}\0").as_bytes());
        data.extend_from_slice(b"\x01icon\0custom.ico\0\x07unknown\0\xff\x00\x00\xff\x00\x00\x00\x00\x00tags\0\x010\0tools\0\x08\x08");
    }
    data.extend_from_slice(&[8, 8]);
    data
}
fn swap(b: &[u8], x: &[u8], y: &[u8]) -> Vec<u8> {
    let i = b.windows(x.len()).position(|w| w == x).unwrap();
    [&b[..i], y, &b[i + x.len()..]].concat()
}
#[test]
fn first_install_creates_one_launchable_entry_and_reinstall_is_byte_stable() {
    let empty = fixture(&[]);
    let games = fixture(&[
        ("其他程序", "Other.exe", "%command%"),
        ("Puzzle", "Puzzle.exe", ""),
    ]);
    for input in [None, Some(empty.as_slice()), Some(games.as_slice())] {
        let new = plan(input, target()).unwrap();
        assert!(new.old_exe.is_none());
        let orig = input.unwrap_or(&empty);
        assert!(new.after.starts_with(&orig[..orig.len() - 2]));
        assert!(new.after.ends_with(&[8, 8, 8, 8]));
        assert_eq!(
            new.app,
            crc32fast::hash(format!("\"{}\"SISR Studio", target().display()).as_bytes())
                | 0x80000000
        );
        assert!(
            new.after
                .windows(OPTIONS.len())
                .any(|w| w == OPTIONS.as_bytes())
        );
        assert_eq!(slot(&new.after).unwrap().title, NAME);
        verify(&new.after, target(), new.app, NAME).unwrap();
        let same = plan(Some(&new.after), target()).unwrap();
        assert_eq!(same.app, new.app);
        assert_eq!(same.after, new.after);
        assert!(same.old_exe.is_some());
    }
    let out = plan(Some(&games), target()).unwrap();
    assert!(out.after[games.len() - 2..].starts_with(b"\x004\0"));
}
#[test]
fn upgrades_keep_legacy_layout_name_id_tags_icons_and_all_unknown_fields() {
    let before = fixture(&[
        ("A", "a.exe", ""),
        ("SteamInput Studio", "SteamInputStudio.exe", "--engine"),
    ]);
    let changed = plan(Some(&before), target()).unwrap();
    assert_eq!(changed.title, "SteamInput Studio");
    assert_eq!(changed.app, 0xf1234568);
    assert!(changed.after.ends_with(&before[before.len() - 42..]));
    assert!(verify(&changed.after, target(), changed.app, NAME).is_err());
    assert!(verify(&changed.after, target(), 0xf1234567, &changed.title).is_err());
    assert!(
        verify(
            &changed.after,
            Path::new(r"C:\bad\SISR Studio.exe"),
            changed.app,
            &changed.title
        )
        .is_err()
    );
}
#[test]
fn refuse_ambiguous_identity_custom_commands_invalid_documents_and_id_collisions() {
    let row = (NAME, "SISR Studio.exe", "");
    let raw = fixture(&[row]);
    let game = fixture(&[("Other", "other.exe", "")]);
    let app = plan(None, target()).unwrap().app;
    for input in [
        vec![],
        vec![8],
        b"\x00broken\0\x08\x08".to_vec(),
        fixture(&[("SteamInput Studio", "Other.exe", "")]),
        fixture(&[("Custom Name", "SISR Studio.exe", "")]),
        fixture(&[(NAME, "SISR Studio.exe", "--custom")]),
        fixture(&[row, row]),
        swap(&game, &0xf1234567u32.to_le_bytes(), &app.to_le_bytes()),
        swap(&raw, b"shortcuts", b"somethinG"),
        swap(&raw, b"\x001\0", b"\x00one\0"),
        swap(&raw, b"\x02appid\0", b"\x02appid\0abcd\x02AppId\0"),
        swap(&raw, b"\x01AppName\0", b"\x01appname\0X\0\x01AppName\0"),
        swap(&raw, b"\x01StartDir\0", b"\x01startdir\0\0\x01StartDir\0"),
        swap(&raw, b"\x01Exe\0", b"\x01Exe\0\0\x01Exe\0"),
        swap(
            &fixture(&[("A", "a.exe", ""), ("B", "b.exe", "")]),
            b"\x003\0",
            b"\x001\0",
        ),
        [raw.as_slice(), &[8]].concat(),
    ] {
        assert!(plan(Some(&input), target()).is_err());
    }
    for end in 0..raw.len() {
        assert!(plan(Some(&raw[..end]), target()).is_err(), "{end}");
    }
}
#[test]
fn choose_account_requires_unique_identity_across_old_and_new_login_formats() {
    let all = |extra: &str, other: &str| {
        format!(
            r#""users" {{
        "76561197960265729" {{ "AccountName" "Alpha" "timestamp" "8" {extra} }}
        "76561197960265730" {{ "AccountName" "Beta" "timestamp" "10" {other} }}
    }}"#
        )
    };
    let choose = |s: &str, id, online, name| account::choose(s, id, online, name).map(|v| v.0);
    let old = all("MostRecent 1", "MostRecent 0");
    let new = all("AutoLogin 0", "AutoLogin 1");
    assert_eq!(choose(&old, 0, false, None), Some(1));
    assert_eq!(choose(&new, 0, false, Some("BETA")), Some(2));
    assert_eq!(choose(&new, 1, true, None), Some(1));
    assert_eq!(choose(&new, 0, true, None), None);
    assert_eq!(choose(&new, 3, true, None), None);
    assert_eq!(choose(&new, 1, false, None), None);
    assert_eq!(choose(&new, 0, false, Some("Alpha")), None);
    assert_eq!(choose(&old, 0, false, Some("unknown")), None);
    assert_eq!(choose(&all("", ""), 0, false, None), None);
    assert_eq!(
        choose(&all("AutoLogin 1", "MostRecent 1"), 0, false, None),
        None
    );
    assert_eq!(
        choose(&all("MostRecent 1 MostRecent 1", ""), 0, false, None),
        None
    );
    assert_eq!(choose(&new.replace("65730", "65729"), 0, false, None), None);
    assert_eq!(
        choose(&new.replace("76561197960265730", "0"), 0, false, None),
        None
    );
    assert_eq!(
        choose(
            "users { 76561197960265738 {AccountName Solo} }",
            0,
            false,
            None
        ),
        Some(10)
    );
    assert_eq!(choose("users {}", 0, false, None), None);
}

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "sisr-shortcut-{}-{}",
            std::process::id(),
            crate::version()
        ));
        fs::create_dir_all(p.join("config")).unwrap();
        Self(p)
    }
    fn file(&self) -> PathBuf {
        self.0.join("config/shortcuts.vdf")
    }
    fn put(&self, source: Option<Vec<u8>>, can: impl Fn() -> bool) -> Res<()> {
        let change = plan(source.as_deref(), target())?;
        publish(
            &self.file(),
            source,
            change,
            target(),
            &self.0.join("backup"),
            can,
        )
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn publish_missing_or_existing_then_verify_permanent_backup_and_no_temp_leaks() {
    let s = Temp::new();
    let file = s.file();
    s.put(None, || true).unwrap();
    let exact = fs::read(&file).unwrap();
    assert_eq!(exact, plan(None, target()).unwrap().after);
    s.put(Some(exact.clone()), || true).unwrap();
    assert!(!s.0.join("backup").exists());
    let games = fixture(&[("Game", "Game.exe", "")]);
    fs::write(&file, &games).unwrap();
    s.put(Some(games.clone()), || true).unwrap();
    let backup =
        s.0.join("backup")
            .read_dir()
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path()
            .join("shortcuts.vdf");
    assert_eq!(fs::read(backup).unwrap(), games);
    assert_eq!(
        fs::read(&file).unwrap(),
        plan(Some(&games), target()).unwrap().after
    );
    assert_eq!(s.0.join("config").read_dir().unwrap().count(), 1);
}
#[test]
fn publish_rejects_races_startup_hard_links_and_failed_backup() {
    let s = Temp::new();
    let file = s.file();
    let games = fixture(&[("Other", "other.exe", "")]);
    let late = Cell::new(false);
    assert!(
        s.put(None, || {
            if late.replace(true) {
                fs::write(&file, &games).unwrap();
            }
            true
        })
        .is_err()
    );
    assert_eq!(fs::read(&file).unwrap(), games);
    let can = Cell::new(true);
    assert!(s.put(Some(games.clone()), || can.replace(false)).is_err());
    assert_eq!(fs::read(&file).unwrap(), games);
    assert!(s.put(Some(fixture(&[])), || true).is_err());
    let alias = s.0.join("alias");
    fs::hard_link(&file, &alias).unwrap();
    assert!(s.put(Some(games.clone()), || true).is_err());
    fs::remove_file(alias).unwrap();
    let bad = s.0.join("bad");
    fs::write(&bad, b"occupied").unwrap();
    assert!(
        publish(
            &file,
            Some(games.clone()),
            plan(Some(&games), target()).unwrap(),
            target(),
            &bad,
            || true
        )
        .is_err()
    );
    assert_eq!(fs::read(&file).unwrap(), games);
    assert_eq!(s.0.join("config").read_dir().unwrap().count(), 1);
    assert!(read_optional(&file, 1).is_err());
}

#[test]
fn equivalent_existing_paths_keep_their_original_bytes() {
    let plan1 = plan(None, target()).unwrap();
    let variations = swap(
        &plan1.after,
        "C:\\游戏 工具\\\0".as_bytes(),
        "\"c:/游戏 工具\"\0".as_bytes(),
    );
    let other = swap(
        &variations,
        "\"C:\\游戏 工具\\SISR Studio.exe\"".as_bytes(),
        "\"c:/游戏 工具/sisr studio.exe\"".as_bytes(),
    );
    let p = plan(Some(&other), target()).unwrap();
    assert_eq!(p.after, other);
    assert_eq!(super::super::launch_id(&other, target()).unwrap(), p.app);
    assert_eq!(super::super::update(&other, target()).unwrap().1, other);
    let empty = swap(&other, OPTIONS.as_bytes(), b"");
    assert_eq!(super::super::launch_id(&empty, target()).unwrap(), p.app);
    let foreign = swap(&other, OPTIONS.as_bytes(), b"--custom");
    assert!(super::super::launch_id(&foreign, target()).is_err());
    assert_eq!(p.app, plan1.app);
}

#[test]
fn manual_update_preserves_legacy_compatibility_without_allowing_automatic_takeover() {
    let s = Temp::new();
    let game = (NAME, "Other.exe", "--do-not-touch");
    let before = fixture(&[
        game,
        ("SteamInputStudio", "SteamInputStudio.exe", "--custom"),
    ]);
    fs::write(s.file(), &before).unwrap();
    assert!(plan(Some(&before), target()).is_err());
    let expected = (0xf1234568, "SteamInputStudio".to_owned());
    let verified = super::super::update(&before, target()).unwrap().1;
    manual_update(
        &s.file(),
        before,
        target(),
        &expected,
        &s.0.join("backup"),
        || true,
    )
    .unwrap();
    assert_eq!(fs::read(s.file()).unwrap(), verified);
    assert!(
        verified
            .windows(game.2.len())
            .any(|v| v == game.2.as_bytes())
    );
}

#[test]
fn an_interrupted_displacement_must_not_be_treated_as_an_empty_library() {
    let s = Temp::new();
    let original = s.file().with_file_name(".sisr-shortcuts.original");
    let raw = fixture(&[("Game", "A.exe", "")]);
    fs::write(&original, &raw).unwrap();
    assert!(catalog::shortcut_recovery_pending(&s.file()).unwrap());
    assert!(s.put(None, || true).is_err());
    assert!(!s.file().exists());
    assert_eq!(fs::read(original).unwrap(), raw);
}

#[test]
fn online_retry_preserves_the_initial_account_and_never_resubmits_an_online_add() {
    let user = account::Account {
        root: PathBuf::from(r"C:\Library"),
        id: 1,
        name: "alpha".into(),
    };
    let other = account::Account {
        root: user.root.clone(),
        id: 2,
        name: "beta".into(),
    };
    let mut attempts = vec![];
    let queries = Cell::new(0);
    let result = transaction(
        true,
        &user,
        |target, online| {
            attempts.push((target.id, online));
            if online {
                Status::Unverified
            } else if *target != other {
                Status::NoAccount
            } else {
                Status::Added
            }
        },
        |_| true,
        || {
            let n = queries.get();
            queries.set(n + 1);
            n == 0
        },
    );
    assert_eq!(result, Status::NoAccount);
    assert_eq!(attempts, [(1, true), (1, false)]);
    assert_eq!(
        transaction(true, &user, |_, _| Status::Busy, |_| false, || panic!()),
        Status::Busy
    );
    for status in [
        Status::Added,
        Status::Updated,
        Status::Present,
        Status::Conflict,
        Status::Failed,
        Status::NoSteam,
    ] {
        assert_eq!(
            transaction(true, &user, |_, _| status, |_| panic!(), || panic!()),
            status
        );
    }
}

#[test]
fn recovery_file_appearing_during_the_final_check_blocks_a_fresh_library() {
    let s = Temp::new();
    let displaced = s.file().with_file_name(".sisr-shortcuts.original");
    let games = fixture(&[("Keep", "Other.exe", "")]);
    let result = catalog::publish_shortcuts(
        &s.file(),
        None,
        plan(None, target()).unwrap().after,
        &s.0.join("backup"),
        || fs::write(&displaced, &games),
    );
    assert!(result.is_err());
    assert!(!s.file().exists());
    assert_eq!(fs::read(displaced).unwrap(), games);
    assert_eq!(s.0.join("config").read_dir().unwrap().count(), 1);
}

#[test]
fn simultaneous_installs_publish_exactly_once_without_losing_existing_games() {
    for old in [None, Some(fixture(&[("Keep", "Other.exe", "")]))] {
        let s = Temp::new();
        if let Some(ref rows) = old {
            fs::write(s.file(), rows).unwrap();
        }
        let expected = plan(old.as_deref(), target()).unwrap();
        let gate = std::sync::Barrier::new(2);
        let results = std::thread::scope(|scope| {
            let start = || {
                gate.wait();
                s.put(old.clone(), || true)
            };
            let first = scope.spawn(start);
            let second = start();
            [first.join().unwrap(), second]
        });
        assert_eq!(
            results.iter().filter(|r| r.is_ok()).count(),
            1,
            "{results:?}"
        );
        let after = fs::read(s.file()).unwrap();
        assert_eq!(after, expected.after);
        assert_eq!(plan(Some(&after), target()).unwrap().after, after);
        assert_eq!(s.0.join("config").read_dir().unwrap().count(), 1);
        assert!(!catalog::shortcut_recovery_pending(&s.file()).unwrap());
    }
}

#[test]
fn registration_routes_install_upgrade_and_noop_and_rejects_uncorroborated_success() {
    let s = Temp::new();
    let file = s.file();
    let exe = target();
    let put = |before: Option<Vec<u8>>, plan: format::Plan| {
        let app = plan.app;
        publish(&file, before, plan, exe, &s.0.join("backup"), || true)
            .map_err(|_| Status::Failed)?;
        Ok(app)
    };
    assert_eq!(
        register_file(&file, exe, |_, _| Err(Status::Busy)),
        Err(Status::Busy)
    );
    assert_eq!(
        register_file(&file, exe, |_, p| Ok(p.app)),
        Err(Status::Unverified)
    );
    assert!(!file.exists());
    let (status, id) = register_file(&file, exe, put).unwrap();
    assert_eq!(status, Status::Added);
    assert_eq!(
        register_file(&file, exe, |_, _| panic!("unexpected write")),
        Ok((Status::Present, id))
    );
    let before = fixture(&[
        ("Game", "game.exe", "-x"),
        (NAME, "SISR Studio.exe", "--engine"),
    ]);
    fs::write(&file, &before).unwrap();
    let (status, id) = register_file(&file, exe, put).unwrap();
    assert_eq!((status, id), (Status::Updated, 0xf1234568));
    verify(&read_library(&file).unwrap(), exe, id, NAME).unwrap();
    fs::write(&file, b"broken").unwrap();
    assert_eq!(
        register_file(&file, exe, |_, _| panic!("invalid file")),
        Err(Status::Conflict)
    );
    assert_eq!(fs::read(&file).unwrap(), b"broken");
}

#[test]
fn automatic_upgrade_protects_custom_startdir_and_rejects_directory_shaped_exe() {
    let before = fixture(&[(NAME, "SISR Studio.exe", "--engine")]);
    for custom in [r"D:\ThirdParty", r"C:relative", r#""C:\Old"#] {
        let changed = swap(
            &before,
            b"\x01StartDir\0C:\\Old\0",
            format!("\x01StartDir\0{custom}\0").as_bytes(),
        );
        assert!(plan(Some(&changed), target()).is_err(), "{custom}");
    }
    for custom in ["", r#""c:/old/""#] {
        let legacy = swap(
            &before,
            b"\x01StartDir\0C:\\Old\0",
            format!("\x01StartDir\0{custom}\0").as_bytes(),
        );
        assert!(plan(Some(&legacy), target()).is_ok());
    }
    let good = plan(None, target()).unwrap();
    let canonical = format!("\"{}\"", target().display());
    for bad in [
        format!("\"{}\\\"", target().display()),
        format!("{canonical}\""),
        format!("\"{}", target().display()),
    ] {
        let broken = swap(&good.after, canonical.as_bytes(), bad.as_bytes());
        assert!(plan(Some(&broken), target()).is_err());
        assert!(super::super::launch_id(&broken, target()).is_err());
        assert!(verify(&broken, target(), good.app, NAME).is_err());
    }
}

#[test]
fn interrupted_upgrade_can_only_restore_its_verified_original_with_steam_closed() {
    let s = Temp::new();
    let file = s.file();
    let displaced = file.with_file_name(catalog::DISPLACED_SHORTCUTS);
    let games = fixture(&[("Keep", "Other.exe", "-custom")]);
    let dir = s.0.join("backup");
    fs::write(&file, &games).unwrap();
    s.put(Some(games.clone()), || true).unwrap();
    let current = fs::read(&file).unwrap();
    fs::write(&displaced, &games).unwrap();
    assert_eq!(
        register_file(&file, target(), |_, _| panic!()),
        Err(Status::RecoveryRequired)
    );
    assert_eq!(
        recover_interrupted(&file, &dir, || true),
        Err(Status::RecoveryRequired)
    );
    assert_eq!(fs::read(&file).unwrap(), current);
    fs::remove_file(&file).unwrap();
    assert_eq!(
        recover_interrupted(&file, &dir, || false),
        Err(Status::RecoveryRequired)
    );
    assert!(!file.exists());
    fs::write(&displaced, fixture(&[("Other", "changed.exe", "")])).unwrap();
    assert_eq!(
        recover_interrupted(&file, &dir, || true),
        Err(Status::RecoveryRequired)
    );
    assert!(!file.exists());
    fs::write(&displaced, &games).unwrap();
    let tries = Cell::new(0);
    assert_eq!(
        recover_interrupted(&file, &dir, || {
            tries.set(tries.get() + 1);
            if tries.get() == 2 {
                fs::write(&file, b"newer data").unwrap();
            }
            true
        }),
        Err(Status::RecoveryRequired)
    );
    assert_eq!(fs::read(&file).unwrap(), b"newer data");
    assert_eq!(fs::read(&displaced).unwrap(), games);
    fs::remove_file(&file).unwrap();
    recover_interrupted(&file, &dir, || true).unwrap();
    assert_eq!(fs::read(&file).unwrap(), games);
    assert!(!displaced.exists());
    s.put(Some(games.clone()), || true).unwrap();
    assert_eq!(fs::read(&file).unwrap(), current);
}

// Enter through the same library planning and publication code in two OS
// processes. The gate is after both reads, so both try to change one revision.
#[test]
fn simultaneous_setup_processes_cannot_overwrite_one_another() {
    use std::{
        os::windows::process::CommandExt,
        time::{Duration, Instant},
    };
    const ENV: &str = "SISR_QA_SHORTCUT_PROCESS";
    if let Some(child) = std::env::var_os(ENV) {
        let arg = child.to_str().unwrap();
        let (id, name) = arg.split_once(':').unwrap();
        let id: usize = id.parse().unwrap();
        assert!(
            id < 2
                && name.starts_with("sisr-shortcut-")
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        );
        let home = std::env::temp_dir().join(name);
        let file = home.join("config/shortcuts.vdf");
        let result = register_file(&file, target(), |before, change| {
            assert!(before.is_some());
            fs::write(home.join(format!("ready-{id}")), []).unwrap();
            let since = Instant::now();
            while !home.join(format!("ready-{}", 1 - id)).is_file() {
                assert!(since.elapsed() < Duration::from_secs(40));
                std::thread::sleep(Duration::from_millis(5));
            }
            let app = change.app;
            if publish(
                &file,
                before,
                change,
                target(),
                &home.join("backup"),
                || true,
            )
            .is_err()
            {
                return Err(Status::Failed);
            }
            Ok(app)
        });
        let outcome = match result {
            Ok((Status::Added, _)) => "added",
            Err(Status::Failed) => "rejected",
            other => panic!("unexpected setup result: {other:?}"),
        };
        fs::write(home.join(format!("outcome-{id}")), outcome).unwrap();
        return;
    }
    let sandbox = Temp::new();
    let file = sandbox.file();
    let before = fixture(&[("Existing", "Keep.exe", "-custom")]);
    fs::write(&file, &before).unwrap();
    let expected = plan(Some(&before), target()).unwrap().after;
    let children=(0..2).map(|id|{
        std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact","shortcut::registration::tests::simultaneous_setup_processes_cannot_overwrite_one_another"])
            .env(ENV,format!("{id}:{}",sandbox.0.file_name().unwrap().to_str().unwrap()))
            .stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped())
            .creation_flags(0x08000000).spawn().unwrap()
    }).collect::<Vec<_>>();
    for child in children {
        let log = child.wait_with_output().unwrap();
        assert!(log.status.success(), "{log:?}");
    }
    let mut results = (0..2)
        .map(|i| fs::read_to_string(sandbox.0.join(format!("outcome-{i}"))).unwrap())
        .collect::<Vec<_>>();
    results.sort();
    assert_eq!(results, ["added", "rejected"]);
    assert_eq!(fs::read(&file).unwrap(), expected);
    assert_eq!(sandbox.0.join("config").read_dir().unwrap().count(), 1);
    assert!(!catalog::shortcut_recovery_pending(&file).unwrap());
}

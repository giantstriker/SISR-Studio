//! Steam's foreground app can be Studio itself or a different running game.
//! Keep one account-scoped choice until that game exits or the user changes it.
use super::{HKCU, active, game_id, libraries, number, reg, steam, title_in};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::Mutex,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, KEY_ENUMERATE_SUB_KEYS, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME, STILL_ACTIVE, SYSTEMTIME},
    System::{
        Threading::{
            GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
        Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
    },
};

fn account() -> u32 {
    number("\\ActiveProcess", "ActiveUser")
}

fn flagged(id: u32) -> bool {
    number(&format!("\\Apps\\{id}"), "Running") == 1
}

// A running game can stay in Apps while RunningAppID points to Studio.
fn running_ids() -> Vec<u32> {
    #[cfg(test)]
    if let Some(ids) = super::GAME_FIXTURE.with_borrow(|f| f.as_ref().map(|x| x.2.clone())) {
        return ids;
    }
    let mut ids = Vec::new();
    let sub: Vec<_> = "Software\\Valve\\Steam\\Apps\0".encode_utf16().collect();
    let mut key = null_mut();
    unsafe {
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            sub.as_ptr(),
            0,
            KEY_ENUMERATE_SUB_KEYS,
            &mut key,
        ) != 0
        {
            return ids;
        }
        let mut name = [0u16; 256];
        for index in 0.. {
            let mut n = name.len() as u32;
            if RegEnumKeyExW(
                key,
                index,
                name.as_mut_ptr(),
                &mut n,
                null(),
                null_mut(),
                null_mut(),
                null_mut(),
            ) != 0
            {
                break;
            }
            if let Ok(id) = String::from_utf16_lossy(&name[..n as usize]).parse::<u32>()
                && game_id(id).is_some()
                && flagged(id)
            {
                ids.push(id);
            }
        }
        RegCloseKey(key);
    }
    ids
}

// Some games are already open when Studio starts and do not have a live
// Apps\...\Running flag. Steam's own process log associates the real game
// AppID with its processes. A log entry alone must never authorize a write.
#[derive(Debug)]
struct Tracked {
    app: u32,
    pid: u32,
    added: String,
    image: String,
}

fn parse_tracked(text: &str) -> Vec<Tracked> {
    let mut result = Vec::<Tracked>::new();
    for line in text.lines() {
        let Some((time, event)) = line.strip_prefix('[').and_then(|l| l.split_once("] ")) else {
            continue;
        };
        if event.starts_with("Client version:") {
            result.clear();
            continue;
        }
        if let Some(id) = event
            .strip_prefix("Remove ")
            .and_then(|s| s.strip_suffix(" from running list"))
            .and_then(|v| v.parse::<u32>().ok())
        {
            result.retain(|t| t.app != id);
            continue;
        }
        let Some((id, rest)) = event.strip_prefix("AppID ").and_then(|v| v.split_once(' ')) else {
            continue;
        };
        let Ok(app) = id.parse::<u32>() else { continue };
        if game_id(app).is_none() {
            continue;
        }
        if let Some(pid) = rest
            .strip_prefix("no longer tracking PID ")
            .and_then(|v| v.split([',', ' ']).next()?.parse::<u32>().ok())
        {
            result.retain(|t| t.app != app || t.pid != pid);
            continue;
        }
        let Some((pid, command)) = rest
            .strip_prefix("adding PID ")
            .and_then(|s| s.split_once(" as a tracked process"))
        else {
            continue;
        };
        let Ok(pid) = pid.parse::<u32>() else {
            continue;
        };
        result.retain(|t| t.pid != pid);
        // Extract only the executable, never retain or execute arguments.
        let command = command.trim().trim_start_matches('"');
        let image = if command.is_empty() {
            String::new()
        } else if let Some(end) = command.to_ascii_lowercase().find(".exe") {
            command[..end + 4].replace('/', "\\")
        } else {
            continue;
        };
        if pid == 0
            || (!image.is_empty() && !Path::new(&image).is_absolute())
            || time.len() != 19
            || !time.bytes().zip(b"0000-00-00 00:00:00").all(|(b, &p)| {
                if p == b'0' {
                    b.is_ascii_digit()
                } else {
                    b == p
                }
            })
        {
            continue;
        }
        result.push(Tracked {
            app,
            pid,
            added: time.into(),
            image,
        });
    }
    result
}

/// A log line without a command line is only a hint. The image must be in
/// the application's actual installation folder, not just the Steam library.
fn belongs_to_game(steamapps: &Path, app: u32, image: &Path, manifest: &str) -> bool {
    let Ok(items) = crate::vdf::read_all(manifest) else {
        return false;
    };
    let Some(info) = items
        .iter()
        .find(|e| e.name.eq_ignore_ascii_case("AppState"))
    else {
        return false;
    };
    let folder = info.text("installdir");
    if info.text("appid").parse::<u32>() != Ok(app)
        || folder.is_empty()
        || folder == "."
        || folder == ".."
        || folder.contains([':', '\\', '/'])
    {
        return false;
    }
    let installed = steamapps.join("common").join(folder);
    image
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        && image
            .ancestors()
            .skip(1)
            .any(|dir| dir.as_os_str().eq_ignore_ascii_case(installed.as_os_str()))
        && !image
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
}

fn installed_image(app: u32, image: &str) -> bool {
    let image = Path::new(image.trim_start_matches(r"\\?\"));
    let Some(steamapps) = image.ancestors().find(|p| {
        p.file_name()
            .is_some_and(|s| s.eq_ignore_ascii_case("steamapps"))
    }) else {
        return false;
    };
    let Some(steam) = steam() else { return false };
    if !libraries(steam).iter().any(|root| {
        root.join("steamapps")
            .as_os_str()
            .eq_ignore_ascii_case(steamapps.as_os_str())
    }) {
        return false;
    }
    let manifest = steamapps.join(format!("appmanifest_{app}.acf"));
    let Ok(meta) = std::fs::symlink_metadata(&manifest) else {
        return false;
    };
    if !meta.is_file() || meta.len() > 1024 * 1024 || meta.file_attributes() & 0x400 != 0 {
        return false;
    }
    std::fs::read_to_string(manifest).is_ok_and(|acf| belongs_to_game(steamapps, app, image, &acf))
}

#[cfg(test)]
fn tracked(text: &str) -> Vec<Tracked> {
    parse_tracked(text)
        .into_iter()
        .filter(|item| !item.image.is_empty())
        .collect()
}

#[test]
fn pid_only_records_must_match_the_exact_steam_folder_before_becoming_targets() {
    let text = r#"[2026-12-22 18:44:02] AppID 730 adding PID 12 as a tracked process
[2026-12-22 18:44:04] AppID 824270 adding PID 16 as a tracked process
[2026-12-22 18:44:06] AppID 730 no longer tracking PID 12, exit code 0"#;
    assert!(tracked(text).is_empty());
    let entries = parse_tracked(text);
    assert_eq!(entries.len(), 1);
    let item = &entries[0];
    assert_eq!((item.app, item.pid), (824270, 16));
    assert!(item.image.is_empty());
    let manifest = r#""AppState" { "appid" "824270" "installdir" "Controller Demo" }"#;
    let matches = |id, p: &str, m: &str| {
        belongs_to_game(Path::new(r"C:\Games\SteamApps"), id, Path::new(p), m)
    };
    let exe = r"c:\Games\steamapps\common\Controller Demo\Binaries\Win64\Game.exe";
    assert!(matches(824270, exe, manifest));
    assert!(!matches(730, exe, manifest));
    for other in [
        r"C:\Games\steamapps\common\Controller Demo 2\Game.exe",
        r"C:\Games\steamapps\common\Controller Demo\..\App.exe",
        r"C:\Games\steamapps\common\Controller Demo\Game.dll",
        r"D:\Games\steamapps\common\Controller Demo\Game.exe",
    ] {
        assert!(!matches(824270, other, manifest));
    }
    assert!(!matches(
        824270,
        exe,
        &manifest.replace("Controller Demo", "..")
    ));
    assert!(!matches(
        824270,
        exe,
        &manifest.replace("Controller Demo", r"Controller Demo\Binaries")
    ));
}

impl Tracked {
    fn matches(&self, image: &str, started: &str) -> bool {
        // Steam timestamps have one-second precision in local time. A later
        // start is a reused Windows PID, even for the same executable.
        image
            .trim_start_matches(r"\\?\")
            .eq_ignore_ascii_case(self.image.trim_start_matches(r"\\?\"))
            && started <= self.added.as_str()
    }

    fn live_image(&self) -> Option<String> {
        let mut path = [0u16; 1024];
        let mut n = path.len() as u32;
        let (mut created, mut exit, mut kernel, mut user) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
        let mut status = 0;
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, self.pid);
            if handle.is_null() {
                return None;
            }
            let ok = QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut n) != 0
                && GetProcessTimes(handle, &mut created, &mut exit, &mut kernel, &mut user) != 0
                && GetExitCodeProcess(handle, &mut status) != 0
                && status == STILL_ACTIVE as u32;
            CloseHandle(handle);
            if !ok
                || FileTimeToSystemTime(&created, &mut utc) == 0
                || SystemTimeToTzSpecificLocalTime(null(), &utc, &mut local) == 0
            {
                return None;
            }
        }
        let image = String::from_utf16_lossy(&path[..n as usize]);
        let started = format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            local.wYear, local.wMonth, local.wDay, local.wHour, local.wMinute, local.wSecond
        );
        (if self.image.is_empty() {
            started <= self.added && installed_image(self.app, &image)
        } else {
            self.matches(&image, &started)
        })
        .then_some(image)
    }

    fn alive(&self) -> bool {
        self.live_image().is_some()
    }
}

#[derive(Default)]
struct Log {
    stamp: Option<(PathBuf, u64, u64)>,
    entries: Vec<Tracked>,
    unnamed: Vec<Tracked>,
}
impl Log {
    fn update(&mut self) {
        if self.reload().is_none() {
            *self = Self::default();
        }
    }
    fn reload(&mut self) -> Option<()> {
        let path = steam()?.join("logs/gameprocess_log.txt");
        let meta = std::fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() || meta.file_attributes() & 0x400 != 0 {
            return None;
        }
        let stamp = (path, meta.file_size(), meta.last_write_time());
        if self.stamp.as_ref() == Some(&stamp) {
            return Some(());
        }
        // Bound reads even for a damaged or oversized log. The first load
        // replays prior launches; steady state only checks file metadata.
        const LIMIT: u64 = 4 * 1024 * 1024;
        let mut file = File::open(&stamp.0).ok()?;
        let start = stamp.1.saturating_sub(LIMIT);
        file.seek(SeekFrom::Start(start)).ok()?;
        let mut bytes = Vec::new();
        file.take(LIMIT).read_to_end(&mut bytes).ok()?;
        let text = String::from_utf8_lossy(&bytes);
        (self.entries, self.unnamed) = parse_tracked(if start == 0 {
            &text
        } else {
            text.split_once('\n')?.1
        })
        .into_iter()
        .partition(|item| !item.image.is_empty());
        self.stamp = Some(stamp);
        Some(())
    }

    fn confirms(&self, id: u32) -> bool {
        self.entries
            .iter()
            .chain(self.unnamed.iter())
            .any(|entry| entry.app == id && entry.alive())
    }
}

#[derive(Default)]
struct Games {
    user: u32,
    ids: Vec<u32>,
    selected: Option<u32>,
    checked: Option<Instant>,
    names: Vec<(u32, String)>,
    log: Log,
}
static GAMES: Mutex<Games> = Mutex::new(Games {
    user: 0,
    ids: Vec::new(),
    selected: None,
    checked: None,
    names: Vec::new(),
    log: Log {
        stamp: None,
        entries: Vec::new(),
        unnamed: Vec::new(),
    },
});

impl Games {
    fn update(&mut self, user: u32, foreground: u32, mut ids: Vec<u32>) {
        if user == 0 {
            ids.clear();
        } else {
            ids.push(foreground);
            ids.retain(|&id| game_id(id).is_some());
            ids.sort_unstable();
            ids.dedup();
        }
        if self.user != user {
            self.user = user;
            self.selected = None;
        }
        if self.ids != ids {
            self.names.clear();
            self.ids = ids;
        }
        self.selected = self
            .selected
            .filter(|id| self.ids.contains(id))
            .or_else(|| self.ids.contains(&foreground).then_some(foreground))
            .or_else(|| self.ids.first().copied());
        self.checked = Some(Instant::now());
    }

    fn refresh(&mut self, force: bool) {
        if !force
            && self
                .checked
                .is_some_and(|t| t.elapsed() < Duration::from_millis(300))
        {
            return;
        }
        let user = account();
        let foreground = active();
        let mut ids = if user == 0 { vec![] } else { running_ids() };
        if user != 0 {
            self.log.update();
            for item in &self.log.entries {
                if item.app != foreground && !ids.contains(&item.app) && item.alive() {
                    ids.push(item.app);
                }
            }
        }
        // A disappearing registry key during enumeration must not switch a
        // still-running, locked target to a newly foregrounded app.
        if let Some(id) = self.selected
            && self.user == user
            && user != 0
            && !ids.contains(&id)
            // An appended Steam log can move a verified PID back to the
            // hints list. Recheck its manifest before releasing the lock.
            && (flagged(id) || self.log.confirms(id))
        {
            ids.push(id);
        }
        self.update(user, foreground, ids);
    }

    fn choose(&mut self, id: u32) -> Result<(), String> {
        if !self.ids.contains(&id) {
            return Err("所选游戏已退出，请重新选择正在运行的游戏。".into());
        }
        self.selected = Some(id);
        Ok(())
    }
}

fn games() -> std::sync::MutexGuard<'static, Games> {
    GAMES.lock().unwrap_or_else(|e| e.into_inner())
}

/// The foreground identity is independent of Steam's global RunningAppID,
/// which is sometimes Studio, another game or a Steam dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct GameIdentity {
    pub app: u32,
    pub user: u32,
}

impl GameIdentity {
    pub(crate) fn current(self) -> bool {
        self.user != 0 && self.user == account() && still_selected(self.app)
    }
}

impl Log {
    fn identify(
        &self,
        pid: u32,
        user: u32,
        alive: impl Fn(&Tracked) -> bool,
    ) -> Option<GameIdentity> {
        if user == 0 || pid == 0 {
            return None;
        }
        self.entries
            .iter()
            .find(|entry| entry.pid == pid && alive(entry))
            .map(|entry| GameIdentity {
                app: entry.app,
                user,
            })
    }
}

/// Probe without changing the selected VDF. A draft, a native edit, or the
/// global output mode may still require the previous target.
pub(crate) fn game_for_pid(pid: u32) -> Option<GameIdentity> {
    if pid == 0 || pid == std::process::id() {
        return None;
    }
    let user = account();
    if user == 0 {
        return None;
    }
    let mut games = games();
    games.log.update();
    if let Some(id) = games.log.identify(pid, user, Tracked::alive) {
        return Some(id);
    }
    // Only resolve hints for the actual focused process, never for every
    // helper Steam mentions. Revalidated entries expire on the next log change.
    let slot = games.log.unnamed.iter().position(|item| item.pid == pid)?;
    let image = games.log.unnamed[slot].live_image()?;
    let mut item = games.log.unnamed.swap_remove(slot);
    item.image = image;
    let id = GameIdentity {
        app: item.app,
        user,
    };
    games.log.entries.push(item);
    games.checked = None;
    Some(id)
}

pub(crate) fn select_foreground(game: GameIdentity) -> Result<(), String> {
    let mut games = games();
    games.refresh(true);
    if games.user != game.user || game.user == 0 {
        return Err("Steam 账号已切换，请重新打开布局".into());
    }
    games.choose(game.app)
}

#[test]
fn foreground_requires_a_live_pid_and_does_not_change_the_draft_target() {
    let mut g = Games::default();
    let text = r#"[2026-12-22 18:44:02] AppID 730 adding PID 12 as a tracked process "D:\Games\game.exe"
[2026-12-22 18:44:04] AppID 824270 adding PID 16 as a tracked process "D:\Other\game.exe"
[2026-12-22 18:44:05] AppID 12757151246909964288 adding PID 17 as a tracked process "D:\Studio.exe""#;
    g.log.entries = tracked(text);
    g.update(42, 730, vec![730, 824270]);
    let lookup = |pid, user| {
        g.log.identify(pid, user, |t| {
            t.matches(r"D:\Other\game.exe", "2026-12-22 18:44:04")
        })
    };
    assert_eq!(
        lookup(16, 42),
        Some(GameIdentity {
            app: 824270,
            user: 42
        })
    );
    assert_eq!(lookup(12, 42), None);
    assert_eq!(lookup(16, 0), None);
    assert_eq!(lookup(0, 42), None);
    assert_eq!(lookup(17, 42), None);
    assert_eq!(g.log.identify(16, 42, |_| false), None);
    assert_eq!(g.selected, Some(730));
    g.log.entries = tracked(&format!(
        "{text}\n[2026-12-22 18:45:00] AppID 824270 no longer tracking PID 16, exit code 0"
    ));
    assert_eq!(g.log.identify(16, 42, |_| true), None);
}

pub fn selected_game() -> Option<u32> {
    let mut games = games();
    games.refresh(false);
    games.selected
}

pub fn game_lock() -> Option<u32> {
    selected_game()
}

/// Zero reselects the foreground game. Automatic selections are sticky too.
pub fn select_game(id: u32) -> Result<(), String> {
    let mut games = games();
    if id == 0 {
        games.selected = None;
    }
    games.refresh(true);
    if id == 0 {
        return Ok(());
    }
    games.choose(id)
}

/// Check the exact target directly before issuing a read or write. Never trust
/// the menu's cached list for a layout operation or substitute another game.
pub(crate) fn still_selected(id: u32) -> bool {
    let mut games = games();
    if games.selected != Some(id)
        || games.user == 0
        || games.user != account()
        || game_id(id).is_none()
    {
        return false;
    }
    if active() == id || flagged(id) {
        return true;
    }
    games.log.update();
    games.log.confirms(id)
}

pub(super) fn ids() -> Vec<u32> {
    let mut games = games();
    games.refresh(false);
    games.ids.clone()
}

pub(super) fn registry_name(id: u32) -> Option<String> {
    let raw = reg(
        HKCU,
        &format!("Software\\Valve\\Steam\\Apps\\{id}"),
        "Name",
        2,
    )?;
    let name = String::from_utf16_lossy(&raw)
        .trim_end_matches('\0')
        .trim()
        .to_owned();
    (!name.is_empty()).then_some(name)
}

pub fn running_games() -> Vec<(u32, String)> {
    let (ids, user) = {
        let mut games = games();
        games.refresh(false);
        if !games.names.is_empty() || games.ids.is_empty() {
            return games.names.clone();
        }
        (games.ids.clone(), games.user)
    };
    // Look up titles once per changed list, outside the selection lock.
    let roots = steam().map(libraries).unwrap_or_default();
    let mut names: Vec<_> = ids
        .iter()
        .map(|&id| (id, title_in(&id.to_string(), &roots)))
        .collect();
    names.sort_by_cached_key(|(id, title)| (title.to_lowercase(), *id));
    let mut games = games();
    if games.ids == ids && games.user == user {
        games.names = names;
    }
    games.names.clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn current_windows_process_confirms_log_entry_until_steam_removes_it() {
        // The build tools may have launched us through a SUBST drive.
        let exe = std::env::current_exe().unwrap().canonicalize().unwrap();
        let pid = std::process::id();
        let line = format!(
            r#"[2099-12-22 18:44:02] AppID 518030 adding PID {pid} as a tracked process ""{}" test""#,
            exe.display()
        );
        let mut log = Log {
            entries: tracked(&line),
            ..Default::default()
        };
        assert!(log.confirms(518030));
        assert!(!log.confirms(824270));
        log.entries = tracked(&line.replace("2099-", "1900-"));
        assert!(!log.confirms(518030));
        log.entries = tracked(&format!(
            "{line}\n[2099-12-22 18:44:03] Remove 518030 from running list"
        ));
        assert!(!log.confirms(518030));
    }

    #[test]
    fn game_started_before_studio_survives_focus_change_until_last_tracked_exit() {
        let text = r#"[2026-12-22 00:59:30] AppID 730 adding PID 22 as a tracked process "D:\Games\old.exe"
[2026-12-22 01:00:44] Client version: 1797451042
[2026-12-22 18:44:02] AppID 518030 adding PID 16252 as a tracked process ""D:\game\steam\steamapps\common\Aim Hero\Aim Hero.exe""
[2026-12-22 18:44:03] AppID 518030 adding PID 16253 as a tracked process "D:/game/client.exe -x"
[2026-12-22 18:45:00] AppID 12757151246909964288 adding PID 46312 as a tracked process "D:\Studio.exe"
[2026-12-22 18:45:01] AppID 518030 no longer tracking PID 16253, exit code 0"#;
        let records = tracked(text);
        assert_eq!(records.len(), 1);
        let game = &records[0];
        assert_eq!((game.app, game.pid), (518030, 16252));
        let path = r"D:\Game\Steam\steamapps\common\Aim Hero\Aim Hero.exe";
        assert!(game.matches(path, "2026-12-22 18:44:02"));
        assert!(!game.matches(path, "2026-12-22 18:44:03"));
        assert!(!game.matches(r"D:\Game\Other\Aim Hero.exe", "2026-12-22 18:44:01"));
        let mut g = Games::default();
        g.update(1, 2970255736, vec![game.app]);
        assert_eq!(g.selected, Some(518030));
        for end in [
            "AppID 518030 no longer tracking PID 16252, exit code 0",
            "Remove 518030 from running list",
        ] {
            assert!(tracked(&format!("{text}\n[2026-12-22 18:53:21] {end}")).is_empty());
        }
    }

    #[test]
    fn ignore_unqualified_and_reused_process_records() {
        let events = r#"[2026-12-22 18:44:02] AppID 518030 adding PID 12 as a tracked process "D:\Aim Hero.exe"
[2026-12-22 18:44:04] AppID 824270 adding PID 12 as a tracked process ""D:\Game\Trainer.exe" Binaries"
[2026-12-22 18:44:05] AppID 824270 adding PID 16 as a tracked process
[2026-12-22 18:44:06] AppID 241100 adding PID 20 as a tracked process "C:\Steam\utility.exe"
[2026-12-22 18:44:07] AppID 518030 adding PID 30 as a tracked process "unqualified.exe /arg""#;
        let entries = tracked(events);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].app, 824270);
        assert_eq!(entries[0].image, r"D:\Game\Trainer.exe");
    }

    #[test]
    fn lock_ignores_focus_and_foreground_studio_but_expires_on_exit() {
        let mut g = Games::default();
        let studio = 0xb109ab00;
        g.update(1, 824270, vec![730, 824270, 730, 0, 241100, studio]);
        assert_eq!(g.ids, [730, 824270]);
        assert_eq!(g.selected, Some(824270));
        g.update(1, 730, vec![824270]);
        assert_eq!(g.selected, Some(824270));
        g.choose(730).unwrap();
        g.update(1, studio, vec![824270, 730]);
        assert_eq!(g.selected, Some(730));
        assert!(g.choose(studio).is_err() && g.choose(999).is_err());
        assert_eq!(g.selected, Some(730));
        g.update(1, studio, vec![824270]);
        assert_eq!(g.selected, Some(824270));
        g.update(1, studio, vec![]);
        assert_eq!(g.selected, None);
    }

    #[test]
    fn account_switch_resets_lock_and_foreground_is_a_fallback() {
        let mut g = Games::default();
        g.update(1, 42, vec![]);
        assert_eq!(g.selected, Some(42));
        g.update(2, 43, vec![42, 43]);
        assert_eq!(g.selected, Some(43));
        g.update(0, 43, vec![42, 43]);
        assert_eq!(g.selected, None);
        assert!(g.ids.is_empty());
    }
}

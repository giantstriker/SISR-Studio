mod batch;
mod parse_cache;
pub(crate) use parse_cache::open_profile;
pub(crate) mod shared;
pub(crate) mod studio;
pub(crate) use batch::{
    DISPLACED_SHORTCUTS, directories as pin_directories, publish_shortcuts,
    restore_shortcuts, shortcut_recovery_pending,
};
mod family_name;
pub mod removal;
pub use family_name::visible_for_mode;
pub use output::save_family;
mod output;
pub(crate) fn physical_layout(text: &str, kind: &str) -> Result<String, String> {
    crate::advanced::menus::steam_menus(output::typed(text, kind)?)
}
pub use output::{for_output, for_selection};
mod named;
mod placeholder;
pub(crate) use placeholder::blank_game_autosave;
mod running;
pub mod snapshot;
use crate::Editor;
pub use named::{create_named, ensure_default_game_vdf};
pub(crate) use named::open_foreground;
pub(crate) use running::{GameIdentity, game_for_pid, select_foreground, still_selected};
pub use running::{game_lock, running_games, select_game, selected_game};
use std::{
    collections::HashMap,
    fs,
    io::Write,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
};
#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(
        hkey: isize,
        sub: *const u16,
        value: *const u16,
        flags: u32,
        ty: *mut u32,
        output: *mut u8,
        size: *mut u32,
    ) -> i32;
}
const HKCU: isize = -2147483647;
const HKLM: isize = -2147483646;
pub(crate) fn registered_steam_exe() -> Option<PathBuf> {
    [r"Software\WOW6432Node\Valve\Steam", r"Software\Valve\Steam"]
        .into_iter()
        .filter_map(|key| reg(HKLM, key, "InstallPath", 2))
        .map(|v| {
            PathBuf::from(String::from_utf16_lossy(&v).trim_end_matches('\0')).join("steam.exe")
        })
        .find(|p| p.is_absolute() && p.is_file())
}
fn reg(hive: isize, sub: &str, k: &str, flag: u32) -> Option<Vec<u16>> {
    let sub: Vec<_> = format!("{sub}\0").encode_utf16().collect();
    let key: Vec<_> = format!("{k}\0").encode_utf16().collect();
    let mut buf = vec![0u16; 2048];
    let mut size = 4096;
    if unsafe {
        RegGetValueW(
            hive,
            sub.as_ptr(),
            key.as_ptr(),
            flag,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    } != 0
    {
        return None;
    }
    buf.truncate((size / 2) as usize);
    Some(buf)
}
pub(crate) fn steam_user_setting(key:&str) -> Option<String> {
    let value=reg(HKCU,r"Software\Valve\Steam",key,2)?;
    String::from_utf16(&value).ok().map(|s|s.trim_end_matches('\0').to_owned()).filter(|s|!s.is_empty())
}
fn number(sub: &str, key: &str) -> u32 {
    #[cfg(test)]
    if let Some(value) = GAME_FIXTURE.with_borrow(|fixture| {
        fixture.as_ref().map(|(_, user, ids)| match key {
            "ActiveUser" => *user,
            "Running" => u32::from(ids.iter().any(|id| sub == format!(r"\Apps\{id}"))),
            _ => 0,
        })
    }) {
        return value;
    }
    reg(HKCU, &format!("Software\\Valve\\Steam{sub}"), key, 16)
        .filter(|v| v.len() == 2)
        .map_or(0, |v| v[0] as u32 | ((v[1] as u32) << 16))
}
pub(crate) fn steam_pid() -> u32 {
    number("\\ActiveProcess", "pid")
}
pub fn active() -> u32 {
    number("", "RunningAppID")
}
// Steam 内部应用和非 Steam 快捷方式不应成为游戏模式的写入目标。
pub(crate) fn input_account() -> u32 {
    number("\\ActiveProcess", "ActiveUser")
}

pub(crate) fn input_games() -> Vec<u32> {
    running::ids()
}

pub(crate) fn game_id(id: u32) -> Option<String> {
    match id {
        0 | 769 | 241100 | 250820 | 413080 | 413090 | 443510 | 588460 | 0x80000000..=u32::MAX => {
            None
        }
        _ => Some(id.to_string()),
    }
}
// Snapshot fixture tests exercise title/shortcut fallbacks using temporary
// roots. Keep the live integration tests and other threads unaffected.
#[cfg(test)]
thread_local! {
    static ISOLATED_CATALOG: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(crate) static GAME_FIXTURE: std::cell::RefCell<Option<(PathBuf, u32, Vec<u32>)>> =
        const { std::cell::RefCell::new(None) };
}

pub fn steam() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(path) = GAME_FIXTURE.with_borrow(|f| f.as_ref().map(|x| x.0.clone())) {
        return Some(path);
    }
    #[cfg(test)]
    if ISOLATED_CATALOG.get() {
        return None;
    }
    crate::desktop::prefs()["SteamDir"]
        .as_str()
        .map(PathBuf::from)
        .filter(|p| p.join("steam.exe").is_file())
        .or_else(detected)
}
pub fn detected() -> Option<PathBuf> {
    let locations = [
        (HKCU, r"Software\Valve\Steam", "SteamPath"),
        (HKLM, r"Software\WOW6432Node\Valve\Steam", "InstallPath"),
        (HKLM, r"Software\Valve\Steam", "InstallPath"),
    ];
    let defaults = [
        r"C:\Program Files (x86)\Steam",
        r"C:\Program Files\Steam",
        r"D:\Steam",
        r"E:\Steam",
        r"D:\SteamLibrary",
        r"E:\SteamLibrary",
    ];
    locations
        .into_iter()
        .filter_map(|(hive, sub, key)| reg(hive, sub, key, 2))
        .map(|path| {
            PathBuf::from(
                String::from_utf16_lossy(&path)
                    .trim_end_matches('\0')
                    .replace('/', "\\"),
            )
        })
        .chain(defaults.into_iter().map(PathBuf::from))
        .find(|path| path.is_absolute() && path.join("steam.exe").is_file())
}
pub fn apps() -> Option<PathBuf> {
    #[cfg(test)]
    if ISOLATED_CATALOG.get() {
        return None;
    }
    let user = number("\\ActiveProcess", "ActiveUser");
    if user == 0 {
        return None;
    }
    Some(
        steam()?
            .join("steamapps/common/Steam Controller Configs")
            .join(user.to_string())
            .join("config"),
    )
}
fn libraries(steam: PathBuf) -> Vec<PathBuf> {
    let mut roots = vec![steam];
    if let Ok(v) = fs::read_to_string(roots[0].join("steamapps/libraryfolders.vdf"))
        && let Ok(entries) = crate::vdf::read_all(&v)
        && let Some(libs) = entries
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case("libraryfolders"))
    {
        for lib in &libs.children {
            if lib.name.parse::<u32>().is_err() {
                continue;
            }
            let path = PathBuf::from(lib.value.as_deref().unwrap_or_else(|| lib.text("path")));
            if path.is_absolute() && !roots.contains(&path) {
                roots.push(path);
            }
        }
    }
    roots
}
fn manifest_name(s: &str) -> Option<String> {
    let entries = crate::vdf::read_all(s).ok()?;
    let app = entries
        .iter()
        .find(|e| e.name.eq_ignore_ascii_case("AppState"))?;
    let name = app.text("name").trim();
    (!name.is_empty()).then(|| name.to_owned())
}
pub fn title(id: &str) -> String {
    if id.parse::<u32>().is_err() {
        return title_in(id, &[]);
    }
    title_in(id, &steam().map(libraries).unwrap_or_default())
}
fn title_in(id: &str, roots: &[PathBuf]) -> String {
    if crate::shortcut::studio_title(id) {
        return crate::PRODUCT_NAME.into();
    }
    if let Ok(app) = id.parse::<u32>() {
        for path in roots {
            if let Some(n) =
                fs::read_to_string(path.join(format!("steamapps/appmanifest_{id}.acf")))
                    .ok()
                    .and_then(|s| manifest_name(&s))
            {
                return n;
            }
        }
        #[cfg(test)]
        if ISOLATED_CATALOG.get() {
            return id.to_owned();
        }
        if let Some(n) = running::registry_name(app) {
            return n;
        }
    }
    id.to_owned()
}
fn is_link(path: &Path) -> bool {
    // FILE_ATTRIBUTE_REPARSE_POINT also excludes Windows junctions.
    fs::symlink_metadata(path).is_ok_and(|m| m.file_attributes() & 0x400 != 0)
}
fn children(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| !is_link(p))
        .collect()
}
pub const INTERNAL_PHYSICAL_STEM: &str = "_studio_physical";

pub fn is_internal_stem(stem: &str) -> bool {
    let lower = stem.to_ascii_lowercase();
    if lower == INTERNAL_PHYSICAL_STEM || lower == "_studio_virtual" {
        return true;
    }
    // Legacy mirrors were named <prefix>_<unix seconds>_<sequence>. A user
    // choosing the same prefix must not lose a named layout on the next sync.
    let Some((stamp, sequence)) = lower.strip_prefix("_studio_physical_")
        .or_else(|| lower.strip_prefix("_studio_virtual_"))
        .and_then(|suffix| suffix.split_once('_'))
    else {
        return false;
    };
    stamp.len() == 10 && stamp.bytes().all(|c| c.is_ascii_digit())
        && !sequence.is_empty() && sequence.bytes().all(|c| c.is_ascii_digit())
        && sequence.parse::<u64>().is_ok()
}

pub fn is_internal_layout(path: &Path) -> bool {
    path.file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(is_internal_stem)
}

pub(crate) fn publish_physical(
    src: &Path,
    expected_src: &str,
    previous: Option<&str>,
    next: &str,
) -> Result<(), String> {
    batch::publish_physical(src, expected_src, previous, next)
}

pub(crate) fn save_editor(path: &Path, disk: String, next: &str) -> Result<(), String> {
    batch::save_editor(path, disk, next)
}

// The gyro base conversion must not publish a snapshot over a later Steam edit.
pub(crate) fn replace_gyro_base(path: &Path, expected: String, next: String) -> Result<(), String> {
    batch::commit_transient(
        vec![(path.to_owned(), Some(expected), next)],
        path.parent().ok_or("缺少布局目录")?,
    )
}
fn validate_mapping_path(path: &Path) -> Result<(), String> {
    if is_internal_layout(path)
        || !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("vdf"))
        || !path.is_file()
        || is_link(path)
    {
        return Err("无效的映射文件".into());
    }
    Ok(())
}

// Enumerating sources or taking a snapshot must never run Editor::load's
// optional gyro repair. A backup must contain the bytes before conversion.
fn inspect_mapping(path: &Path) -> Result<std::sync::Arc<crate::profile::Profile>, String> {
    validate_mapping_path(path)?;
    let raw = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let profile = parse_cache::parsed(raw)?;
    require_mapping(&profile)?;
    Ok(profile)
}

fn read_mapping(path: &Path) -> Result<crate::profile::Profile, String> {
    inspect_mapping(path).map(std::sync::Arc::unwrap_or_clone)
}

// A foreground change must not retype a controller or convert an existing
// gyro mapping. Explicit controller changes and saves use the normal path.
pub(crate) fn read_foreground(game: GameIdentity, path: &Path) -> Result<Editor, String> {
    let current = || game.current() && is_current_layout(path, true);
    if !current() {
        return Err("前台游戏已改变，请重试".into());
    }
    let profile = read_mapping(path)?;
    if !current() || blank_game_autosave(path, &profile.text) {
        return Err("Steam 正在更新布局，请稍后重试".into());
    }
    Ok(Editor::from_profile(path, profile))
}

pub(crate) fn mapped(path: &Path) -> Result<Editor, String> {
    validate_mapping_path(path)?;
    let doc = Editor::load(path)?;
    require_mapping(&doc.profile)?;
    Ok(doc)
}
fn require_mapping(profile: &crate::profile::Profile) -> Result<(), String> {
    // The simple editor has no button rows for some stick/gyro-only layouts.
    if profile.sets.iter().all(|s| s.rows.is_empty()) {
        let root = crate::vdf::read(&profile.text)?;
        if !root.all("group").any(|g| !g.children.is_empty())
            && !root.all("preset").any(|p| {
                p.all("group_source_bindings")
                    .any(|b| !b.children.is_empty())
            })
        {
            return Err("没有可用的映射".into());
        }
    }
    Ok(())
}

#[cfg(test)]
const STUDIO: &str = "steaminput studio";
struct Folder {
    rank: u8,
    name: String,
    path: PathBuf,
    files: Vec<PathBuf>,
}

// Both sides of the backup page match on the display name. Use a common
// catalogue so games with identical titles cannot share each other's files.
fn folders(
    root: &Path,
    games: &[u32],
    studio_id: Option<String>,
    current_studio: &str,
    resolve: impl Fn(&str) -> String,
) -> Vec<Folder> {
    let mut ids: Vec<_> = children(root)
        .into_iter()
        .filter(|p| p.is_dir())
        .filter_map(|p| p.file_name()?.to_str().map(str::to_owned))
        .collect();
    if !ids.iter().any(|id| id.eq_ignore_ascii_case(current_studio)) {
        ids.push(current_studio.into());
    }
    for id in games.iter().copied().filter_map(game_id) {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    let mut rows = vec![];
    let mut counts = HashMap::new();
    for id in ids {
        let studio = id.eq_ignore_ascii_case(current_studio);
        // Only list, select and back up the current shortcut's directory.
        if !studio && (crate::shortcut::studio_title(&id) || Some(&id) == studio_id.as_ref()) {
            continue;
        }
        let running = id.parse::<u32>().is_ok_and(|game| games.contains(&game));
        let path = root.join(&id);
        if is_link(&path) {
            continue;
        }
        let mut files: Vec<_> = children(&path)
            .into_iter()
            .filter(|p| !shared::runtime(p) && inspect_mapping(p).is_ok())
            .collect();
        if !studio && !running && files.is_empty() {
            continue;
        }
        files.sort_by_cached_key(|p| p.to_string_lossy().to_lowercase());
        let name = if studio {
            crate::PRODUCT_NAME.into()
        } else {
            resolve(&id)
        };
        *counts.entry(name.to_lowercase()).or_insert(0usize) += 1;
        rows.push(Folder {
            rank: if studio {
                0
            } else if running {
                1
            } else {
                2
            },
            name,
            path,
            files,
        });
    }
    for row in &mut rows {
        if counts[&row.name.to_lowercase()] > 1 {
            row.name.push_str(&format!(
                "  ·  {}",
                row.path.file_name().unwrap().to_string_lossy()
            ));
        }
    }
    rows.sort_by_cached_key(|row| (row.rank, row.name.to_lowercase()));
    rows
}
fn live_folders(root: &Path) -> Vec<Folder> {
    let libraries = steam().map(libraries).unwrap_or_default();
    let identity = crate::shortcut::identity();
    folders(
        root,
        &running::ids(),
        identity.as_ref().map(|(id, _)| id.to_string()),
        identity
            .as_ref()
            .map_or(crate::shortcut::DEFAULT_FOLDER, |(_, title)| title),
        |id| title_in(id, &libraries),
    )
}
type Entries = Vec<(String, PathBuf)>;

// Both panels refer to the same names and indices, even if Steam updates
// a file while the UI refreshes. Validate each VDF only once per refresh.
pub fn inventory() -> (Entries, Entries) {
    let Some(root) = apps() else {
        return Default::default();
    };
    inventory_rows(live_folders(&root))
}
pub(crate) fn smoke_inventory(root: &Path) -> (Entries, Entries) {
    inventory_rows(folders(root, &[], None, crate::PRODUCT_NAME, str::to_owned))
}

fn inventory_rows(rows: Vec<Folder>) -> (Entries, Entries) {
    let mut destinations = Vec::with_capacity(rows.len());
    let mut files = vec![];
    for row in rows {
        for path in row.files {
            files.push((
                format!(
                    "{}   /   {}",
                    row.name,
                    path.file_name().unwrap().to_string_lossy()
                ),
                path,
            ));
        }
        destinations.push((row.name, row.path));
    }
    (destinations, files)
}
pub fn backup() -> Result<String, String> {
    backup_checked(HashMap::new())
}

pub(crate) fn backup_checked(required: HashMap<&Path, &str>) -> Result<String, String> {
    let base = crate::desktop::backup_dir();
    let root = apps().ok_or("Steam 账号不可用")?;
    let Some((dest, n)) = snapshot::manual(&root, &base, live_folders(&root), required)? else {
        return Ok("没有可备份的布局".into());
    };
    finish_snapshot(&root, &base, &dest, n, None)
}

/// Back up exactly the selected on-disk layout, never an editor draft.
pub(crate) fn backup_layout(path: &Path) -> Result<String, String> {
    let root = apps().ok_or("Steam 账号不可用")?;
    let base = crate::desktop::backup_dir();
    let folder = path.parent().ok_or("目录名无效")?;
    if folder.parent() != Some(root.as_path()) || shared::runtime(path) || !snapshot::safe_path(path) {
        return Err("Steam 账号或布局目录已改变".into());
    }
    let name = folder.file_name().and_then(|s| s.to_str()).ok_or("目录名无效")?;
    let profile = inspect_mapping(path)?;
    let row = Folder { rank: 0, name: name.to_owned(), path: folder.to_owned(), files: vec![path.to_owned()] };
    if apps().as_deref() != Some(&root) { return Err("Steam 账号或布局目录已改变".into()); }
    let required = HashMap::from([(path, profile.text.as_str())]);
    let (dest, n) = snapshot::manual(&root, &base, vec![row], required)?.ok_or("没有可备份的布局")?;
    finish_snapshot(&root, &base, &dest, n, Some(path))
}

fn finish_snapshot(root: &Path, base: &Path, dest: &Path, n: usize, only: Option<&Path>) -> Result<String, String> {
    use crate::motion_ms::profiles;
    let result = if let Some(layout) = only {
        profiles::backup_one_sidecar(&crate::root(), dest, layout)
    } else {
        profiles::backup_sidecars_to_snapshot(&crate::root(), dest)
    };
    result.map_err(|e| format!("已备份 VDF，但陀螺仪配置备份未完成 · {e}"))?;
    let account = root
        .parent()
        .and_then(|p| p.file_name()?.to_str())
        .ok_or("无法确认账号")?;
    let keep = crate::desktop::prefs()["Retention"]
        .as_i64()
        .unwrap_or(30)
        .clamp(1, 100) as i32;
    snapshot::retain(base, account, keep, snapshot::Category::Manual)
        .map_err(|e| format!("已创建快照，旧手动备份未能全部归档 · {e}"))?;
    Ok(format!("已备份 {n} 份布局 · {}", dest.display()))
}
#[test]
fn name() {
    let acf =
        "\u{feff}// \"name\" \"误匹配\"\nAppState { nested { name other } \"name\" \"测试 1\" }";
    assert_eq!(manifest_name(acf).as_deref(), Some("测试 1"));
}
// Replace URL tokens only. Walking backwards leaves every earlier byte span
// valid, including repeated keys, comments, the BOM and unrecognised fields.
fn retarget(text: &str, out: &Path, source_stem: &str) -> Result<String, String> {
    let game = out
        .parent()
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
        .ok_or("无效的游戏目录")?;
    let stem = out
        .file_stem()
        .and_then(|n| n.to_str())
        .ok_or("文件名无效")?;
    let autosave = format!("autosave://{}", out.to_str().ok_or("文件路径无效")?);
    fn visit(
        nodes: &[crate::vdf::Entry],
        result: &mut String,
        game: &str,
        stem: &str,
        source_stem: &str,
        autosave: &str,
    ) {
        for node in nodes.iter().rev() {
            let Some(value) = node.value.as_deref() else {
                visit(&node.children, result, game, stem, source_stem, autosave);
                continue;
            };
            let new_value = if value.starts_with("autosave://") {
                crate::vdf::quote(autosave)
            } else if let Some(rest) = value.strip_prefix("usercloud://") {
                let layout = rest.split_once('/').map_or("", |(_, name)| name);
                // Keep explicit cloud layout names. If the old URL used the
                // local file name, a numbered copy needs its own identifier.
                let name = if layout.is_empty() || layout.eq_ignore_ascii_case(source_stem) {
                    stem
                } else {
                    layout
                };
                crate::vdf::quote(&format!("usercloud://{game}/{name}"))
            } else {
                continue;
            };
            result.replace_range(node.span.clone(), &new_value);
        }
    }
    let mut result = text.to_owned();
    visit(
        &crate::vdf::read_all(text)?,
        &mut result,
        game,
        stem,
        source_stem,
        &autosave,
    );
    Ok(result)
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn MoveFileW(old: *const u16, new: *const u16) -> i32;
}

// Publish a fully written file without replacing a concurrent creation.
pub(crate) fn publish_absent(tmp:&Path,path:&Path)->std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let from = wide(tmp);
    let to = wide(path);
    if unsafe { MoveFileW(from.as_ptr(), to.as_ptr()) } != 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

fn publish_new(path: &Path, text: &str) -> Result<bool, String> {
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&tmp).map_err(|e| e.to_string())?;
    let result = (|| {
        let write = file
            .write_all(text.as_bytes())
            .and_then(|_| file.sync_all());
        drop(file);
        write.map_err(|e| e.to_string())?;
        if Editor::load(&tmp)?.profile.text != text {
            return Err("副本校验失败".into());
        }
        let Err(err) = publish_absent(&tmp,path) else { return Ok(true) };
        if err.kind() == std::io::ErrorKind::AlreadyExists {
            Ok(false)
        } else {
            Err(err.to_string())
        }
    })();
    if !matches!(result, Ok(true)) {
        let _ = fs::remove_file(tmp);
    }
    result
}

// A paste into an inactive game must not switch the running game's layout.
// Consume the newest choice only when that exact account and folder is opened.
thread_local! {
    static PASTED: std::cell::RefCell<HashMap<PathBuf, PathBuf>> = Default::default();
}

pub fn remember_paste(path: &Path) {
    if is_internal_layout(path) {
        return;
    }
    if let Some(dir) = path.parent() {
        PASTED.with_borrow_mut(|m| {
            m.insert(dir.to_owned(), path.to_owned());
        });
    }
}

pub fn take_paste(game: bool) -> Option<PathBuf> {
    let dir = target(game)?;
    PASTED
        .with_borrow_mut(|m| m.remove(&dir))
        .filter(|p| mapped(p).is_ok())
}

pub fn paste_layout(src: &Path, dest: &Path, mode: i32) -> Result<Editor, String> {
    let root = apps().ok_or("Steam 账号不可用")?;
    paste_one(&root, src, dest, mode, || apps().as_ref() == Some(&root))
}

pub fn paste_snapshot(snap: &Path, src: &Path, dest: &Path, mode: i32) -> Result<Editor, String> {
    let root = apps().ok_or("Steam 账号不可用")?;
    let base = crate::desktop::backup_dir();
    snapshot::paste(&root, &base, snap, src, dest, mode, || {
        apps().as_ref() == Some(&root) && crate::desktop::backup_dir() == base
    })
}

pub fn paste_to_snapshot(
    src_snap: Option<&Path>,
    src: &Path,
    dest_snap: &Path,
    dest_folder: &Path,
) -> Result<PathBuf, String> {
    let root = apps().ok_or("Steam 账号不可用")?;
    let base = crate::desktop::backup_dir();
    snapshot::paste_into(&root, &base, src_snap, src, dest_snap, dest_folder, || {
        apps().as_ref() == Some(&root) && crate::desktop::backup_dir() == base
    })
}

fn paste_one(
    root: &Path,
    src: &Path,
    dest: &Path,
    mode: i32,
    current: impl Fn() -> bool,
) -> Result<Editor, String> {
    let from = src.parent().ok_or("源目录无效")?;
    if from.parent() != Some(root)
        || dest.parent() != Some(root)
        || [root, from, src, dest].into_iter().any(is_link)
        || !current()
    {
        return Err("复制来源或目标已改变，请重新选择".into());
    }
    publish_copy(src, dest, mode, current)
}

fn publish_copy(
    src: &Path,
    dest: &Path,
    mode: i32,
    current: impl Fn() -> bool,
) -> Result<Editor, String> {
    let doc = mapped(src)?;
    let stem = src
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("文件名无效")?;
    // Existing Studio suffixes are part of a user's filename. Only a
    // collision with this exact VDF requires a numbered copy.
    for n in 1..=1000 {
        let name = if n == 1 {
            stem.to_owned()
        } else {
            format!("{stem} ({n})")
        };
        let selected = dest.join(format!("{name}.vdf"));
        if selected.try_exists().map_err(|e| e.to_string())? {
            continue;
        }
        if is_link(&selected) {
            return Err("不能向链接文件粘贴布局".into());
        }
        let text = retarget(&doc.base, &selected, stem)?;
        let created = output::create(dest, &name, &text, mode, current).map(|(doc, _)| doc)?;
        crate::motion_ms::copy_profile_sidecar(src, &selected);
        return Ok(created);
    }
    Err("目标目录中的副本过多".into())
}

#[test]
fn paste_creates_one_vdf_and_numbers_only_exact_filename_collisions() {
    let root = std::env::temp_dir().join(format!(
        "studio-paste-{}-{}",
        std::process::id(),
        crate::version()
    ));
    let src = root.join("100/训练__PS4.vdf");
    let template = include_str!("../examples/demo.vdf");
    fs::create_dir_all(src.parent().unwrap()).unwrap();
    fs::write(&src, template).unwrap();
    for dest in [root.join(STUDIO), root.join("730")] {
        fs::create_dir_all(&dest).unwrap();
        let old = dest.join("训练__Xbox.vdf");
        fs::write(&old, "keep").unwrap();
        fs::write(dest.join("训练.vdf"), "keep").unwrap();
        let mut copies = Vec::new();
        for mode in 0..3 {
            let doc = paste_one(&root, &src, &dest, mode, || true).unwrap();
            let name = if mode == 0 {
                "训练__PS4".to_owned()
            } else {
                format!("训练__PS4 ({})", mode + 1)
            };
            let path = dest.join(format!("{name}.vdf"));
            assert_eq!(doc.path.as_ref(), Some(&path));
            assert_eq!(children(&dest).len(), 3 + mode as usize);
            let kind = output::types(dest == root.join("730"))[mode as usize].1;
            let root = crate::vdf::read(&doc.base).unwrap();
            assert_eq!(root.text("controller_type"), kind);
            assert_eq!(root.text("title"), name);
            for (path, old) in &copies {
                assert_eq!(&fs::read_to_string(path).unwrap(), old);
            }
            copies.push((path, doc.base));
        }
        assert_eq!(fs::read_to_string(old).unwrap(), "keep");
        assert_eq!(fs::read_to_string(dest.join("训练.vdf")).unwrap(), "keep");
    }
    // Same-directory paste is also supported and numbers the copy cleanly.
    let same = paste_one(&root, &src, src.parent().unwrap(), 0, || true).unwrap();
    assert_eq!(
        same.path.as_deref(),
        Some(root.join("100/训练__PS4 (2).vdf").as_path())
    );
    assert_eq!(fs::read_to_string(src).unwrap(), template);
    fs::remove_dir_all(root).unwrap();
}

// Explicit layout selection can reuse an identical previously imported layout.
// A normal paste always makes a fresh copy.
fn copy_into(root: &Path, src: &Path, dest: &Path, reuse: bool) -> Result<(PathBuf, bool), String> {
    let from = src.parent().ok_or("源目录无效")?;
    if dest.parent() != Some(root)
        || from
            .to_string_lossy()
            .eq_ignore_ascii_case(&dest.to_string_lossy())
    {
        return Err("请选择其他游戏".into());
    }
    if is_link(root) || is_link(from) || is_link(dest) {
        return Err("不支持目录链接".into());
    }
    let doc = mapped(src)?;
    let stem = src
        .file_stem()
        .and_then(|n| n.to_str())
        .ok_or("文件名无效")?;
    fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    for n in 0..1000 {
        let path = if n == 0 {
            dest.join(src.file_name().ok_or("文件名无效")?)
        } else {
            dest.join(format!("{stem}_copy{n}.vdf"))
        };
        let text = retarget(&doc.profile.text, &path, stem)?;
        if !path.try_exists().map_err(|e| e.to_string())? && publish_new(&path, &text)? {
            return Ok((path, true));
        }
        if reuse && !is_link(&path) && fs::read_to_string(&path).ok().as_ref() == Some(&text) {
            return Ok((path, false));
        }
    }
    Err("目标目录中的副本过多".into())
}

pub fn target(game: bool) -> Option<PathBuf> {
    let dir = apps()?;
    if game {
        let id = game_lock()?;
        still_selected(id).then(|| dir.join(id.to_string()))
    } else {
        Some(dir.join(crate::shortcut::layout_folder()))
    }
}
pub fn is_current_layout(path: &Path, game: bool) -> bool {
    if is_internal_layout(path) {
        return false;
    }
    let Some(dir) = target(game) else {
        return false;
    };
    path.parent()
        .is_some_and(|p| p.as_os_str().eq_ignore_ascii_case(dir.as_os_str()))
        && path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("vdf"))
        && path.is_file()
        && !is_link(path)
        && !is_link(&dir)
        && dir.parent().is_some_and(|p| !is_link(p))
}
pub fn select_layout(src: &Path, game: bool, imported: bool) -> Result<(Editor, bool), String> {
    let dest = target(game).ok_or(if game {
        "请先启动需要映射的 Steam 游戏"
    } else {
        "请先登录 Steam"
    })?;
    select_into(src, &dest, imported)
}
fn select_into(src: &Path, dest: &Path, imported: bool) -> Result<(Editor, bool), String> {
    let root = dest.parent().ok_or("找不到配置目录")?;
    let from = src.parent().ok_or("源目录无效")?;
    if (!imported && from.parent() != Some(root)) || is_link(root) || is_link(from) {
        return Err("Steam 账号或布局目录已改变".into());
    }
    if from.as_os_str().eq_ignore_ascii_case(dest.as_os_str()) {
        return Ok((mapped(src)?, false));
    }
    let (path, created) = copy_into(root, src, dest, true)?;
    Ok((mapped(&path)?, created))
}

pub fn preferred(game: bool) -> Option<PathBuf> {
    preferred_in(&target(game)?, game)
}

/// Repair only a validated change on the active named document. The batch
/// transaction pins both observed files, stages a backup and checks link counts.
pub(crate) fn restore_delays(
    ed:&mut Editor, active:&Path, game:bool, recent_apply:bool, backups:&Path,
) -> Result<bool,String> {
    restore_delays_in(ed,active,recent_apply,backups,std::time::Instant::now(),|p|is_current_layout(p,game))
}
pub(crate) fn restore_delays_in(
    ed:&mut Editor, active:&Path, recent_apply:bool, backups:&Path, now:std::time::Instant,
    current:impl Fn(&Path)->bool,
) -> Result<bool,String> {
    let path=ed.path.as_deref().ok_or("缺少布局路径")?;
    if ed.sync_blocked || ed.profile.text!=ed.base || ed.saved!=ed.base || !current(path) || !current(active) {
        ed.delays.cancel();
        return Err("检测到草稿、冲突或目标切换，未恢复延迟".into());
    }
    let Some((text,peer))=ed.delays.prepared(path,&ed.base,active,recent_apply,now)? else {return Ok(false)};
    let profile=crate::profile::Profile::parse_selected(text.clone(),ed.profile.layer.as_deref())?;
    require_mapping(&profile)?;
    let mut files=vec![(path.to_owned(),Some(ed.base.clone()),text.clone())];
    if let Some((source,raw))=peer {
        if source.parent()!=path.parent() || source!=active || source==path {
            return Err("Steam 自动保存目标已变化".into());
        }
        files.push((source,Some(raw.clone()),raw));
    }
    if !current(path) || !current(active) {return Err("映射目标已切换，未恢复延迟".into());}
    let _lease=ed.delays.authorize(path)?;
    batch::commit(files,backups)?;
    if fs::read_to_string(path).ok().as_ref()!=Some(&text) {
        return Err("Steam 再次修改布局，已暂停恢复".into());
    }
    ed.profile=profile;
    ed.saved=text.clone();
    ed.base=text;
    ed.version=crate::version();
    ed.edited_at=None;
    ed.history.clear();
    ed.redo.clear();
    ed.delays.repaired(now);
    Ok(true)
}

pub fn adopt_autosave(
    ed: &mut Editor,
    autosave_path: &Path,
    mode: i32,
    game: bool,
    backups: &Path,
) -> Result<bool, String> {
    adopt_autosave_in(ed, autosave_path, mode, game, backups, |p| {
        is_current_layout(p, game)
    })
}

pub(crate) fn adopt_autosave_in(
    ed: &mut Editor,
    autosave_path: &Path,
    mode: i32,
    game: bool,
    backups: &Path,
    current: impl Fn(&Path) -> bool,
) -> Result<bool, String> {
    if is_internal_layout(autosave_path) || is_link(autosave_path) || !autosave_path.is_file() {
        return Err("无效的自动保存布局".into());
    }
    let raw = fs::read_to_string(autosave_path).map_err(|e| e.to_string())?;
    if game && blank_game_autosave(autosave_path, &raw) {
        return Ok(false);
    }
    let Some(cur_path) = ed.path.clone().filter(|p| current(p)) else {
        return Ok(false);
    };
    let kind = output::types(game)
        .get(mode as usize)
        .map(|entry| entry.1)
        .ok_or_else(|| "未知手柄类型".to_string())?;
    if cur_path
        .as_os_str()
        .eq_ignore_ascii_case(autosave_path.as_os_str())
    {
        if ed.sync_blocked || ed.profile.text != ed.base || ed.saved != ed.base {
            return Err("已有草稿或冲突，未导入自动保存布局".into());
        }
        if raw == ed.base {return Ok(false);}
        // Like the regular disk poll, adopt this same-file revision as read.
        // A read must not overwrite an external change of controller type.
        let next = crate::profile::Profile::parse(raw.clone())?.keep_external_layer(&ed.profile);
        require_mapping(&next)?;
        if !current(&cur_path) || fs::read_to_string(&cur_path).map_err(|e|e.to_string())?!=raw {
            return Err("自动保存布局已再次变化，请稍后重试".into());
        }
        let mut guard=ed.delays.reload(&cur_path);
        guard.carry_from(&ed.delays,ed.version,&ed.base,&raw);
        ed.delays=guard;
        ed.profile=next;
        ed.saved=raw.clone();
        ed.base=raw;
        ed.history.clear();
        ed.redo.clear();
        ed.edited_at=None;
        ed.version=crate::version();
        return Ok(true);
    }
    // A signature change may be an old autosave becoming visible again.
    // Import only into a clean document, and pin the destination bytes at commit.
    if ed.profile.text != ed.base || !crate::steam::is_newer_than(autosave_path, &cur_path) {
        return Ok(false);
    }
    let rendered = output::render(&raw, &cur_path, kind)?;
    if rendered == ed.base {
        return Ok(false);
    }
    let next = crate::profile::Profile::parse(rendered.clone())?.keep_external_layer(&ed.profile);
    require_mapping(&next)?;
    if !current(&cur_path)
        || !crate::steam::is_newer_than(autosave_path, &cur_path)
        || fs::read_to_string(autosave_path).map_err(|e| e.to_string())? != raw
    {
        return Ok(false);
    }
    let mut changes = vec![(cur_path.clone(), Some(ed.base.clone()), rendered.clone())];
    if autosave_path.parent() == cur_path.parent() {
        // Steam can update an autosave again while we stage the named copy.
        // A no-op source job pins and verifies it without rewriting or backing it up.
        changes.push((autosave_path.to_owned(), Some(raw.clone()), raw));
    }
    let observed=if ed.delays.has_rules() && autosave_path.parent()==cur_path.parent() {changes.get(1).map(|c|c.2.clone())} else {None};
    batch::commit(changes, backups)?;
    if let Some(peer)=observed {
        ed.delays.observed(ed.version,&ed.base,&rendered,Some((autosave_path,&peer)));
    } else {ed.delays.cancel();}
    ed.profile = next;
    ed.base = rendered.clone();
    ed.saved = rendered;
    // These are snapshots of a different external revision, not a local save.
    ed.history.clear();
    ed.redo.clear();
    ed.edited_at = None;
    ed.version = crate::version();
    Ok(true)
}
fn preferred_in(dir: &Path, game: bool) -> Option<PathBuf> {
    if game && let Some(path) = shared::preferred(dir) { return Some(path); }
    // On Windows DirEntry has the modification time from directory enumeration.
    // Walk newest first, falling through only when the candidate isn't a layout.
    let mut files: Vec<_> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if shared::runtime(&path) || is_internal_layout(&path) || !path.extension()?.eq_ignore_ascii_case("vdf") {
                return None;
            }
            let meta = entry.metadata().ok()?;
            (meta.is_file() && meta.file_attributes() & 0x400 == 0)
                .then(|| (meta.modified().ok(), path))
        })
        .collect();
    files.sort_by_key(|(time, _)| *time);
    files
        .into_iter()
        .rev()
        .map(|(_, path)| path)
        .find(|path| read_mapping(path).is_ok_and(|doc| {
            !game || !blank_game_autosave(path, &doc.text)
        }))
}
pub fn template(mode: i32) -> Result<Editor, String> {
    template_for(mode, false)
}
pub fn template_for(mode: i32, game: bool) -> Result<Editor, String> {
    let kind = match mode {
        1 => output::types(game)[1].1,
        2 => "controller_switch_pro",
        _ => "controller_xbox360",
    };
    let dir = steam()
        .ok_or("未检测到 Steam")?
        .join("controller_base/templates");
    let path = dir.join(format!("{kind}_gamepad_joystick.vdf"));
    let mut doc = Editor::read_original(&path)?;
    if mode == 1 && doc.profile.controller != kind {
        let text = output::typed(&doc.base, kind)?;
        doc.profile = crate::profile::Profile::parse(text.clone())?;
        doc.saved = text.clone();
        doc.base = text;
    }
    doc.file = format!("{kind}.vdf");
    doc.origin = crate::Origin::Template;
    doc.path = None;
    Ok(doc)
}
pub struct RestorePlan {
    source: crate::profile::Profile,
    original: Option<Editor>,
    gyro: Option<crate::motion_ms::profiles::VdfMsProfile>,
}
pub(crate) fn backup_before_restore(plans: &[(PathBuf, RestorePlan)]) -> Result<String, String> {
    let originals = plans.iter().filter_map(|(path, plan)|
        plan.original.as_ref().map(|editor| (path.as_path(), editor.base.as_str()))).collect();
    backup_checked(originals)
}

pub fn stage_restore(
    snap: &Path,
    files: &[PathBuf],
    dest: &Path,
) -> Result<Vec<(PathBuf, RestorePlan)>, String> {
    if !snapshot::safe_path(dest) || !snapshot::safe_path(snap) {
        return Err("快照或还原目录包含链接或无效路径".into());
    }
    let mut plans = Vec::new();
    for f in files {
        let group = f.parent().ok_or("无效快照路径")?;
        if group.parent() != Some(snap)
            || is_link(f)
            || is_link(group)
            || is_link(snap)
            || !f.extension().is_some_and(|s| s.eq_ignore_ascii_case("vdf"))
        {
            return Err("无效快照文件".into());
        }
        let folder =
            dest.join(snapshot::folder_id(snap, f).ok_or("快照中缺少有效的游戏目录对应关系")?);
        let target = folder.join(f.file_name().ok_or("文件名无效")?);
        if is_link(&folder) || is_link(&target) || is_link(dest) {
            return Err("不支持还原到链接目录".into());
        }
        let original = if target.exists() {
            // Building a confirmation must be read-only even with MS enabled.
            Some(Editor::read_original(&target)?)
        } else {
            None
        };
        let gyro = crate::motion_ms::profiles::snapshot_sidecar(snap, &target)
            .map_err(|e| format!("无法读取备份中的陀螺仪配置，未恢复布局 · {e}"))?;
        plans.push((
            target,
            RestorePlan {
                source: read_mapping(f)?,
                original,
                gyro,
            },
        ));
    }
    Ok(plans)
}
pub fn restore_file(path: &Path, plan: RestorePlan, backups: &Path) -> Result<(), String> {
    restore_to(&crate::root(), path, plan, backups)
}

fn restore_to(root: &Path, path: &Path, plan: RestorePlan, backups: &Path) -> Result<(), String> {
    if !snapshot::safe_path(path) {
        return Err("还原路径已改变或指向链接".into());
    }
    if let Some(mut ed) = plan.original {
        ed.profile = plan.source;
        if matches!(ed.sync(true, backups)?, crate::sync::Change::Read) {
            return Err("原布局发生变化，已暂停还原".into());
        }
    } else {
        let folder = path.parent().ok_or("目录名无效")?;
        fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let mut file = fs::File::create_new(path).map_err(|e| e.to_string())?;
        file.write_all(plan.source.text.as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|e| e.to_string())?;
        if fs::read_to_string(path).ok().as_ref() != Some(&plan.source.text) {
            return Err("还原后校验失败".into());
        }
    }
    if let Some(profile) = plan.gyro {
        use crate::motion_ms::profiles::{save_sidecar_at, vdf_profile_key};
        save_sidecar_at(root, &vdf_profile_key(path), &profile)
            .map_err(|e| format!("布局已写入，但陀螺仪设置恢复失败 · {e}"))?;
    }
    Ok(())
}
#[test]
fn snapshot_rotation() {
    let base = std::env::temp_dir().join(format!("studio-restore-test-{}", std::process::id()));
    fs::create_dir(&base).unwrap();
    let snap = base.join("snapshot");
    let file = snap.join("20").join("布局.vdf");
    let dest = base.join("steam");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let data = include_str!("../examples/demo.vdf");
    fs::write(&file, data).unwrap();
    let meta =
        serde_json::json!({"source":crate::PRODUCT_NAME,"format":1,"files":1,"account":"100"});
    fs::write(snap.join("meta.json"), meta.to_string()).unwrap();
    use crate::motion_ms::profiles::{self, VdfMsProfile};
    let app = base.join("app");
    let key = profiles::vdf_profile_key(&dest.join("20/布局.vdf"));
    let mut saved = VdfMsProfile::default();
    saved.default.sensitivity = 2.75;
    profiles::save_sidecar_at(&app, &key, &saved).unwrap();
    profiles::save_sidecar_at(&app, "unrelated", &VdfMsProfile::default()).unwrap();
    assert_eq!(profiles::backup_one_sidecar(&app, &snap, &file).unwrap(), 1);
    let json = snap.join("ms_profiles").join(format!("{key}.json"));
    assert!(json.is_file());
    assert!(!snap.join("ms_profiles/unrelated.json").exists());
    profiles::save_sidecar_at(&app, &key, &VdfMsProfile::default()).unwrap();
    let original_config = fs::read(&json).unwrap();
    fs::write(&json, "broken").unwrap();
    assert!(stage_restore(&snap, std::slice::from_ref(&file), &dest).is_err());
    assert!(!dest.exists());
    fs::write(&json, original_config).unwrap();
    let mut plan = stage_restore(&snap, std::slice::from_ref(&file), &dest).unwrap();
    assert!(stage_restore(&dest, std::slice::from_ref(&file), &dest).is_err());
    let (out, p) = plan.pop().unwrap();
    fs::rename(&snap, base.join("archive")).unwrap();
    restore_to(&app, &out, p, &base).unwrap();
    let restored = profiles::load_sidecar_at(&app, &key).unwrap();
    assert!((restored.default.sensitivity - 2.75).abs() < 0.0001);
    assert_eq!(fs::read_to_string(&out).unwrap(), data);
    fs::remove_file(base.join("archive/ms_profiles").join(format!("{key}.json"))).unwrap();
    fs::remove_dir(base.join("archive/ms_profiles")).unwrap();
    for name in [&key, "unrelated"] {
        fs::remove_file(profiles::sidecar_path_for(&app, name)).unwrap();
    }
    fs::remove_dir(profiles::profiles_dir(&app)).unwrap();
    fs::remove_dir(app.join("Data")).unwrap();
    fs::remove_dir(app).unwrap();
    fs::remove_file(&out).unwrap();
    fs::remove_dir(dest.join("20")).unwrap();
    fs::remove_dir(dest).unwrap();
    let dir = base.join("archive/20");
    fs::remove_file(dir.join("布局.vdf")).unwrap();
    fs::remove_dir(dir).unwrap();
    fs::remove_file(base.join("archive/meta.json")).unwrap();
    fs::remove_dir(base.join("archive")).unwrap();
    fs::remove_dir(base).unwrap()
}

#[test]
fn cross_game_copy_preserves_bytes_and_retargets_each_copy() {
    let root = std::env::temp_dir().join(format!("studio-copy-test-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let from = root.join("100");
    let dest = root.join(STUDIO);
    fs::create_dir(&from).unwrap();
    fs::create_dir(&dest).unwrap();
    let src = from.join("中文.vdf");
    let first = dest.join("中文.vdf");
    let second = dest.join("中文_copy1.vdf");
    let copy = dest.join("中文_copy2.vdf");
    let original = format!(
        "\u{feff}// \"usercloud://100/中文\"\r\n{}",
        include_str!("../examples/demo.vdf")
            .replacen(
                "\"version\"",
                r#""id" "usercloud://100/中文"
               "id" "usercloud://100"
               "details" { "url" "autosave://old.vdf" "url" "usercloud://100/存档/另一项" }
               "untouched" "comment autosave://old.vdf"
               "unknown" "one" "unknown" "two"
               "version""#,
                1,
            )
            .replace("\r\n", "\n")
            .replace('\n', "\r\n")
    );
    fs::write(&src, &original).unwrap();
    fs::write(&first, "保留原文件").unwrap();
    fs::write(&second, "保留已有副本").unwrap();
    assert!(copy_into(&root, &src, &from, false).is_err());
    assert!(copy_into(&root, &src, &dest.join("nested"), false).is_err());
    copy_into(&root, &src, &dest, false).unwrap();
    let expected = original
        .replace(
            r#""id" "usercloud://100/中文""#,
            r#""id" "usercloud://steaminput studio/中文_copy2""#,
        )
        .replace(
            r#""id" "usercloud://100""#,
            r#""id" "usercloud://steaminput studio/中文_copy2""#,
        )
        .replace(
            "usercloud://100/存档/另一项",
            "usercloud://steaminput studio/存档/另一项",
        )
        .replace(
            r#""autosave://old.vdf""#,
            &crate::vdf::quote(&format!("autosave://{}", copy.display())),
        );
    assert_eq!(fs::read_to_string(&copy).unwrap(), expected);
    assert_eq!(fs::read_to_string(&src).unwrap(), original);
    assert!(!publish_new(&first, &original).unwrap());
    assert_eq!(fs::read_to_string(&first).unwrap(), "保留原文件");
    assert_eq!(fs::read_to_string(&second).unwrap(), "保留已有副本");
    for path in [src, first, second, copy] {
        fs::remove_file(path).unwrap();
    }
    fs::remove_dir(from).unwrap();
    fs::remove_dir(dest).unwrap();
    fs::remove_dir(root).unwrap();
}

#[test]
fn preferred_skips_newer_invalid_files() {
    use std::time::{Duration, SystemTime};
    let dir = std::env::temp_dir().join(format!(
        "studio-preferred-{}-{}",
        std::process::id(),
        crate::version()
    ));
    fs::create_dir(&dir).unwrap();
    let data = include_str!("../templates/gamepad.vdf");
    let now = SystemTime::now();
    for (age, name, text) in [
        (60, "old.vdf", data),
        (30, "best.VDF", data),
        (25, "_STUDIO_PHYSICAL.VDF", data),
        (24, "_studio_physical_1798161248_3.vdf", data),
        (23, "_studio_virtual_1798161248_3.vdf", data),
        (20, "empty.vdf", ""),
        (10, "broken.vdf", "controller_mappings {"),
        (0, "new.txt", data),
    ] {
        let mut file = fs::File::create_new(dir.join(name)).unwrap();
        file.write_all(text.as_bytes()).unwrap();
        file.set_modified(now - Duration::from_secs(age)).unwrap();
    }
    assert_eq!(preferred_in(&dir, true), Some(dir.join("best.VDF")));
    fs::remove_file(dir.join("best.VDF")).unwrap();
    assert_eq!(preferred_in(&dir, true), Some(dir.join("old.vdf")));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn catalog_keeps_analog_layouts_and_disambiguates_games() {
    let root = std::env::temp_dir().join(format!("studio-folders-test-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let empty = "controller_mappings { preset { id 0 name Default group_source_bindings { } } }";
    let analog = r#"controller_mappings {
        group { id 0 mode joystick_move }
        preset { id 0 name Default group_source_bindings { 0 "joystick active" } }
    }"#;
    for (id, data) in [("10", ""), ("11", empty), ("12", analog), ("工具", analog)] {
        let dir = root.join(id);
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("layout.VDF"), data).unwrap();
    }
    let rows = folders(&root, &[20], None, STUDIO, |_| "同名".into());
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].path, root.join(STUDIO));
    assert_eq!(rows[1].path, root.join("20"));
    assert!(rows[0].files.is_empty() && rows[1].files.is_empty());
    assert_ne!(rows[2].name, rows[3].name);
    assert_eq!(rows[2].files.len() + rows[3].files.len(), 2);
    let (dest, files) = inventory_rows(rows);
    assert_eq!((dest.len(), files.len()), (4, 2));
    for ((folder, dir), (label, path)) in dest[2..].iter().zip(files) {
        assert_eq!(label, format!("{folder}   /   layout.VDF"));
        assert_eq!(path, dir.join("layout.VDF"));
    }
    let games = folders(&root, &[20, 11], None, STUDIO, |id| id.to_owned());
    assert_eq!(
        games.iter().map(|r| r.rank).collect::<Vec<_>>(),
        [0, 1, 1, 2, 2]
    );
    assert!(games[1..3].iter().all(|r| r.files.is_empty()));
    assert!(
        paste_one(
            &root,
            &root.join("11/layout.VDF"),
            &root.join("20"),
            0,
            || true
        )
        .is_err()
    );
    assert!(!root.join("20").exists());
    assert!(game_id(0).is_none() && game_id(241100).is_none() && game_id(u32::MAX).is_none());
    for id in ["10", "11", "12", "工具"] {
        let dir = root.join(id);
        fs::remove_file(dir.join("layout.VDF")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    fs::remove_dir(root).unwrap();
}

#[test]
fn adopt_autosave_merges_steam_edits_into_named_layout_idempotently() {
    let root = std::env::temp_dir().join(format!(
        "studio-adopt-autosave-{}-{}",
        std::process::id(),
        crate::version()
    ));
    let dir = root.join("sisr studio");
    let backups = root.join("backups");
    fs::create_dir_all(&dir).unwrap();
    let template = include_str!("../examples/demo.vdf");
    let user_path = dir.join("三角洲标准123_0 - 副本.vdf");
    let initial = output::render(template, &user_path, "controller_ps4").unwrap();
    fs::write(&user_path, &initial).unwrap();
    let mut ed = Editor::load(&user_path).unwrap();

    ed.remember_revision("earlier document".into());
    ed.redo.push(crate::Revision{text:"stale redo".into(),rules:Default::default()});
    // Simulate Steam saving an autosave edit on either idx 1 (020bf619a500.vdf) or idx 0 (c1ea054cd4a1.vdf)
    let autosave = dir.join("020bf619a500.vdf");
    let edited_by_steam = initial
        .replace(
            "\"url\"\t\t\"usercloud://sisr studio/三角洲标准123_0 - 副本\"",
            "\"url\"\t\t\"autosave://c:/steam/sisr studio/020bf619a500.vdf\"",
        )
        .replacen("button_a", "key_press SPACE", 1);
    fs::write(&autosave, &edited_by_steam).unwrap();
    let t = user_path.metadata().unwrap().modified().unwrap();
    let stamp = |time| {
        fs::File::options()
            .write(true)
            .open(&autosave)
            .unwrap()
            .set_modified(time)
            .unwrap()
    };
    for time in [t - std::time::Duration::from_secs(1), t] {
        stamp(time);
        assert!(!adopt_autosave_in(&mut ed, &autosave, 1, false, &backups, |_| true).unwrap());
        assert_eq!(fs::read_to_string(&user_path).unwrap(), initial);
    }
    stamp(t + std::time::Duration::from_millis(10));

    let alias = dir.join("shared-autosave.vdf");
    fs::hard_link(&autosave, &alias).unwrap();
    assert!(adopt_autosave_in(&mut ed, &autosave, 1, false, &backups, |_| true).is_err());
    assert_eq!(ed.base, initial);
    assert_eq!(fs::read_to_string(&user_path).unwrap(), initial);
    assert!(!backups.exists());
    assert_eq!((ed.history.len(), ed.redo.len()), (1, 1));
    fs::remove_file(alias).unwrap();

    assert!(adopt_autosave_in(&mut ed, &autosave, 1, false, &backups, |_| true).unwrap());
    assert!(ed.history.is_empty() && ed.redo.is_empty());
    assert_eq!(fs::read_to_string(&autosave).unwrap(), edited_by_steam);
    let batch = fs::read_dir(&backups).unwrap().next().unwrap().unwrap().path();
    assert!(!batch.join(autosave.file_name().unwrap()).exists());
    assert_eq!(fs::read_to_string(batch.join(user_path.file_name().unwrap())).unwrap(), initial);
    assert_eq!(ed.path.as_ref(), Some(&user_path));
    assert_eq!(ed.base, ed.profile.text);
    assert_eq!(fs::read_to_string(&user_path).unwrap(), ed.base);
    let parsed = crate::vdf::read(&ed.base).unwrap();
    assert_eq!(parsed.text("title"), "三角洲标准123_0 - 副本");
    assert_eq!(
        parsed.text("url"),
        "usercloud://sisr studio/三角洲标准123_0 - 副本"
    );
    assert!(ed.base.contains("key_press SPACE"));

    // Repeat call with unchanged autosave bytes must be a no-op (no ping-pong).
    let ver = ed.version;
    assert!(!adopt_autosave_in(&mut ed, &autosave, 1, false, &backups, |_| true).unwrap());
    assert_eq!(ed.version, ver);
    fs::remove_dir_all(root).unwrap();
}

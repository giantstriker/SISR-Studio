pub mod removal;
pub mod startup;
mod batch;
mod family_name;
pub use family_name::visible_for_mode;
pub use output::archive_confirmed;
pub use output::save_family;
mod output;
pub use output::for_output;
mod named;
mod running;
pub mod snapshot;
use crate::Editor;
pub use named::create_named;
pub(crate) use running::still_selected;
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
fn number(sub: &str, key: &str) -> u32 {
    reg(HKCU, &format!("Software\\Valve\\Steam{sub}"), key, 16)
        .filter(|v| v.len() == 2)
        .map_or(0, |v| v[0] as u32 | ((v[1] as u32) << 16))
}
pub fn active() -> u32 {
    number("", "RunningAppID")
}
// Steam 内部应用和非 Steam 快捷方式不应成为游戏模式的写入目标。
fn game_id(id: u32) -> Option<String> {
    match id {
        0 | 769 | 241100 | 250820 | 413080 | 413090 | 443510 | 588460 | 0x80000000..=u32::MAX => {
            None
        }
        _ => Some(id.to_string()),
    }
}
pub fn steam() -> Option<PathBuf> {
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
fn mapped(path: &Path) -> Result<Editor, String> {
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("vdf"))
        || !path.is_file()
        || is_link(path)
    {
        return Err("无效的映射文件".into());
    }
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
            .filter(|p| mapped(p).is_ok())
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
    let base = crate::desktop::backup_dir();
    let root = apps().ok_or("Steam 账号不可用")?;
    let files: Vec<_> = live_folders(&root)
        .into_iter()
        .flat_map(|row| row.files)
        .collect();
    if files.is_empty() {
        return Ok("没有可备份的布局".into());
    }
    let (dest, created_ms) = snapshot::reserve(&base)?;
    let mut n = 0;
    for file in files {
        let doc = mapped(&file)?;
        let dir = dest.join(file.parent().unwrap().file_name().unwrap());
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let target = dir.join(file.file_name().unwrap());
        fs::File::create_new(&target)
            .and_then(|mut f| f.write_all(doc.profile.text.as_bytes()))
            .map_err(|e| e.to_string())?;
        if fs::read_to_string(target).ok().as_ref() != Some(&doc.profile.text) {
            return Err("校验备份失败".into());
        }
        n += 1;
    }
    let account = root
        .parent()
        .and_then(|p| p.file_name()?.to_str())
        .ok_or("无法确认账号")?;
    let meta = serde_json::json!({"format":1,"files":n,"source":crate::PRODUCT_NAME,"account":account,"created_ms":created_ms});
    snapshot::write_new(&dest.join("meta.json"), &meta.to_string())?;
    let keep = crate::desktop::prefs()["Retention"]
        .as_i64()
        .unwrap_or(30)
        .clamp(1, 100) as i32;
    snapshot::retain(&base, account, keep, snapshot::Category::Manual)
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

// Publish a fully written, verified file. In contrast to fs::rename,
// MoveFileW never overwrites an existing layout, even if Steam races us.
fn publish_new(path: &Path, text: &str) -> Result<bool, String> {
    use std::os::windows::ffi::OsStrExt;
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
        let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
        let from = wide(&tmp);
        let to = wide(path);
        if unsafe { MoveFileW(from.as_ptr(), to.as_ptr()) } != 0 {
            return Ok(true);
        }
        let err = std::io::Error::last_os_error();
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
    if let Some(dir) = path.parent() {
        PASTED.with_borrow_mut(|m| { m.insert(dir.to_owned(), path.to_owned()); });
    }
}

pub fn take_paste(game: bool) -> Option<PathBuf> {
    let dir = target(game)?;
    PASTED.with_borrow_mut(|m| m.remove(&dir)).filter(|p| mapped(p).is_ok())
}

pub fn paste_layout(src: &Path, dest: &Path, mode: i32) -> Result<Editor, String> {
    let root = apps().ok_or("Steam 账号不可用")?;
    paste_family(&root, src, dest, mode, || apps().as_ref() == Some(&root))
}

fn paste_family(root: &Path, src: &Path, dest: &Path, mode: i32, current: impl Fn() -> bool) -> Result<Editor, String> {
    let from = src.parent().ok_or("源目录无效")?;
    if from.parent() != Some(root) || dest.parent() != Some(root)
        || from.as_os_str().eq_ignore_ascii_case(dest.as_os_str())
        || [root, from, src, dest].into_iter().any(is_link) || !current() {
        return Err("复制来源或目标已改变，请重新选择".into());
    }
    let doc = mapped(src)?;
    let stem = src.file_stem().and_then(|s| s.to_str()).ok_or("文件名无效")?;
    let base = family_name::base(stem);
    for n in 1..=1000 {
        let name = if n == 1 { base.to_owned() } else { format!("{base} ({n})") };
        let mut paths = vec![dest.join(format!("{name}.vdf")), dest.join(format!("{name}__PS4.vdf"))];
        for i in 0..3 { paths.push(output::path_for(dest, &name, i)?); }
        if paths.iter().any(|p| p.try_exists().unwrap_or(true)) { continue; }
        let selected = output::path_for(dest, &name, mode)?;
        let text = retarget(&doc.base, &selected, stem)?;
        return output::create(dest, &name, &text, mode, current).map(|(doc, _)| doc);
    }
    Err("目标目录中的副本过多".into())
}

#[test]
fn paste_allocates_a_complete_fresh_family_for_studio_and_games() {
    let root = std::env::temp_dir().join(format!("studio-paste-{}", std::process::id()));
    let src = root.join("100/训练__PS4.vdf");
    for dest in [root.join(STUDIO), root.join("730")] {
    fs::create_dir_all(src.parent().unwrap()).unwrap();
    fs::create_dir_all(&dest).unwrap();
    fs::write(&src, include_str!("../examples/demo.vdf")).unwrap();
    let old = dest.join("训练__Xbox.vdf");
    fs::write(&old, "keep").unwrap();
    fs::write(dest.join("训练 (2).vdf"), "keep").unwrap();
    for mode in 0..3 {
        let doc = paste_family(&root, &src, &dest, mode, || true).unwrap();
        let base = format!("训练 ({})", mode + 3);
        assert_eq!(doc.path.unwrap(), output::path_for(&dest, &base, mode).unwrap());
        for (i, (_, kind)) in output::types(dest == root.join("730")).iter().enumerate() {
            let path = output::path_for(&dest, &base, i as i32).unwrap();
            let file = mapped(&path).unwrap();
            assert_eq!(crate::vdf::read(&file.base).unwrap().text("controller_type"), *kind);
        }
    }
    assert_eq!(fs::read_to_string(old).unwrap(), "keep");
    }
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
    preferred_in(&target(game)?)
}
fn preferred_in(dir: &Path) -> Option<PathBuf> {
    // On Windows DirEntry has the modification time from directory enumeration.
    // Walk newest first, falling through only when the candidate isn't a layout.
    let mut files: Vec<_> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.extension()?.eq_ignore_ascii_case("vdf") {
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
        .find(|path| mapped(path).is_ok())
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
    let mut doc = Editor::load(&path)?;
    if mode == 1 && doc.profile.controller != kind {
        let text = output::typed(&doc.base, kind)?;
        doc.profile = crate::profile::Profile::parse(text.clone())?;
        doc.saved = text.clone();
        doc.base = text;
    }
    doc.file = format!("{kind}.vdf");
    doc.path = None;
    Ok(doc)
}
pub struct RestorePlan {
    source: crate::profile::Profile,
    original: Option<Editor>,
}
pub fn stage_restore(
    snap: &Path,
    files: &[PathBuf],
    dest: &Path,
) -> Result<Vec<(PathBuf, RestorePlan)>, String> {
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
        let folder = dest.join(group.file_name().ok_or("目录名无效")?);
        let target = folder.join(f.file_name().ok_or("文件名无效")?);
        if is_link(&folder) || is_link(&target) || is_link(dest) {
            return Err("不支持还原到链接目录".into());
        }
        let original = if target.exists() {
            Some(Editor::load(&target)?)
        } else {
            None
        };
        plans.push((
            target,
            RestorePlan {
                source: Editor::load(f)?.profile,
                original,
            },
        ));
    }
    Ok(plans)
}
pub fn restore_file(path: &Path, plan: RestorePlan, backups: &Path) -> Result<(), String> {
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
    let mut plan = stage_restore(&snap, std::slice::from_ref(&file), &dest).unwrap();
    assert!(stage_restore(&dest, std::slice::from_ref(&file), &dest).is_err());
    let (out, p) = plan.pop().unwrap();
    fs::rename(&snap, base.join("archive")).unwrap();
    restore_file(&out, p, &base).unwrap();
    assert_eq!(fs::read_to_string(&out).unwrap(), data);
    fs::remove_file(&out).unwrap();
    fs::remove_dir(dest.join("20")).unwrap();
    fs::remove_dir(dest).unwrap();
    let dir = base.join("archive/20");
    fs::remove_file(dir.join("布局.vdf")).unwrap();
    fs::remove_dir(dir).unwrap();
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
        (20, "empty.vdf", ""),
        (10, "broken.vdf", "controller_mappings {"),
        (0, "new.txt", data),
    ] {
        let mut file = fs::File::create_new(dir.join(name)).unwrap();
        file.write_all(text.as_bytes()).unwrap();
        file.set_modified(now - Duration::from_secs(age)).unwrap();
    }
    assert_eq!(preferred_in(&dir), Some(dir.join("best.VDF")));
    fs::remove_file(dir.join("best.VDF")).unwrap();
    assert_eq!(preferred_in(&dir), Some(dir.join("old.vdf")));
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
    assert!(paste_family(&root, &root.join("11/layout.VDF"), &root.join("20"), 0, || true).is_err());
    assert!(!root.join("20").exists());
    assert!(game_id(0).is_none() && game_id(241100).is_none() && game_id(u32::MAX).is_none());
    for id in ["10", "11", "12", "工具"] {
        let dir = root.join(id);
        fs::remove_file(dir.join("layout.VDF")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    fs::remove_dir(root).unwrap();
}

use crate::Editor;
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
    if id.eq_ignore_ascii_case("steaminput studio") {
        return "SteamInput Studio".into();
    }
    if id.parse::<u32>().is_ok() {
        for path in roots {
            if let Some(n) =
                fs::read_to_string(path.join(format!("steamapps/appmanifest_{id}.acf")))
                    .ok()
                    .and_then(|s| manifest_name(&s))
            {
                return n;
            }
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
    // The simple editor has no button rows for some stick/gyro-only layouts.
    if doc.profile.sets.iter().all(|s| s.rows.is_empty()) {
        let root = crate::vdf::read(&doc.profile.text)?;
        if !root.all("group").any(|g| !g.children.is_empty())
            && !root.all("preset").any(|p| {
                p.all("group_source_bindings")
                    .any(|b| !b.children.is_empty())
            })
        {
            return Err("没有可用的映射".into());
        }
    }
    Ok(doc)
}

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
    game: Option<String>,
    studio_id: Option<String>,
    resolve: impl Fn(&str) -> String,
) -> Vec<Folder> {
    let mut ids: Vec<_> = children(root)
        .into_iter()
        .filter(|p| p.is_dir())
        .filter_map(|p| p.file_name()?.to_str().map(str::to_owned))
        .collect();
    if !ids
        .iter()
        .any(|id| id.eq_ignore_ascii_case(STUDIO) || Some(id) == studio_id.as_ref())
    {
        ids.push(STUDIO.into());
    }
    if let Some(id) = &game {
        if !ids.contains(id) {
            ids.push(id.clone());
        }
    }
    let mut rows = vec![];
    let mut counts = HashMap::new();
    for id in ids {
        let studio = id.eq_ignore_ascii_case(STUDIO) || Some(&id) == studio_id.as_ref();
        let running = Some(&id) == game.as_ref();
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
            "SteamInput Studio".into()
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
    folders(
        root,
        game_id(active()),
        crate::shortcut::id().map(|i| i.to_string()),
        |id| title_in(id, &libraries),
    )
}
pub fn scan() -> Vec<(String, PathBuf)> {
    let Some(root) = apps() else { return vec![] };
    let mut files = vec![];
    for row in live_folders(&root) {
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
    }
    files
}
pub fn backup() -> Result<String, String> {
    let dest = crate::desktop::backup_dir().join(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
            .to_string(),
    );
    let root = apps().ok_or("Steam 账号不可用")?;
    let mut n = 0;
    for file in live_folders(&root).into_iter().flat_map(|row| row.files) {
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
    Ok(if n == 0 {
        "没有可备份的布局".into()
    } else {
        let meta = serde_json::json!({"format":1,"files":n,"source":"SteamInputStudio-Rust","account":root.parent().and_then(|p|p.file_name()?.to_str())});
        fs::write(dest.join("meta.json"), meta.to_string()).map_err(|e| e.to_string())?;
        let base = dest.parent().ok_or("备份路径错误")?;
        let keep = crate::desktop::prefs()["Retention"]
            .as_u64()
            .unwrap_or(30)
            .clamp(1, 100) as usize;
        let mut dirs = children(base)
            .into_iter()
            .filter(|p| {
                p.is_dir()
                    && p.file_name()
                        .is_some_and(|v| v.to_string_lossy().parse::<u128>().is_ok())
                    && fs::read_to_string(p.join("meta.json"))
                        .ok()
                        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                        .is_some_and(|m| {
                            m["source"] == "SteamInputStudio-Rust"
                                && m["account"] == meta["account"]
                        })
            })
            .collect::<Vec<_>>();
        dirs.sort();
        for p in dirs.into_iter().rev().skip(keep) {
            let archive = base.join("Archive");
            let out = archive.join(p.file_name().unwrap());
            if !out.exists() {
                fs::create_dir_all(&archive)
                    .and_then(|_| fs::rename(&p, out))
                    .map_err(|e| e.to_string())?;
            }
        }
        format!("已备份 {n} 份布局 · {}", dest.display())
    })
}
#[test]
fn name() {
    let acf =
        "\u{feff}// \"name\" \"误匹配\"\nAppState { nested { name other } \"name\" \"测试 1\" }";
    assert_eq!(manifest_name(acf).as_deref(), Some("测试 1"));
}
pub fn destinations() -> Vec<(String, PathBuf)> {
    let Some(root) = apps() else { return vec![] };
    live_folders(&root)
        .into_iter()
        .map(|row| (row.name, row.path))
        .collect()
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

pub fn duplicate(src: &Path, dest: &Path) -> Result<String, String> {
    let root = apps().ok_or("Steam 账号不可用")?;
    duplicate_in(&root, src, dest)
}
fn duplicate_in(root: &Path, src: &Path, dest: &Path) -> Result<String, String> {
    let from = src.parent().ok_or("源目录无效")?;
    if dest.parent() != Some(root)
        || from.parent() != Some(root)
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
        if path.try_exists().map_err(|e| e.to_string())? {
            continue;
        }
        let text = retarget(&doc.profile.text, &path, stem)?;
        if publish_new(&path, &text)? {
            return Ok(format!("已复制到 {}", path.display()));
        }
    }
    Err("目标目录中的副本过多".into())
}

pub fn target(game: bool) -> Option<PathBuf> {
    let dir = apps()?;
    if game {
        Some(dir.join(game_id(active())?))
    } else {
        Some(dir.join(STUDIO))
    }
}
pub fn preferred(game: bool) -> Option<PathBuf> {
    let dir = target(game)?;
    children(&dir)
        .into_iter()
        .filter(|path| mapped(path).is_ok())
        .max_by_key(|path| path.metadata().and_then(|m| m.modified()).ok())
}
pub fn template(mode: i32) -> Result<Editor, String> {
    let kind = match mode {
        1 => "controller_ps4",
        2 => "controller_switch_pro",
        _ => "controller_xbox360",
    };
    let path = steam()
        .ok_or("未检测到 Steam")?
        .join("controller_base/templates")
        .join(format!("{kind}_gamepad_joystick.vdf"));
    let mut doc = Editor::load(&path)?;
    doc.file = format!("{kind}.vdf");
    doc.path = None;
    Ok(doc)
}
pub fn create(game: bool, mode: i32) -> Result<Editor, String> {
    let dir = target(game).ok_or("请先启动需要映射的游戏")?;
    if is_link(&dir) {
        return Err("目标为链接，停止写入".into());
    }
    let doc = template(mode)?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let out = dir.join(&doc.file);
    let stem = out
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("文件名无效")?;
    let text = retarget(&doc.profile.text, &out, stem)?;
    if !publish_new(&out, &text)? {
        return Err("未覆盖已有布局".into());
    }
    Editor::load(&out)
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
    assert!(duplicate_in(&root, &src, &from).is_err());
    assert!(duplicate_in(&root, &src, &dest.join("nested")).is_err());
    duplicate_in(&root, &src, &dest).unwrap();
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
    let rows = folders(&root, game_id(20), None, |_| "同名".into());
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].path, root.join(STUDIO));
    assert_eq!(rows[1].path, root.join("20"));
    assert!(rows[0].files.is_empty() && rows[1].files.is_empty());
    assert_ne!(rows[2].name, rows[3].name);
    assert_eq!(rows[2].files.len() + rows[3].files.len(), 2);
    assert!(duplicate_in(&root, &root.join("11/layout.VDF"), &root.join("20")).is_err());
    assert!(!root.join("20").exists());
    assert!(game_id(0).is_none() && game_id(241100).is_none() && game_id(u32::MAX).is_none());
    for id in ["10", "11", "12", "工具"] {
        let dir = root.join(id);
        fs::remove_file(dir.join("layout.VDF")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    fs::remove_dir(root).unwrap();
}

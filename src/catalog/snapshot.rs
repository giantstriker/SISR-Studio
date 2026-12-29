use super::{children, is_link, read_mapping};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
};

pub struct Snapshot {
    pub dir: PathBuf,
    pub label: String,
    millis: u64,
}

pub(crate) fn local_time(ms: u64) -> Option<String> {
    let ticks = ms.checked_add(11_644_473_600_000)?.checked_mul(10_000)?;
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut utc, mut t) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // A null time zone selects Windows' local zone, including DST for the given date.
    if unsafe {
        FileTimeToSystemTime(&ft, &mut utc) == 0
            || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut t) == 0
    } {
        return None;
    }
    Some(format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
    ))
}

pub(super) fn reserve(base: &Path) -> Result<(PathBuf, u64), String> {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_millis() as u64;
    let name = local_time(ms)
        .ok_or("无法转换本地时间")?
        .replace(' ', "_")
        .replace(':', "-");
    if is_link(base) {
        return Err("备份目录不能是链接".into());
    }
    fs::create_dir_all(base).map_err(|e| e.to_string())?;
    for suffix in 0..100 {
        let path = base.join(if suffix == 0 {
            name.clone()
        } else {
            format!("{name}_{suffix:02}")
        });
        match fs::create_dir(&path) {
            Ok(()) => return Ok((path, ms)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("无法创建独立的备份目录".into())
}

pub(crate) fn manifest(dir: &Path) -> Option<Value> {
    let path = dir.join("meta.json");
    if is_link(&path) || is_link(dir) {
        return None;
    }
    let meta: Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    if meta["source"] != crate::PRODUCT_NAME && meta["source"] != "SteamInputStudio-Rust" {
        return None;
    }
    match meta["format"].as_u64()? {
        1 if meta.get("folders").is_none() => {}
        2 => {
            let folders = meta["folders"].as_object()?;
            let (mut names, mut ids) = (HashSet::new(), HashSet::new());
            for (name, id) in folders {
                let id = id.as_str()?;
                if !component(name)
                    || !component(id)
                    || name.eq_ignore_ascii_case("meta.json")
                    || !names.insert(name.to_lowercase())
                    || !ids.insert(id.to_lowercase())
                {
                    return None;
                }
            }
            if folders.is_empty() {
                return None;
            }
        }
        _ => return None,
    }
    Some(meta)
}

// Steam folders are either decimal AppIDs or shortcut names. They must
// remain exactly one ordinary Windows path component, even in a hand-edited
// manifest. Reuse the same reserved-name and character rules as new VDFs.
fn component(name: &str) -> bool {
    name.trim() == name && super::named::stem(name).is_ok()
}

pub(crate) fn safe_path(path: &Path) -> bool {
    !path
        .components()
        .any(|c| c == std::path::Component::ParentDir)
        && !path.ancestors().any(is_link)
}

fn label(title: &str, id: &str, used: &serde_json::Map<String, Value>) -> String {
    let mut stem = String::new();
    let mut size = 0;
    for ch in title.trim().chars() {
        size += ch.len_utf16();
        if size > 96 {
            break;
        }
        stem.push(if ch.is_control() || "\\/:*?\"<>|".contains(ch) {
            '_'
        } else {
            ch
        });
    }
    let clean = stem.trim_end_matches([' ', '.']);
    let clean = if clean.is_empty() { id } else { clean };
    let base = if component(clean) && !clean.eq_ignore_ascii_case("meta.json") {
        clean.to_owned()
    } else if component(&format!("_{clean}")) {
        format!("_{clean}")
    } else {
        id.to_owned()
    };
    let mut name = base.clone();
    let mut n = 1;
    while name.eq_ignore_ascii_case("meta.json")
        || used.keys().any(|s| s.to_lowercase() == name.to_lowercase())
    {
        n += 1;
        name = format!("{base} ({n})");
    }
    name
}

fn id_for<'a>(meta: &'a Value, name: &'a str) -> Option<&'a str> {
    if !component(name) {
        return None;
    }
    if meta["format"] == 1 {
        Some(name)
    } else {
        meta["folders"].get(name)?.as_str()
    }
}

/// Translate a displayed snapshot file back to its original Steam folder.
/// Never guess an ID from a title, including a title made entirely of digits.
pub fn folder_id(snapshot: &Path, file: &Path) -> Option<String> {
    let group = file.parent()?;
    if group.parent() != Some(snapshot)
        || super::shared::runtime(file)
        || super::is_internal_layout(file)
        || !safe_path(file)
        || !file.is_file()
        || !component(file.file_name()?.to_str()?)
        || !file.extension()?.eq_ignore_ascii_case("vdf")
    {
        return None;
    }
    let meta = manifest(snapshot)?;
    id_for(&meta, group.file_name()?.to_str()?).map(str::to_owned)
}

pub(super) fn manual(
    root: &Path,
    backups: &Path,
    rows: Vec<super::Folder>,
    mut required: HashMap<&Path, &str>,
) -> Result<Option<(PathBuf, usize)>, String> {
    if !safe_path(root) || !safe_path(backups) || backups.starts_with(root) {
        return Err("请检查账号和备份目录".into());
    }
    let account = root
        .parent()
        .and_then(Path::file_name)
        .and_then(|s| s.to_str())
        .filter(|s| s.parse::<u32>().is_ok())
        .ok_or("无法确认账号")?;
    let mut folders = serde_json::Map::new();
    let mut reserved = None;
    let mut count = 0;
    for row in rows {
        let Some(id) = row
            .path
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| component(s))
        else {
            continue;
        };
        if row.path.parent() != Some(root) || is_link(&row.path) {
            continue;
        }
        let name = label(&row.name, id, &folders);
        for file in row.files {
            if file.parent() != Some(&row.path) || is_link(&row.path) {
                continue;
            }
            let Some(leaf) = file
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| component(s))
            else {
                continue;
            };
            let Ok(profile) = read_mapping(&file) else {
                continue;
            };
            if let Some(expected) = required.remove(file.as_path())
                && expected != profile.text
            {
                return Err(format!("快照前布局已变化 · {}", file.display()));
            }
            let (snap, _) = match &reserved {
                Some(existing) => existing,
                None => reserved.insert(reserve(backups)?),
            };
            let dest = snap.join(&name);
            if !folders.contains_key(&name) {
                fs::create_dir(&dest).map_err(|e| e.to_string())?;
                folders.insert(name.clone(), Value::from(id));
            }
            if is_link(&dest) || is_link(snap) {
                return Err("备份目录已被替换".into());
            }
            let target = dest.join(leaf);
            write_new(&target, &profile.text)?;
            if fs::read_to_string(&target).as_deref().ok() != Some(profile.text.as_str()) {
                return Err("校验备份失败".into());
            }
            count += 1;
        }
    }
    if let Some(path) = required.keys().next() {
        return Err(format!("快照未包含待转换的布局 · {}", path.display()));
    }
    let Some((dest, created_ms)) = reserved else {
        return Ok(None);
    };
    let meta = serde_json::json!({"format":2,"folders":folders,"files":count,"source":crate::PRODUCT_NAME,"account":account,"created_ms":created_ms});
    write_new(&dest.join("meta.json"), &meta.to_string())?;
    Ok(Some((dest, count)))
}

pub(super) fn deleted_file(
    dir: &Path,
    source: &Path,
    account: &str,
    ms: u64,
) -> Result<PathBuf, String> {
    let id = source
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| component(s))
        .ok_or("应用目录无效")?;
    if !safe_path(dir) || !safe_path(source) {
        return Err("备份目录或源目录无效".into());
    }
    let mut folders = serde_json::Map::new();
    let name = label(&super::title(id), id, &folders);
    folders.insert(name.clone(), Value::from(id));
    let meta = serde_json::json!({"format":2,"folders":folders,"files":1,"source":crate::PRODUCT_NAME,"account":account,"created_ms":ms,"deleted":true});
    write_new(&dir.join("meta.json"), &meta.to_string())?;
    Ok(dir.join(name))
}

const LEGACY: &str = "NonStandard";

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Category {
    Manual,
    Deleted,
}

fn snapshot_name(dir: &Path) -> Option<&str> {
    let name = dir.file_name()?.to_str()?;
    (!["Archive", "Deleted", LEGACY, "session"]
        .iter()
        .any(|s| name.eq_ignore_ascii_case(s)))
    .then_some(name)
}

fn archive_checked(dir: &Path, archive: &Path, meta: &Value) -> Result<(), String> {
    super::batch::archive_snapshot(dir, archive, || manifest(dir).as_ref() == Some(meta))
        .map_err(|e| format!("无法归档 {} · {e}", dir.display()))
}

/// Explicit UI action. NonStandard originals can only move at the user's
/// request. Never mix them with deletions or rotate them automatically.
pub fn archive_selected(base: &Path, dir: &Path) -> Result<(), String> {
    let root = super::apps().ok_or("请先登录 Steam")?;
    let account = root
        .parent()
        .and_then(Path::file_name)
        .and_then(|s| s.to_str())
        .ok_or("无法确认账号")?;
    if is_link(&root) || base.starts_with(&root) {
        return Err("请检查账号和备份目录".into());
    }
    archive_for_account(base, dir, account)
}

fn archive_for_account(base: &Path, dir: &Path, account: &str) -> Result<(), String> {
    let parent = dir.parent().ok_or("无效快照路径")?;
    let deleted = parent == base.join("Deleted");
    let original = parent == base.join(LEGACY);
    if (parent != base && !deleted && !original)
        || snapshot_name(dir).is_none()
        || dir.ancestors().any(is_link)
        || dir
            .components()
            .any(|c| c == std::path::Component::ParentDir)
        || account.parse::<u32>().is_err()
    {
        return Err("快照位置已改变或指向链接".into());
    }
    let meta = manifest(dir).ok_or("无效快照清单")?;
    let n = files(dir).len();
    if meta["account"] != account
        || n == 0
        || meta["files"] != n
        || (meta["deleted"] == true) != deleted
        || (meta["legacy"] == true) != original
    {
        return Err("快照不完整、类别已更改或不属于当前账号".into());
    }
    let mut archive = base.join("Archive");
    if deleted {
        archive.push("Deleted");
    }
    if original {
        archive.push(LEGACY);
    }
    archive_checked(dir, &archive, &meta)
}

/// Only rotate this account's completed snapshots in one category. Legacy
/// originals, recovery copies without manifests, and other accounts remain
/// untouched. Old releases used a millisecond directory name as the date.
pub(super) fn retain(base: &Path, account: &str, keep: i32, kind: Category) -> Result<(), String> {
    let (parent, archive) = match kind {
        Category::Manual => (base.to_owned(), base.join("Archive")),
        Category::Deleted => (base.join("Deleted"), base.join("Archive/Deleted")),
    };
    if account.parse::<u32>().is_err()
        || base
            .components()
            .any(|c| c == std::path::Component::ParentDir)
        || base.ancestors().any(is_link)
        || is_link(&parent)
    {
        return Err("请检查账号和备份目录".into());
    }
    let keep = keep.clamp(1, 100) as usize;
    let mut candidates: Vec<_> = children(&parent)
        .into_iter()
        .filter_map(|dir| {
            let name = snapshot_name(&dir)?;
            let meta = manifest(&dir)?;
            if meta["account"] != account
                || meta["files"].as_u64()? == 0
                || meta["legacy"] == true
                || (kind == Category::Deleted) != (meta["deleted"] == true)
            {
                return None;
            }
            let millis = meta["created_ms"].as_u64().or_else(|| name.parse().ok())?;
            local_time(millis)?;
            Some((millis, dir, meta))
        })
        .collect();
    if candidates.len() <= keep {
        return Ok(());
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let mut complete = 0;
    for (_, dir, meta) in candidates {
        // Partial copies must neither evict an older working backup nor be
        // archived as if they were restorable.
        if files(&dir).len() != meta["files"].as_u64().unwrap() as usize {
            continue;
        }
        complete += 1;
        if complete > keep {
            archive_checked(&dir, &archive, &meta)?;
        }
    }
    Ok(())
}

/// Called after saving the shared limit. With no active Steam account there
/// is no authorized scope to rotate. Future backups use the saved value.
pub fn enforce_retention(backups: &Path, keep: i32) -> Result<(), String> {
    let Some(root) = super::apps() else {
        return Ok(());
    };
    let account = root
        .parent()
        .and_then(Path::file_name)
        .and_then(|s| s.to_str())
        .ok_or("无法确认账号")?;
    if is_link(&root) || backups.starts_with(&root) {
        return Err("请检查账号和备份目录".into());
    }
    let manual = retain(backups, account, keep, Category::Manual);
    let deleted = retain(backups, account, keep, Category::Deleted);
    manual.and(deleted)
}

pub fn list(base: &Path, account: Option<&str>) -> Vec<Snapshot> {
    // Automatic originals never count against regular snapshot retention.
    let originals = base.join(LEGACY);
    let extra = if account.is_none() && !is_link(&originals) {
        children(&originals)
    } else {
        Vec::new()
    };
    let deleted = base.join("Deleted");
    let moved = if account.is_none() && !is_link(&deleted) {
        children(&deleted)
    } else {
        Vec::new()
    };
    let mut items: Vec<_> = children(base)
        .into_iter()
        .chain(extra)
        .chain(moved)
        .into_iter()
        .filter_map(|dir| {
            let meta = manifest(&dir)?;
            if meta["files"].as_u64()? == 0 || account.is_some_and(|a| meta["account"] != a) {
                return None;
            }
            let name = dir.file_name()?.to_str()?;
            let millis = meta["created_ms"].as_u64().or_else(|| name.parse().ok())?;
            Some(Snapshot {
                label: if dir.parent() == Some(&deleted) {
                    if meta["deleted"] != true
                        || files(&dir).len() != meta["files"].as_u64()? as usize
                    {
                        return None;
                    }
                    format!("已删除 · {}", local_time(millis)?)
                } else if dir.parent() == Some(&originals) {
                    if meta["legacy"] != true || files(&dir).len() != 1 {
                        return None;
                    }
                    format!("非规范布局 · {}", local_time(millis)?)
                } else {
                    local_time(millis)?
                },
                dir,
                millis,
            })
        })
        .collect();
    items.sort_by(|a, b| b.millis.cmp(&a.millis).then_with(|| b.dir.cmp(&a.dir)));
    items
}

pub fn files(dir: &Path) -> Vec<PathBuf> {
    if !safe_path(dir) {
        return Vec::new();
    }
    let Some(meta) = manifest(dir) else {
        return Vec::new();
    };
    let mut result: Vec<_> = children(dir)
        .into_iter()
        .filter(|p| {
            p.is_dir()
                && p.file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|name| id_for(&meta, name).is_some())
        })
        .flat_map(|p| children(&p))
        .filter(|p| {
            p.file_name()
                .and_then(|s| s.to_str())
                .is_some_and(component)
                && read_mapping(p).is_ok()
        })
        .collect();
    result.sort();
    result
}

pub(super) fn paste(
    root: &Path,
    base: &Path,
    snap: &Path,
    src: &Path,
    dest: &Path,
    mode: i32,
    current: impl Fn() -> bool,
) -> Result<crate::Editor, String> {
    let account = root
        .parent()
        .and_then(Path::file_name)
        .and_then(|s| s.to_str())
        .filter(|s| s.parse::<u32>().is_ok())
        .ok_or("账号无效")?;
    let parent = snap.parent().ok_or("快照路径无效")?;
    let deleted = parent == base.join("Deleted");
    let legacy = parent == base.join(LEGACY);
    let safe = || {
        current()
            && dest.parent() == Some(root)
            && !base.starts_with(root)
            && !root.starts_with(base)
            && safe_path(dest)
            && safe_path(src)
            && (parent == base || deleted || legacy)
            && snapshot_name(snap).is_some()
            && (0..3).contains(&mode)
            && dest.file_name().and_then(|s| s.to_str()).is_some_and(|s| {
                component(s)
                    && (s
                        .parse::<u32>()
                        .is_ok_and(|id| super::game_id(id).as_deref() == Some(s))
                        || s.eq_ignore_ascii_case(&crate::shortcut::layout_folder())
                        || (s.parse::<u32>().is_err()
                            && !crate::shortcut::studio_title(s)
                            && dest.is_dir()
                            && children(dest).iter().any(|p| read_mapping(p).is_ok())))
            })
    };
    if !safe() || folder_id(snap, src).is_none() {
        return Err("备份或目标目录已改变，请重新选择".into());
    }
    let meta = manifest(snap).ok_or("无效快照清单")?;
    let contents = files(snap);
    if meta["account"] != account
        || meta["files"] != contents.len()
        || (meta["legacy"] == true) != legacy
        || (meta["deleted"] == true) != deleted
        || !contents.iter().any(|p| p == src)
    {
        return Err("快照不完整、来源不匹配或不属于当前账号".into());
    }
    let original = fs::read(src).map_err(|e| e.to_string())?;
    let orig_folder = folder_id(snap, src);
    let doc = super::publish_copy(src, dest, mode, || {
        safe()
            && manifest(snap).as_ref() == Some(&meta)
            && fs::read(src).as_ref().ok() == Some(&original)
    })?;
    if let (Some(folder), Some(dst_path)) = (orig_folder.as_deref(), doc.path.as_deref()) {
        let _ = crate::motion_ms::profiles::copy_sidecar_from_snapshot(
            &crate::root(),
            snap,
            folder,
            src,
            dst_path,
        );
    }
    Ok(doc)
}

pub(super) fn paste_into(
    root: &Path,
    base: &Path,
    src_snap: Option<&Path>,
    src: &Path,
    dest_snap: &Path,
    dest_folder: &Path,
    current: impl Fn() -> bool,
) -> Result<PathBuf, String> {
    let account = root
        .parent()
        .and_then(Path::file_name)
        .and_then(|s| s.to_str())
        .filter(|s| s.parse::<u32>().is_ok())
        .ok_or("账号无效")?;
    let dest_parent = dest_snap.parent().ok_or("快照路径无效")?;
    if dest_parent == base.join(LEGACY) {
        return Err("旧版原件快照不支持粘贴，请切换到手动备份快照".into());
    }
    let dest_deleted = dest_parent == base.join("Deleted");
    if !current()
        || base.starts_with(root)
        || root.starts_with(base)
        || !safe_path(root)
        || !safe_path(base)
        || !safe_path(src)
        || !safe_path(dest_snap)
        || !safe_path(dest_folder)
        || !(dest_parent == base || dest_deleted)
        || snapshot_name(dest_snap).is_none()
        || dest_folder.parent() != Some(dest_snap)
        || !dest_folder.is_dir()
    {
        return Err("复制来源或目标快照已改变，请重新选择".into());
    }
    let src_folder_id = if let Some(snap) = src_snap {
        let parent = snap.parent().ok_or("源快照路径无效")?;
        let deleted = parent == base.join("Deleted");
        let legacy = parent == base.join(LEGACY);
        if !safe_path(snap)
            || !(parent == base || deleted || legacy)
            || snapshot_name(snap).is_none()
        {
            return Err("已复制的源快照无效，请重新复制".into());
        }
        let Some(fid) = folder_id(snap, src) else {
            return Err("已复制的源文件已改变，请重新复制".into());
        };
        let meta = manifest(snap).ok_or("源快照清单无效")?;
        let contents = files(snap);
        if meta["account"] != account
            || meta["files"] != contents.len()
            || (meta["legacy"] == true) != legacy
            || (meta["deleted"] == true) != deleted
            || !contents.iter().any(|p| p == src)
        {
            return Err("源快照已变化或不属于当前账号，请重新复制".into());
        }
        Some(fid)
    } else {
        let from = src.parent().ok_or("源目录无效")?;
        if from.parent() != Some(root) {
            return Err("只能粘贴从「当前配置」或「快照配置」复制的布局".into());
        }
        None
    };
    let mut meta = manifest(dest_snap).ok_or("目标快照清单无效")?;
    if meta["legacy"] == true {
        return Err("旧版原件快照不支持粘贴，请切换到手动备份快照".into());
    }
    let contents = files(dest_snap);
    if meta["account"] != account
        || meta["files"] != contents.len()
        || (meta["deleted"] == true) != dest_deleted
    {
        return Err("目标快照不完整或不属于当前账号".into());
    }
    let folder_name = dest_folder
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("快照游戏目录无效")?;
    let dest_game_id = id_for(&meta, folder_name)
        .ok_or("快照中的游戏目录无效")?
        .to_owned();
    let profile = read_mapping(src)?;
    let stem = src
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("文件名无效")?;
    for n in 1..=1000 {
        let name = if n == 1 {
            stem.to_owned()
        } else {
            format!("{stem} ({n})")
        };
        let filename = format!("{name}.vdf");
        if super::named::stem(&filename)? != name {
            return Err("布局文件名无效".into());
        }
        let target = dest_folder.join(&filename);
        if target.try_exists().map_err(|e| e.to_string())? {
            continue;
        }
        if is_link(&target) {
            return Err("不能向链接文件粘贴布局".into());
        }
        let virtual_live = root.join(&dest_game_id).join(&filename);
        let text = super::retarget(&profile.text, &virtual_live, stem)?;
        let text = super::named::customize(&text, &name, &virtual_live)?;
        if !current() || manifest(dest_snap).as_ref() != Some(&meta) {
            return Err("粘贴期间快照状态已变化，请重试".into());
        }
        write_new(&target, &text)?;
        if fs::read_to_string(&target).as_deref().ok() != Some(text.as_str())
            || read_mapping(&target).is_err()
        {
            let _ = fs::remove_file(&target);
            return Err("快照副本校验失败，已取消粘贴".into());
        }
        meta["files"] = (contents.len() + 1).into();
        let tmp = dest_snap.join(format!("meta.{}.{}.tmp", std::process::id(), crate::version()));
        if let Err(e) = write_new(&tmp, &meta.to_string()) {
            let _ = fs::remove_file(&target);
            return Err(format!("快照清单写入失败，已取消粘贴：{e}"));
        }
        if let Err(e) = fs::rename(&tmp, dest_snap.join("meta.json")) {
            let _ = fs::remove_file(&tmp);
            let _ = fs::remove_file(&target);
            return Err(format!("快照清单更新失败，已取消粘贴：{e}"));
        }
        let src_snap_info = src_snap.zip(src_folder_id.as_deref());
        let _ = crate::motion_ms::profiles::copy_sidecar_to_snapshot(
            &crate::root(),
            src_snap_info,
            src,
            dest_snap,
            &dest_game_id,
            &target,
        );
        return Ok(target);
    }
    Err("目标快照目录中的副本过多".into())
}

// Archive just one VDF. The live directory and backup directory may be on different volumes.
pub fn trash(
    root: &Path,
    backups: &Path,
    snap: Option<&Path>,
    file: &Path,
) -> Result<PathBuf, String> {
    let dir = file.parent().ok_or("文件路径无效")?;
    let expected = snap.unwrap_or(root);
    if dir.parent() != Some(expected)
        || is_link(root)
        || is_link(dir)
        || is_link(backups)
        || is_link(expected)
        || file
            .components()
            .any(|p| matches!(p, std::path::Component::ParentDir))
    {
        return Err("配置目录已改变或指向链接，已取消删除".into());
    }
    let original = read_mapping(file)?.text;
    let mut id = dir
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| component(s))
        .ok_or("目录名无效")?
        .to_owned();
    let mut update = None;
    if let Some(snapshot) = snap {
        id = folder_id(snapshot, file).ok_or("快照中的游戏目录已改变")?;
        if snapshot.parent() != Some(backups)
            && !(snapshot.parent() == Some(backups.join("Deleted").as_path())
                && !is_link(&backups.join("Deleted")))
            && !(snapshot.parent() == Some(backups.join(LEGACY).as_path())
                && !is_link(&backups.join(LEGACY)))
        {
            return Err("快照目录已改变".into());
        }
        let mut meta = manifest(snapshot).ok_or("快照清单无效")?;
        let account = root
            .parent()
            .and_then(Path::file_name)
            .and_then(|s| s.to_str())
            .ok_or("无法确认账号")?;
        let n = files(snapshot).len();
        if meta["account"] != account || meta["files"] != n || n == 0 {
            return Err("快照不完整或不属于当前账号".into());
        }
        meta["files"] = (n - 1).into();
        update = Some((snapshot.join("meta.json"), meta.to_string()));
    }
    let (base, _) = reserve(&backups.join("Deleted"))?;
    let folder = base.join(id);
    fs::create_dir(&folder).map_err(|e| e.to_string())?;
    let out = folder.join(file.file_name().ok_or("文件名无效")?);
    if let Some((meta, text)) = update {
        // Same volume. Move the original, then publish the revised manifest atomically.
        let tmp = base.join("meta.tmp");
        write_new(&tmp, &text)?;
        fs::rename(file, &out).map_err(|e| e.to_string())?;
        if let Err(e) = fs::rename(&tmp, &meta) {
            fs::rename(&out, file)
                .map_err(|_| format!("清单更新失败，原件保留在 {}", out.display()))?;
            return Err(format!("清单更新失败，已撤销删除：{e}"));
        }
    } else {
        write_new(&out, &original)?;
        if fs::read_to_string(&out).as_deref().ok() != Some(&original)
            || read_mapping(file)?.text != original
        {
            return Err("副本校验失败或文件已改变，未删除原件".into());
        }
        fs::remove_file(file).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

pub(super) fn write_new(path: &Path, text: &str) -> Result<(), String> {
    fs::File::create_new(path)
        .and_then(|mut f| {
            f.write_all(text.as_bytes())?;
            f.sync_all()
        })
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    const TEXT: &str = include_str!("../../examples/demo.vdf");
    struct Fixture(PathBuf, bool);
    impl Fixture {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!(
                "studio-vdf-{}-{}",
                std::process::id(),
                crate::version()
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir, super::super::ISOLATED_CATALOG.replace(true))
        }
        fn config(&self) -> PathBuf {
            self.0.join("100/config")
        }
        fn backups(&self) -> PathBuf {
            self.0.join("Backups")
        }
        fn sample(&self, base: &Path, name: &str) -> PathBuf {
            let file = base.join("42").join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, TEXT).unwrap();
            file
        }
        fn meta(&self, dir: &Path, ms: Option<u64>) {
            let mut value = serde_json::json!({"source":"SteamInputStudio-Rust","format":1,"account":"100","files":2});
            if let Some(t) = ms {
                value["created_ms"] = t.into();
            }
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join("meta.json"), value.to_string()).unwrap();
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            super::super::ISOLATED_CATALOG.set(self.1);
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
    fn row(root: &Path, id: &str, name: &str, entries: &[(&str, &str)]) -> super::super::Folder {
        let path = root.join(id);
        fs::create_dir_all(&path).unwrap();
        let files = entries
            .iter()
            .map(|(leaf, text)| {
                let p = path.join(leaf);
                fs::write(&p, text).unwrap();
                p
            })
            .collect();
        super::super::Folder {
            rank: 2,
            name: name.into(),
            path,
            files,
        }
    }

    #[test]
    fn gyro_snapshot_requires_all_originals_and_rejects_later_edits() {
        let f = Fixture::new();
        let (root, b) = (f.config(), f.backups());
        let file = root.join("42/test.vdf");
        let required = || HashMap::from([(file.as_path(), TEXT)]);
        assert!(manual(&root, &b, vec![], required()).is_err());
        let edited = TEXT.replace("key_press R", "key_press Z");
        let rows = vec![row(&root, "42", "Title", &[("test.vdf", &edited)])];
        assert!(manual(&root, &b, rows, required()).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), edited);
        let rows = vec![row(&root, "42", "Title", &[("test.vdf", TEXT)])];
        let (snap, count) = manual(&root, &b, rows, required()).unwrap().unwrap();
        assert_eq!(count, 1);
        assert_eq!(fs::read_to_string(snap.join("Title/test.vdf")).unwrap(), TEXT);
    }

    #[test]
    fn named_snapshot_round_trips_collisions_and_omits_empty_or_invalid_files() {
        let f = Fixture::new();
        let (root, b) = (f.config(), f.backups());
        let empty = row(
            &root,
            "10",
            "空",
            &[
                ("zero.vdf", ""),
                ("broken.vdf", "controller_mappings {"),
                ("empty.vdf", "controller_mappings { preset { id 0 } }"),
            ],
        );
        assert!(manual(&root, &b, vec![empty], HashMap::new()).unwrap().is_none());
        assert!(!b.exists());
        let rows = vec![
            row(
                &root,
                "42",
                "G:Test.",
                &[("test.vdf", TEXT), ("blank.vdf", "")],
            ),
            row(&root, "43", "g/Test", &[("test.vdf", TEXT)]),
            row(&root, "44", "空", &[]),
            row(&root, "45", "NUL", &[("test.vdf", TEXT)]),
            row(&root, "46", "42", &[("test.vdf", TEXT)]),
            row(&root, "sisrstudio", "SISR Studio", &[("test.vdf", TEXT)]),
        ];
        let (snap, n) = manual(&root, &b, rows, HashMap::new()).unwrap().unwrap();
        assert_eq!(n, 5);
        assert_eq!(files(&snap).len(), 5);
        assert!(!snap.join("空").exists());
        for (name, id) in [
            ("G_Test", "42"),
            ("g_Test (2)", "43"),
            ("_NUL", "45"),
            ("42", "46"),
            ("SISR Studio", "sisrstudio"),
        ] {
            let file = snap.join(name).join("test.vdf");
            assert_eq!(folder_id(&snap, &file).as_deref(), Some(id));
            let plans = super::super::stage_restore(&snap, &[file], &root).unwrap();
            assert_eq!(plans[0].0, root.join(id).join("test.vdf"));
        }
        let recovery = trash(&root, &b, Some(&snap), &snap.join("42/test.vdf")).unwrap();
        assert!(recovery.ends_with("46/test.vdf"));
        assert_eq!(manifest(&snap).unwrap()["files"], 4);
        assert_eq!(files(&snap).len(), 4);
    }

    #[test]
    fn named_snapshot_never_guesses_unknown_folders_or_accepts_escape_components() {
        let f = Fixture::new();
        let (root, b) = (f.config(), f.backups());
        let rows = vec![row(&root, "42", "Title", &[("test.vdf", TEXT)])];
        let (snap, _) = manual(&root, &b, rows, HashMap::new()).unwrap().unwrap();
        let file = snap.join("Title/test.vdf");
        let mut meta = manifest(&snap).unwrap();
        let foreign = f.sample(&snap, "unlisted.vdf");
        assert!(folder_id(&snap, &foreign).is_none());
        assert!(super::super::stage_restore(&snap, &[foreign], &root).is_err());
        for bad in [
            "..",
            "C:\\Windows",
            "\\\\host\\dir",
            "CON",
            "A:ads",
            "foo\\bar",
            "foo/bar",
            "42.",
        ] {
            meta["folders"]["Title"] = bad.into();
            fs::write(snap.join("meta.json"), meta.to_string()).unwrap();
            assert!(folder_id(&snap, &file).is_none());
            assert!(files(&snap).is_empty());
            assert!(trash(&root, &b, Some(&snap), &file).is_err());
        }
        meta["folders"] = serde_json::json!({"Title":"42", "Other":"42"});
        fs::write(snap.join("meta.json"), meta.to_string()).unwrap();
        assert!(manifest(&snap).is_none());
    }

    #[test]
    fn paste_from_snapshot_keeps_existing_files_and_checks_account_and_source() {
        let f = Fixture::new();
        let (root, b) = (f.config(), f.backups());
        let rows = vec![row(&root, "42", "Title", &[("test__PS.vdf", TEXT)])];
        let (snap, _) = manual(&root, &b, rows, HashMap::new()).unwrap().unwrap();
        let file = snap.join("Title/test__PS.vdf");
        let dest = root.join("42");
        assert!(paste(&root, &b, &snap, &file, &dest, 1, || false).is_err());
        assert!(paste(&root, &b, &snap, &file, &root.join("../43"), 1, || true).is_err());
        assert!(
            paste(
                &root,
                &b,
                &snap,
                &dest.join("test__PS.vdf"),
                &dest,
                1,
                || true
            )
            .is_err()
        );
        let other = f.0.join("101/config");
        assert!(paste(&other, &b, &snap, &file, &other.join("42"), 1, || true).is_err());
        let e = paste(&root, &b, &snap, &file, &dest, 1, || true).unwrap();
        assert_eq!(e.path, Some(dest.join("test__PS (2).vdf")));
        assert_eq!(children(&dest).len(), 2);
        let other = root.join("43");
        let e = paste(&root, &b, &snap, &file, &other, 0, || true).unwrap();
        assert_eq!(e.path, Some(other.join("test__PS.vdf")));
        assert_eq!(children(&other).len(), 1);
        assert_eq!(fs::read_to_string(&file).unwrap(), TEXT);
        assert_eq!(fs::read_to_string(dest.join("test__PS.vdf")).unwrap(), TEXT);
    }

    #[test]
    fn old_and_new_deleted_folder_indexes_resolve_exact_ids() {
        let f = Fixture::new();
        let dir = f.backups().join("Deleted/100");
        fs::create_dir_all(&dir).unwrap();
        let saved = deleted_file(&dir, &f.config().join("42"), "100", 100).unwrap();
        fs::create_dir(&saved).unwrap();
        let file = saved.join("test.vdf");
        fs::write(&file, TEXT).unwrap();
        assert_eq!(folder_id(&dir, &file).as_deref(), Some("42"));
        let legacy = f.backups().join("Deleted/101");
        let old = f.sample(&legacy, "test__Xbox.vdf");
        let meta = serde_json::json!({"format":1,"source":"SteamInputStudio-Rust","account":"100","files":1,"deleted":true});
        write_new(&legacy.join("meta.json"), &meta.to_string()).unwrap();
        assert_eq!(folder_id(&legacy, &old).as_deref(), Some("42"));
        let copy = paste(
            &f.config(),
            &f.backups(),
            &legacy,
            &old,
            &f.config().join("730"),
            0,
            || true,
        )
        .unwrap();
        assert_eq!(copy.path, Some(f.config().join("730/test__Xbox.vdf")));
        assert_eq!(children(&f.config().join("730")).len(), 1);
    }

    #[test]
    fn current_and_legacy_snapshots_share_the_restore_validator() {
        let fixture = Fixture::new();
        let dir = fixture.backups().join("source-check");
        fixture.meta(&dir, None);
        let mut meta = manifest(&dir).unwrap();
        for (source, allowed) in [(crate::PRODUCT_NAME, true), ("other", false)] {
            meta["source"] = source.into();
            fs::write(dir.join("meta.json"), meta.to_string()).unwrap();
            assert_eq!(manifest(&dir).is_some(), allowed);
        }
    }

    #[test]
    fn local_dates_and_mixed_snapshot_retention_order() {
        let fixture = Fixture::new();
        let backups = fixture.backups();
        let old = backups.join("1797918368045");
        fixture.meta(&old, None);
        let (dir, ms) = reserve(&backups).unwrap();
        let name = dir.file_name().unwrap().to_str().unwrap();
        assert_eq!(
            name,
            local_time(ms).unwrap().replace(' ', "_").replace(':', "-")
        );
        fixture.meta(&dir, Some(1797918368046));
        let entries = list(&backups, Some("100"));
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].dir, dir);
        assert_eq!(entries[1].dir, old);
        assert_eq!(entries[1].label.len(), 23);
        assert!(entries[1].label.ends_with(".045"));
        assert!(list(&backups, Some("999")).is_empty());
        assert!(local_time(u64::MAX).is_none());
    }
    #[test]
    fn retention_keeps_separate_manual_and_deleted_quotas_per_account() {
        let f = Fixture::new();
        let b = f.backups();
        let make = |name: &str, ms: u64, account: &str, deleted: bool| {
            let dir = b.join(name);
            f.sample(&dir, "甲.vdf");
            f.sample(&dir, "乙.vdf");
            f.meta(&dir, Some(ms));
            let mut m = manifest(&dir).unwrap();
            m["account"] = account.into();
            m["deleted"] = deleted.into();
            fs::write(dir.join("meta.json"), m.to_string()).unwrap();
            dir
        };
        let old = make("1000", 1000, "100", false);
        f.meta(&old, None); // Older numeric timestamps still rotate in order.
        let manual = make("1001", 1001, "100", false);
        let old_deleted = make("Deleted/1000", 1000, "100", true);
        let deleted = make("Deleted/1001", 1001, "100", true);
        let other = make("1002", 1002, "101", false);
        let other_deleted = make("Deleted/1002", 1002, "101", true);
        let original = make("NonStandard/1003", 1003, "100", false);
        let mut m = manifest(&original).unwrap();
        m["legacy"] = true.into();
        fs::write(original.join("meta.json"), m.to_string()).unwrap();
        let incomplete = make("Deleted/1004", 1004, "100", true);
        fs::remove_file(incomplete.join("42/甲.vdf")).unwrap();
        let copy = f.sample(&b.join("Deleted/1005"), "无清单.vdf");
        let collision = f.sample(&b.join("Archive/Deleted/1000"), "原始.vdf");
        retain(&b, "100", 1, Category::Manual).unwrap();
        assert!(!old.exists() && old_deleted.exists());
        assert_eq!(
            fs::read_to_string(b.join("Archive/1000/42/甲.vdf")).unwrap(),
            TEXT
        );
        retain(&b, "100", 1, Category::Deleted).unwrap();
        assert!(!old_deleted.exists());
        assert_eq!(
            fs::read_to_string(b.join("Archive/Deleted/1000 (2)/42/甲.vdf")).unwrap(),
            TEXT
        );
        assert_eq!(fs::read_to_string(collision).unwrap(), TEXT);
        for path in [
            manual,
            deleted,
            other,
            other_deleted,
            original,
            incomplete,
            copy,
        ] {
            assert!(path.exists(), "unexpectedly moved {}", path.display());
        }
    }

    #[test]
    fn explicit_archive_checks_scope_and_preserves_the_original_category() {
        let f = Fixture::new();
        let b = f.backups();
        for (category, flag) in [("", ""), ("Deleted", "deleted"), (LEGACY, "legacy")] {
            let dir = b.join(category).join("1000");
            f.sample(&dir, "布局.vdf");
            f.meta(&dir, None);
            let mut m = manifest(&dir).unwrap();
            m["files"] = 1.into();
            if !flag.is_empty() {
                m[flag] = true.into();
            }
            fs::write(dir.join("meta.json"), m.to_string()).unwrap();
            assert!(archive_for_account(&b, &dir, "101").is_err());
            assert!(archive_for_account(&f.0, &dir, "100").is_err());
            assert!(dir.exists());
            archive_for_account(&b, &dir, "100").unwrap();
            let moved = b.join("Archive").join(category).join("1000");
            assert_eq!(fs::read_to_string(moved.join("42/布局.vdf")).unwrap(), TEXT);
            assert!(archive_for_account(&b, &moved, "100").is_err());
        }
    }

    #[test]
    fn live_removal_preserves_siblings_and_recovery_copy() {
        let f = Fixture::new();
        let (root, b) = (f.config(), f.backups());
        let a = f.sample(&root, "甲.vdf");
        let other = f.sample(&root, "乙.vdf");
        let unrelated = f.sample(&root, "meta.txt");
        assert!(trash(&root, &b, None, &unrelated).is_err());
        assert!(trash(&f.0.join("999/config"), &b, None, &a).is_err());
        let out = trash(&root, &b, None, &a).unwrap();
        assert!(out.starts_with(b.join("Deleted")));
        assert_eq!(fs::read_to_string(out).unwrap(), TEXT);
        assert!(!a.exists() && other.exists() && unrelated.exists());
        assert!(list(&b, None).is_empty());
    }
    #[test]
    fn snapshot_removal_keeps_remaining_layout_restorable() {
        let f = Fixture::new();
        let (root, b) = (f.config(), f.backups());
        let snap = b.join("1797918368045");
        let live = f.sample(&root, "甲.vdf");
        let a = f.sample(&snap, "甲.vdf");
        let other = f.sample(&snap, "乙.vdf");
        f.meta(&snap, None);
        assert!(trash(&f.0.join("999/config"), &b, Some(&snap), &a).is_err());
        assert!(trash(&root, &b, Some(&snap), &live).is_err());
        let out = trash(&root, &b, Some(&snap), &a).unwrap();
        assert_eq!(fs::read_to_string(out).unwrap(), TEXT);
        assert!(live.exists() && !a.exists() && other.exists());
        assert_eq!(manifest(&snap).unwrap()["files"], 1);
        let mut plans = super::super::stage_restore(&snap, &files(&snap), &root).unwrap();
        assert_eq!(plans.len(), 1);
        let (target, plan) = plans.pop().unwrap();
        super::super::restore_file(&target, plan, &b).unwrap();
        assert_eq!(fs::read_to_string(target).unwrap(), TEXT);
        trash(&root, &b, Some(&snap), &other).unwrap();
        assert!(list(&b, None).is_empty());
    }
    #[test]
    fn apply_creates_missing_target_and_reuses_matching_copy_without_overwrite() {
        let f = Fixture::new();
        let root = f.config();
        let src = f.sample(&root, "布局.vdf");
        let dest = root.join("710");
        let apply = || super::super::copy_into(&root, &src, &dest, true).unwrap();
        let (target, created) = apply();
        assert!(created && target.exists());
        assert_eq!(apply(), (target.clone(), false));
        fs::write(&target, format!("// edited\n{TEXT}")).unwrap();
        let (copy, created) = apply();
        assert!(created && copy.ends_with("布局_copy1.vdf"));
        assert_eq!(apply(), (copy, false));
        assert!(fs::read_to_string(target).unwrap().starts_with("// edited"));
        assert_eq!(fs::read_to_string(src).unwrap(), TEXT);
    }

    #[test]
    fn only_current_shortcut_is_listed_and_explicit_import_preserves_old_files() {
        let f = Fixture::new();
        let root = f.config();
        let old = root.join("steaminput studio");
        let new = root.join("steaminputstudio");
        fs::create_dir_all(&old).unwrap();
        let src = old.join("映射.vdf");
        let text = TEXT.replacen(
            "\"version\"",
            r#""url" "usercloud://steaminput studio/映射" "version""#,
            1,
        );
        fs::write(&src, &text).unwrap();
        fs::write(old.join("other.vdf"), TEXT).unwrap();
        let menu = super::super::folders(&root, &[], None, "steaminputstudio", str::to_owned);
        assert_eq!(menu[0].path, new);
        assert_eq!(menu.len(), 1);
        assert!(menu[0].files.is_empty());
        let (e, new_file) = super::super::select_into(&src, &new, true).unwrap();
        assert!(new_file && e.profile.text.contains("usercloud://steaminputstudio/映射"));
        assert_eq!(e.path.as_deref(), Some(new.join("映射.vdf").as_path()));
        assert!(!new.join("other.vdf").exists());
        assert_eq!(fs::read_to_string(src).unwrap(), text);
        let external = f.sample(&f.0.join("external"), "外部.vdf");
        assert!(super::super::select_into(&external, &new, false).is_err());
        assert!(super::super::select_into(&external, &new, true).unwrap().1);
        assert!(external.exists());
    }

    #[test]
    fn paste_into_snapshot_supports_live_and_snapshot_sources_and_rejects_legacy() {
        let f = Fixture::new();
        let (root, b) = (f.config(), f.backups());
        let rows = vec![row(&root, "42", "Title", &[("base.vdf", TEXT)])];
        let (snap, _) = manual(&root, &b, rows, HashMap::new()).unwrap().unwrap();
        let dest_folder = snap.join("Title");
        let live_src = root.join("42/base.vdf");

        // 1. Live -> Snapshot creates numbered copy and increments manifest files
        let pasted1 = paste_into(&root, &b, None, &live_src, &snap, &dest_folder, || true).unwrap();
        assert_eq!(pasted1, dest_folder.join("base (2).vdf"));
        assert_eq!(manifest(&snap).unwrap()["files"], 2);
        assert_eq!(files(&snap).len(), 2);

        // 2. Snapshot -> Snapshot creates next numbered copy and stays restorable
        let pasted2 =
            paste_into(&root, &b, Some(&snap), &pasted1, &snap, &dest_folder, || true).unwrap();
        assert_eq!(pasted2, dest_folder.join("base (2) (2).vdf"));
        assert_eq!(manifest(&snap).unwrap()["files"], 3);
        let plans = super::super::stage_restore(&snap, &[pasted2.clone()], &root).unwrap();
        assert_eq!(plans[0].0, root.join("42/base (2) (2).vdf"));

        // 3. Legacy NonStandard snapshot refuses paste cleanly without changing files
        let legacy_snap = b.join(LEGACY).join("1797918368099");
        let legacy_file = f.sample(&legacy_snap, "old.vdf");
        fs::write(
            legacy_snap.join("meta.json"),
            serde_json::json!({
                "source": crate::PRODUCT_NAME,
                "format": 1,
                "account": "100",
                "files": 1,
                "legacy": true,
                "created_ms": 1797918368099u64
            })
            .to_string(),
        )
        .unwrap();
        assert!(
            paste_into(
                &root,
                &b,
                None,
                &live_src,
                &legacy_snap,
                legacy_file.parent().unwrap(),
                || true,
            )
            .is_err()
        );
        assert_eq!(files(&legacy_snap).len(), 1);
    }
}

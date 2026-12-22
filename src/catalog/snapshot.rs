use super::{children, is_link, mapped};
use serde_json::Value;
use std::{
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

fn local_time(ms: u64) -> Option<String> {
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
    ((meta["source"] == crate::PRODUCT_NAME || meta["source"] == "SteamInputStudio-Rust")
        && meta["format"] == 1)
        .then_some(meta)
}

const LEGACY: &str = "NonStandard";

pub(super) fn archive_original(
    src: &Path,
    expected: &str,
    backups: &Path,
    target: Option<&Path>,
) -> Result<(), String> {
    let app = src.parent().ok_or("缺少应用目录")?;
    let config = app.parent().ok_or("缺少配置目录")?;
    let account = config
        .parent()
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
        .ok_or("账号无效")?;
    if is_link(backups) || backups.starts_with(config) || account.parse::<u32>().is_err() {
        return Err("请检查账号和备份目录".into());
    }
    let (dir, ms) = reserve(&backups.join(LEGACY))?;
    let dest = dir
        .join(app.file_name().ok_or("缺少应用名")?)
        .join(src.file_name().ok_or("缺少文件名")?);
    let mut meta = serde_json::json!({"format":1,"files":1,"source":crate::PRODUCT_NAME,"account":account,"created_ms":ms,"legacy":true});
    if src.file_stem().and_then(|s| s.to_str()).is_some_and(super::family_name::legacy_ps)
        && let Some(stem) = target.and_then(Path::file_stem).and_then(|s| s.to_str())
    {
        meta["ps_family"] = super::family_name::base(stem).into();
    }
    write_new(&dir.join("meta.json"), &meta.to_string())?;
    super::batch::archive(src, expected, &dest)
}

// Only consult this index for an unavailable legacy Steam URL. Do not scan
// archived files when drawing the list or opening a current layout.
pub(super) fn ps_target(backups: &Path, dir: &Path, stem: &str) -> Option<String> {
    let originals = backups.join(LEGACY);
    if is_link(backups) || is_link(&originals) {
        return None;
    }
    let account = dir.parent()?.parent()?.file_name()?.to_str()?;
    let app = dir.file_name()?;
    let base = super::family_name::base(stem).to_lowercase();
    [originals, backups.join("Archive").join(LEGACY)]
        .into_iter()
        .filter(|dir| !dir.ancestors().any(is_link))
        .flat_map(|dir| children(&dir))
        .filter_map(|snap| {
            let folder = snap.join(app);
            let source = folder.join(format!("{stem}.vdf"));
            if is_link(&folder) || is_link(&source) || !source.is_file() {
                return None;
            }
            let meta = manifest(&snap)?;
            if meta["legacy"] != true || meta["account"] != account {
                return None;
            }
            let target = meta["ps_family"].as_str()?;
            let lower = target.to_lowercase();
            if lower != base {
                let number = lower
                    .strip_prefix(&format!("{base} ("))?
                    .strip_suffix(')')?;
                if !(2..=999).contains(&number.parse::<u32>().ok()?) {
                    return None;
                }
            }
            Some((meta["created_ms"].as_u64()?, snap, target.to_owned()))
        })
        .max()
        .map(|(_, _, name)| name)
}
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
    let mut result: Vec<_> = children(dir)
        .into_iter()
        .filter(|p| p.is_dir())
        .flat_map(|p| children(&p))
        .filter(|p| mapped(p).is_ok())
        .collect();
    result.sort();
    result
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
    let original = mapped(file)?.profile.text;
    let mut update = None;
    if let Some(snapshot) = snap {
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
    let folder = base.join(dir.file_name().ok_or("目录名无效")?);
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
            || mapped(file)?.profile.text != original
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
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!(
                "studio-vdf-{}-{}",
                std::process::id(),
                crate::version()
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir)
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
            fs::remove_dir_all(&self.0).unwrap();
        }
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
}

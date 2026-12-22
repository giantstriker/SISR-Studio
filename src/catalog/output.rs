use super::{batch, family_name, is_link, mapped, named};
use crate::{Editor, vdf};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(super) const TYPES: [(&str, &str); 3] = [
    ("Xbox", "controller_xbox360"),
    ("PS4", "controller_ps4"),
    ("NS", "controller_switch2_pro"),
];

pub(super) fn path_for(dir: &Path, base: &str, mode: i32) -> Result<PathBuf, String> {
    let (label, _) = TYPES.get(mode as usize).ok_or("未知手柄类型")?;
    let name = format!("{base}__{label}");
    named::stem(&name)?;
    let path = dir.join(format!("{name}.vdf"));
    if is_link(&path) {
        return Err("目标布局不能是链接".into());
    }
    Ok(path)
}

// Keep the same groups and presets even on devices without a touchpad or gyro.
// Device capability flags must not be inherited from a different model.
pub(super) fn render(source: &str, path: &Path, kind: &str) -> Result<String, String> {
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("无效文件名")?;
    let root = vdf::read(source)?;
    let mut text = source.to_owned();
    for entry in root.children.iter().rev() {
        if entry.name.eq_ignore_ascii_case("controller_type") {
            text.replace_range(entry.span.clone(), &vdf::quote(kind));
        } else if entry.name.eq_ignore_ascii_case("controller_caps")
            && root.text("controller_type") != kind
        {
            text.replace_range(entry.key_start..entry.span.end, "");
        }
    }
    if root.get("controller_type").is_none() {
        text.insert_str(
            root.span.start + 1,
            &format!("\n\t\"controller_type\"\t\"{kind}\"\n"),
        );
    }
    named::customize(&text, name, path)
}

pub(super) fn create(
    dir: &Path,
    base: &str,
    source: &str,
    mode: i32,
    current: impl Fn() -> bool,
) -> Result<(Editor, bool), String> {
    let selected = path_for(dir, base, mode)?;
    let mut files = Vec::new();
    if dir
        .join(format!("{base}.vdf"))
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        return Err("已有同名原生布局，请直接打开或换一个名称".into());
    }
    for (i, (_, kind)) in TYPES.iter().enumerate() {
        let path = path_for(dir, base, i as i32)?;
        let text = render(source, &path, kind)?;
        files.push((path, None, text));
    }
    if !current() {
        return Err("映射目标已改变".into());
    }
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    if is_link(dir) || !current() {
        return Err("映射目录已改变".into());
    }
    files.sort_by_key(|(p, _, _)| p == &selected);
    batch::commit(files, &crate::desktop::backup_dir().join("session"))?;
    Ok((mapped(&selected)?, true))
}

pub fn for_output(ed: &Editor, mode: i32, game: bool) -> Result<(Editor, bool), String> {
    let path = ed.path.as_deref().ok_or("请先选择布局")?;
    if !super::is_current_layout(path, game) || ed.sync_blocked || ed.profile.text != ed.base {
        return Err("请先保存当前目标的布局".into());
    }
    update(
        ed,
        mode,
        false,
        &crate::desktop::backup_dir().join("session"),
        || super::is_current_layout(path, game),
    )
}

pub fn save_family(
    ed: &mut Editor,
    game: bool,
    mode: i32,
    backups: &Path,
) -> Result<crate::sync::Change, String> {
    if ed.base == ed.profile.text {
        return ed.sync(true, backups);
    }
    let path = ed.path.as_deref().ok_or("请先选择布局")?;
    let (doc, _) = update(ed, mode, true, backups, || {
        super::is_current_layout(path, game)
    })?;
    ed.legacy = doc.legacy;
    ed.file = doc.file;
    ed.path = doc.path;
    ed.base = doc.base;
    ed.saved = doc.saved;
    ed.profile = doc.profile;
    ed.sync_blocked = false;
    Ok(crate::sync::Change::Written)
}

fn update(
    ed: &Editor,
    mode: i32,
    saving: bool,
    backups: &Path,
    current: impl Fn() -> bool,
) -> Result<(Editor, bool), String> {
    let src = ed.path.as_deref().ok_or("缺少源文件")?;
    let dir = src.parent().ok_or("无效目录")?;
    let stem = src.file_stem().and_then(|s| s.to_str()).ok_or("无效名称")?;
    let base = family_name::base(stem);
    named::stem(base)?;
    let family = (0..TYPES.len())
        .map(|i| path_for(dir, base, i as i32))
        .collect::<Result<Vec<_>, _>>()?;
    let selected = family.get(mode as usize).ok_or("未知手柄类型")?;
    let same = |p: &Path| p.as_os_str().eq_ignore_ascii_case(src.as_os_str());
    let canonical = family.iter().any(|p| same(p));
    let mut changes = Vec::new();
    let mut created = false;
    // Switching between complete layouts only parses the selected document.
    // Steam can edit siblings independently; only an actual save synchronizes them.
    if saving || !family.iter().all(|path| path.is_file()) {
        let mut files = Vec::new();
        for (path, (_, kind)) in family.iter().zip(TYPES) {
            let old = if path.try_exists().map_err(|e| e.to_string())? {
                let doc = mapped(path)?;
                if (!saving || !same(path)) && doc.profile.controller != kind {
                    return Err(format!("{} 的手柄类型冲突，未覆盖", doc.file));
                }
                Some(doc.profile.text)
            } else {
                created = true;
                None
            };
            if same(path) && old.as_ref() != Some(&ed.base) {
                return Err("布局已在外部修改，请重新加载".into());
            }
            files.push((path, old, kind));
        }
        // Reopening a legacy file should prefer a later edit when filling gaps.
        let latest = if !canonical && !saving {
            files
                .iter()
                .filter_map(|(p, old, _)| old.as_ref().map(|text| (p, text)))
                .max_by_key(|(p, _)| p.metadata().and_then(|m| m.modified()).ok())
                .map(|(_, text)| text.clone())
        } else {
            None
        };
        let source = latest.as_deref().unwrap_or(&ed.profile.text);
        for (path, old, kind) in files {
            if !saving && old.is_some() {
                continue;
            }
            let text = render(source, path, kind)?;
            if old.as_ref() != Some(&text) {
                changes.push((path.to_owned(), old, text));
            }
        }
    }
    if !current() || is_link(src) || fs::read_to_string(src).map_err(|e| e.to_string())? != ed.base
    {
        return Err("源布局或映射目标发生变化，已暂停同步".into());
    }
    if !changes.is_empty() {
        changes.sort_by_key(|(p, _, _)| p == selected);
        batch::commit(changes, backups)?;
    }
    let mut next = mapped(selected)?;
    if next.profile.controller != TYPES[mode as usize].1 {
        return Err(format!("{} 的手柄类型冲突，未应用", next.file));
    }
    next.legacy = if canonical {
        ed.legacy.clone()
    } else {
        Some((src.to_owned(), ed.base.clone()))
    };
    Ok((next, created))
}

pub fn archive_confirmed(ed: &mut Editor, game: bool) -> Result<bool, String> {
    let Some((src, expected)) = ed.legacy.as_ref() else {
        return Ok(false);
    };
    let selected = ed.path.as_deref().ok_or("当前布局路径无效")?;
    if !super::is_current_layout(src, game) || !super::is_current_layout(selected, game) {
        return Err("当前账号或游戏已改变，保留非规范原件".into());
    }
    archive_verified(src, expected, selected, &crate::desktop::backup_dir())?;
    ed.legacy = None;
    Ok(true)
}

fn archive_verified(
    src: &Path,
    expected: &str,
    selected: &Path,
    backups: &Path,
) -> Result<(), String> {
    let dir = src.parent().ok_or("布局目录无效")?;
    let stem = src
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("源名称无效")?;
    let base = family_name::base(stem);
    if family_name::canonical(stem).is_some() || selected.parent() != Some(dir) {
        return Err("源布局不符合归档条件".into());
    }
    let mut found = false;
    for (i, (_, kind)) in TYPES.iter().enumerate() {
        let path = path_for(dir, base, i as i32)?;
        found |= selected.as_os_str().eq_ignore_ascii_case(path.as_os_str());
        if path.as_os_str().eq_ignore_ascii_case(src.as_os_str())
            || mapped(&path)?.profile.controller != *kind
        {
            return Err("三种手柄布局校验失败，保留原件".into());
        }
    }
    if !found {
        return Err("已应用的布局不属于当前配置组".into());
    }
    super::snapshot::archive_original(src, expected, backups)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn switching_keeps_independent_edits_and_only_fills_missing_files() {
        let dir = std::env::temp_dir().join(format!(
            "sisr-mode-read-{}-{}",
            std::process::id(),
            crate::version()
        ));
        fs::create_dir(&dir).unwrap();
        let backups = dir.join("backups");
        let raw = include_str!("../../templates/gamepad.vdf");
        let paths = [0, 1, 2].map(|i| path_for(&dir, "练习", i).unwrap());
        for (path, (_, kind)) in paths.iter().zip(TYPES) {
            fs::write(path, render(raw, path, kind).unwrap()).unwrap();
        }
        let ps = mapped(&paths[1]).unwrap();
        let ns = mapped(&paths[2]).unwrap().profile.replace(0, 0, "key_press Q").unwrap();
        fs::write(&paths[2], &ns.text).unwrap();
        let before = paths.each_ref().map(|path| fs::read(path).unwrap());
        let (selected, created) = update(&ps, 2, false, &backups, || true).unwrap();
        assert!(!created);
        assert_eq!(selected.base, ns.text);
        assert_eq!(before, paths.each_ref().map(|path| fs::read(path).unwrap()));
        assert!(!backups.exists());
        assert!(update(&ps, 2, false, &backups, || false).is_err());
        fs::remove_file(&paths[0]).unwrap();
        let (xbox, created) = update(&ps, 0, false, &backups, || true).unwrap();
        assert!(created);
        assert_eq!(xbox.profile.controller, TYPES[0].1);
        assert_eq!(fs::read(&paths[1]).unwrap(), before[1]);
        assert_eq!(fs::read(&paths[2]).unwrap(), before[2]);
        fs::write(&paths[2], &ps.base).unwrap();
        assert!(update(&ps, 2, false, &backups, || true).is_err());
        assert_eq!(fs::read_to_string(&paths[2]).unwrap(), ps.base);
        fs::write(&paths[1], format!("{}\n", ps.base)).unwrap();
        assert!(update(&ps, 0, false, &backups, || true).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn migration_backup_is_recoverable_and_not_rotated() {
        let root = std::env::temp_dir().join(format!(
            "sisr-migrate-{}-{}",
            std::process::id(),
            crate::version()
        ));
        let dir = root.join("123/config/730");
        let backups = root.join("backups");
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("原始-PS4.vdf");
        let text = include_str!("../../templates/gamepad.vdf");
        fs::write(&source, text).unwrap();
        let (doc, _) = update(&mapped(&source).unwrap(), 0, false, &backups, || true).unwrap();
        let selected = doc.path.unwrap();
        assert!(source.exists());
        let ns = dir.join("原始__NS.vdf");
        let saved = fs::read(&ns).unwrap();
        fs::remove_file(&ns).unwrap();
        assert!(archive_verified(&source, text, &selected, &backups).is_err());
        assert!(source.exists());
        fs::write(ns, saved).unwrap();
        fs::write(&source, format!("{text}\n")).unwrap();
        assert!(archive_verified(&source, text, &selected, &backups).is_err());
        assert!(source.exists());
        fs::write(&source, text).unwrap();
        archive_verified(&source, text, &selected, &backups).unwrap();
        assert!(!source.exists());
        use crate::catalog::snapshot;
        let snaps = snapshot::list(&backups, None);
        assert_eq!(snaps.len(), 1);
        assert!(snapshot::list(&backups, Some("123")).is_empty());
        let files = snapshot::files(&snaps[0].dir);
        assert_eq!(fs::read_to_string(&files[0]).unwrap(), text);
        let staged =
            crate::catalog::stage_restore(&snaps[0].dir, &files, &dir.parent().unwrap()).unwrap();
        for (path, plan) in staged {
            crate::catalog::restore_file(&path, plan, &backups).unwrap();
        }
        assert_eq!(fs::read_to_string(source).unwrap(), text);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn native_to_family_and_back() {
        let dir = std::env::temp_dir().join(format!(
            "sisr-roundtrip-{}-{}",
            std::process::id(),
            crate::version()
        ));
        fs::create_dir(&dir).unwrap();
        let backups = dir.join("backups");
        let src = dir.join("练习.vdf");
        let raw = include_str!("../../templates/gamepad.vdf");
        fs::write(&src, raw).unwrap();
        let native = mapped(&src).unwrap();
        let (mut doc, made) = update(&native, 2, false, &backups, || true).unwrap();
        assert!(made);
        assert_eq!(doc.file, "练习__NS.vdf");
        for (mode, key) in [(0, "Q"), (1, "W"), (2, "E")] {
            doc.profile = doc
                .profile
                .replace(0, 0, &format!("key_press {key}"))
                .unwrap();
            let expected = doc.profile.text.clone();
            let (next, added) = update(&doc, mode, true, &backups, || true).unwrap();
            assert!(!added);
            doc = next;
            for (tag, kind) in TYPES {
                let path = dir.join(format!("练习__{tag}.vdf"));
                let current = mapped(&path).unwrap();
                assert_eq!(current.profile.controller, kind);
                let data = vdf::read(&current.profile.text).unwrap();
                assert_eq!(data.text("title"), format!("练习__{tag}"));
                assert!(data.text("url").ends_with(&format!("/练习__{tag}")));
                let sections = |s: &str| {
                    vdf::read(s)
                        .unwrap()
                        .all("group")
                        .map(|entry| s[entry.span.clone()].to_owned())
                        .collect::<Vec<_>>()
                };
                assert_eq!(sections(&current.profile.text), sections(&expected));
            }
        }
        assert_eq!(fs::read_to_string(src).unwrap(), raw);
        assert_eq!(
            update(&native, 2, false, &backups, || true)
                .unwrap()
                .0
                .profile
                .text,
            doc.profile.text
        );
        let missing = dir.join("练习__Xbox.vdf");
        fs::remove_file(&missing).unwrap();
        assert!(update(&native, 0, false, &backups, || true).unwrap().1);
        assert_eq!(
            mapped(&missing).unwrap().profile.text,
            render(&doc.profile.text, &missing, TYPES[0].1).unwrap()
        );
        assert!(missing.is_file());
        fs::remove_dir_all(&dir).unwrap();
    }
}

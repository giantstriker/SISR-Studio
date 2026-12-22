use super::{batch, family_name, is_link, mapped, named};
use crate::{Editor, vdf};
use std::{
    fs,
    path::{Path, PathBuf},
};

type Family = [(&'static str, &'static str); 3];
pub(super) const TYPES: Family = [
    ("Xbox", "controller_xbox360"),
    ("PS", "controller_ps4"),
    ("NS", "controller_switch2_pro"),
];

// The suffix identifies the shared editor family, not the current USB model.
fn with_model(model: i32) -> Family {
    let mut family = TYPES;
    family[1].1 = match model {
        // Steam advertises a distinct Edge device ID but its layout uses PS5.
        2 | 3 => "controller_ps5",
        _ => "controller_ps4",
    };
    family
}

pub(super) fn types(game: bool) -> Family {
    with_model(if game { crate::ps::physical() } else { crate::ps::model() })
}

fn ps(kind: &str) -> bool {
    matches!(kind, "controller_ps4" | "controller_ps5" | "controller_ps5_edge")
}

pub(super) fn compatible(actual: &str, expected: &str) -> bool {
    actual == expected || (ps(actual) && ps(expected))
}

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

// Retarget in place without reserializing user commands, titles or nested keys.
pub(super) fn typed(source: &str, kind: &str) -> Result<String, String> {
    let root = vdf::read(source)?;
    if root.all("controller_type").count() > 1 {
        return Err("布局包含多个手柄类型，已保留原文件".into());
    }
    let mut text = source.to_owned();
    for entry in root.children.iter().rev() {
        if entry.name.eq_ignore_ascii_case("controller_type") {
            if entry.value.is_none() {
                return Err("手柄类型不是文本，已保留原文件".into());
            }
            text.replace_range(entry.span.clone(), &vdf::quote(kind));
        } else if entry.name.eq_ignore_ascii_case("controller_caps")
            && root.text("controller_type") != kind
        {
            if entry.value.is_none() {
                return Err("手柄能力字段不是文本，已保留原文件".into());
            }
            text.replace_range(entry.key_start..entry.span.end, "");
        }
    }
    if root.get("controller_type").is_none() {
        text.insert_str(
            root.span.start + 1,
            &format!("\n\t\"controller_type\"\t\"{kind}\"\n"),
        );
    }
    Ok(text)
}

pub(super) fn render(source: &str, path: &Path, kind: &str) -> Result<String, String> {
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("无效文件名")?;
    named::customize(&typed(source, kind)?, name, path)
}

// Ignore only the per-device metadata Studio generates. Comparing the original
// bytes also protects unknown settings and comments from sibling overwrites.
pub(super) fn shared_content(source: &str) -> Result<String, String> {
    let root = vdf::read(source)?;
    let mut body = source.to_owned();
    for entry in root.children.iter().rev() {
        if entry.value.is_some()
            && ["controller_type", "controller_caps", "url", "title"]
                .iter().any(|key| entry.name.eq_ignore_ascii_case(key))
        {
            body.replace_range(entry.key_start..entry.span.end, "");
        }
    }
    Ok(body)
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
    if dir.join(format!("{base}__PS4.vdf")).try_exists().map_err(|e| e.to_string())? {
        return Err("已有旧版 PS 布局，请先规范化或换一个名称".into());
    }
    if dir
        .join(format!("{base}.vdf"))
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        return Err("已有同名原生布局，请直接打开或换一个名称".into());
    }
    let game = dir.file_name().and_then(|s| s.to_str())
        .and_then(|s| s.parse().ok()).and_then(super::game_id).is_some();
    let kinds = types(game);
    for (i, (_, kind)) in kinds.iter().enumerate() {
        let path = path_for(dir, base, i as i32)?;
        let text = render(source, &path, kind)?;
        files.push((path, None, text));
    }
    if !current() {
        return Err("映射目标已改变".into());
    }
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    if is_link(dir) || !current() || types(game) != kinds {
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
    let kinds = types(game);
    update_as(
        ed,
        mode,
        kinds,
        false,
        &crate::desktop::backup_dir().join("session"),
        || super::is_current_layout(path, game) && types(game) == kinds,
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
    let kinds = types(game);
    let (doc, _) = update_as(ed, mode, kinds, true, backups, || {
        super::is_current_layout(path, game) && types(game) == kinds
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

fn update_as(
    ed: &Editor,
    mode: i32,
    kinds: Family,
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
    let kind = kinds[mode as usize].1;
    let same = |p: &Path| p.as_os_str().eq_ignore_ascii_case(src.as_os_str());
    let canonical = family.iter().any(|p| same(p));
    let legacy_ps = family_name::legacy_ps(stem);
    let alias = dir.join(format!("{base}__PS4.vdf"));
    let mut old_ps = None;
    if legacy_ps {
        if !ps(&ed.profile.controller) {
            return Err("旧版 PS 布局与文件中的手柄类型不符".into());
        }
        if family[1].try_exists().map_err(|e| e.to_string())?
            && shared_content(&mapped(&family[1])?.base)? != shared_content(&ed.base)?
        {
            return Err("新版与旧版 PS 布局内容不同，请先在配置备份中规范化".into());
        }
    } else if !family[1].try_exists().map_err(|e| e.to_string())?
        && alias.try_exists().map_err(|e| e.to_string())?
    {
        let doc = mapped(&alias)?;
        if !ps(&doc.profile.controller) || saving {
            return Err("检测到旧版 PS 布局，请先在配置备份中规范化".into());
        }
        old_ps = Some(doc.base);
    }
    let mut changes = Vec::new();
    let mut created = false;
    let mut ready = None;
    // Switching between complete layouts only parses the selected document.
    // Steam can edit siblings independently; only an actual save synchronizes them.
    if saving || !family.iter().all(|path| path.is_file()) {
        let mut files = Vec::new();
        for (path, (_, kind)) in family.iter().zip(kinds) {
            let old = if path.try_exists().map_err(|e| e.to_string())? {
                let doc = mapped(path)?;
                if (!saving || !same(path)) && !compatible(&doc.profile.controller, kind) {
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
        let latest = if !canonical && !legacy_ps && !saving {
            files
                .iter()
                .filter_map(|(p, old, _)| old.as_ref().map(|text| (p, text)))
                .max_by_key(|(p, _)| p.metadata().and_then(|m| m.modified()).ok())
                .map(|(_, text)| text.clone())
        } else {
            None
        };
        let source = latest.as_deref().unwrap_or(&ed.profile.text);
        let mut baseline = None;
        for (path, old, kind) in files {
            let text = if !saving && let Some(existing) = old.as_deref() {
                if path != selected || mode != 1 {
                    continue;
                }
                // Repair missing siblings and retarget the selected PS file
                // in the same checked publication, preserving its own edits.
                if vdf::read(existing)?.text("controller_type") == kind {
                    continue;
                }
                typed(existing, kind)?
            } else if path == &family[1] && let Some(original) = old_ps.as_deref() {
                render(original, path, kind)?
            } else {
                render(source, path, kind)?
            };
            if old.as_ref() != Some(&text) {
                if saving && (canonical || legacy_ps) && !same(path) && let Some(existing) = old.as_deref() {
                    if baseline.is_none() {
                        baseline = Some(shared_content(&ed.base)?);
                    }
                    let prior = shared_content(existing)?;
                    if baseline.as_ref() != Some(&prior) && prior != shared_content(&text)? {
                        return Err(format!("{} 的映射有独立修改，已暂停保存。请另存副本。", path.display()));
                    }
                }
                changes.push((path.to_owned(), old, text));
            }
        }
    } else if mode == 1 {
        let ps_doc = mapped(selected)?;
        if !ps(&ps_doc.profile.controller) {
            return Err(format!("{} 的手柄类型冲突，未应用", ps_doc.file));
        }
        if ps_doc.profile.controller == kind {
            ready = Some(ps_doc);
        } else {
            // A model change edits only the PS document. Never synthesize
            // it from the Xbox/NS file when Steam has edited PS separately.
            let text = typed(&ps_doc.base, kind)?;
            changes.push((selected.clone(), Some(ps_doc.base), text));
        }
    }
    if !current() || is_link(src) || fs::read_to_string(src).map_err(|e| e.to_string())? != ed.base
    {
        return Err("源布局或映射目标发生变化，已暂停同步".into());
    }
    if !changes.is_empty() {
        if let Some(expected) = old_ps {
            changes.push((alias, Some(expected.clone()), expected));
        }
        changes.sort_by_key(|(p, _, _)| p == selected);
        if saving {
            batch::commit(changes, backups)?;
        } else {
            batch::commit_transient(changes, backups)?;
        }
    }
    let mut next = match ready {
        Some(doc) => doc,
        None => mapped(selected)?,
    };
    if next.profile.controller != kind {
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
            || !compatible(&mapped(&path)?.profile.controller, kind)
        {
            return Err("三种手柄布局校验失败，保留原件".into());
        }
    }
    if !found {
        return Err("已应用的布局不属于当前配置组".into());
    }
    super::snapshot::archive_original(src, expected, backups, Some(selected))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn update(
        ed: &Editor,
        mode: i32,
        saving: bool,
        backups: &Path,
        current: impl Fn() -> bool,
    ) -> Result<(Editor, bool), String> {
        update_as(ed, mode, TYPES, saving, backups, current)
    }

    #[test]
    fn ps_models_share_one_file_and_keep_independent_bindings() {
        let dir = std::env::temp_dir().join(format!(
            "sisr-ps-model-{}-{}", std::process::id(), crate::version()
        ));
        fs::create_dir(&dir).unwrap();
        let backups = dir.join("backups");
        let raw = include_str!("../../templates/gamepad.vdf");
        let paths = [0, 1, 2].map(|i| path_for(&dir, "测试", i).unwrap());
        for (path, (_, kind)) in paths.iter().zip(TYPES) {
            fs::write(path, render(raw, path, kind).unwrap()).unwrap();
        }
        let xbox = mapped(&paths[0]).unwrap();
        let ns = fs::read(&paths[2]).unwrap();
        let ps = mapped(&paths[1]).unwrap().profile.replace(0, 0, "key_press Q").unwrap();
        let extra = r#""future" { "controller_type" "controller_ps4" "unknown" "keep" }"#;
        let mut original = ps.text;
        let start = vdf::read(&original).unwrap().span.start + 1;
        original.insert_str(start, &format!("\n{extra}\n"));
        fs::write(&paths[1], &original).unwrap();
        assert!(update_as(&xbox, 1, with_model(3), false, &backups, || false).is_err());
        assert_eq!(fs::read_to_string(&paths[1]).unwrap(), original);
        for (model, kind) in [
            (2, "controller_ps5"), (3, "controller_ps5"), (1, "controller_ps4"),
        ] {
            let (doc, created) = update_as(&xbox, 1, with_model(model), false, &backups, || true).unwrap();
            assert!(!created);
            assert_eq!(doc.path.as_ref(), Some(&paths[1]));
            assert_eq!(doc.file, "测试__PS.vdf");
            assert_eq!(doc.profile.controller, kind);
            assert!(doc.base.contains(extra) && doc.base.contains("key_press Q"));
            assert!(vdf::read(&doc.base).unwrap().get("controller_caps").is_none());
            assert_eq!(fs::read_to_string(&paths[0]).unwrap(), xbox.base);
            assert_eq!(fs::read(&paths[2]).unwrap(), ns);
        }
        assert!(!dir.join("测试__PS5.vdf").exists());
        assert!(!dir.join("测试__PS4.vdf").exists());
        assert!(super::super::children(&backups).is_empty());
        let mut draft = xbox;
        draft.profile = draft.profile.replace(0, 0, "key_press W").unwrap();
        let before = paths.each_ref().map(|path| fs::read(path).unwrap());
        assert!(update_as(&draft, 0, with_model(3), true, &backups, || true).is_err());
        assert_eq!(before, paths.each_ref().map(|path| fs::read(path).unwrap()));
        let stale = mapped(&paths[1]).unwrap();
        fs::write(&paths[1], format!("{}\n", stale.base)).unwrap();
        assert!(update_as(&stale, 1, with_model(2), false, &backups, || true).is_err());
        assert_eq!(fs::read_to_string(&paths[1]).unwrap(), format!("{}\n", stale.base));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn ps_retarget_rejects_conflicting_type_fields() {
        let duplicate = r#"controller_mappings { controller_type controller_ps4 controller_type controller_ps5 }"#;
        assert!(typed(duplicate, "controller_ps5").is_err());
        assert!(!compatible("controller_ps5_clone", "controller_ps4"));
        assert!(!compatible("controller_ps5_edge", "controller_xbox360"));
        assert_eq!(with_model(2), with_model(3));
        assert_eq!(with_model(3)[1].1, "controller_ps5");
        assert!(compatible("controller_ps5_edge", "controller_ps5"));
    }

    #[test]
    fn incomplete_edge_family_repairs_and_saves_in_three_files() {
        let dir = std::env::temp_dir().join(format!(
            "sisr-ps-repair-{}-{}", std::process::id(), crate::version()
        ));
        fs::create_dir(&dir).unwrap();
        let backups = dir.join("backups");
        let raw = include_str!("../../templates/gamepad.vdf");
        let path = path_for(&dir, "PS 训练", 1).unwrap();
        fs::write(&path, render(raw, &path, "controller_ps4").unwrap()).unwrap();
        let ds4 = mapped(&path).unwrap();
        let (mut edge, added) = update_as(&ds4, 1, with_model(3), false, &backups, || true).unwrap();
        assert!(added);
        assert_eq!(edge.profile.controller, "controller_ps5");
        edge.profile = edge.profile.replace(0, 0, "key_press W").unwrap();
        let (ds5, added) = update_as(&edge, 1, with_model(2), true, &backups, || true).unwrap();
        assert!(!added);
        assert_eq!(ds5.profile.controller, "controller_ps5");
        assert_eq!(ds5.path.as_ref(), Some(&path));
        for (i, (_, kind)) in with_model(2).iter().enumerate() {
            let file = path_for(&dir, "PS 训练", i as i32).unwrap();
            let doc = mapped(&file).unwrap();
            assert_eq!(doc.profile.controller, *kind);
            assert!(doc.base.contains("key_press W"));
        }
        fs::remove_dir_all(dir).unwrap();
    }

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

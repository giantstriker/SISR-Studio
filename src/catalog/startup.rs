//! Startup migration never writes an existing VDF. Steam may still report the
//! old URL after a move, so remember exact source-to-family associations.
use super::{
    batch, family_name, game_id, is_link, mapped, named,
    output::{compatible, path_for, render, shared_content, types},
    snapshot,
};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub struct Report {
    moves: HashMap<PathBuf, (usize, Vec<PathBuf>)>,
    backups: Option<PathBuf>,
    pub created: usize,
    suppressed: usize,
    pub errors: Vec<String>,
}

impl Report {
    pub fn merge_moves(&mut self, other: Self) {
        self.moves.extend(other.moves);
        if other.backups.is_some() {
            self.backups = other.backups;
        }
    }
    pub fn replacement(&self, old: &Path, mode: i32) -> Option<PathBuf> {
        self.moves
            .iter()
            .find(|(src, _)| {
                src.components()
                    .map(|c| c.as_os_str().to_ascii_lowercase())
                    .eq(old.components().map(|c| c.as_os_str().to_ascii_lowercase()))
            })
            .and_then(|(_, (_, files))| files.get(mode as usize))
            .cloned()
    }
    pub fn summary(&self) -> String {
        self.message()
            .unwrap_or_else(|| "所有布局均已规范化，无需更改".into())
    }
    pub fn preferred(&self, old: PathBuf) -> PathBuf {
        self.moves
            .get(&old)
            .map(|(i, paths)| paths[*i].clone())
            .unwrap_or(old)
    }
    pub fn redirect(&self, dir: &Path, stem: &str, mode: i32) -> Option<PathBuf> {
        if let Some((_, (_, paths))) = self.moves.iter().find(|(old, _)| {
            old.parent().is_some_and(|p| p.as_os_str().eq_ignore_ascii_case(dir.as_os_str()))
                && old
                    .file_stem()
                    .is_some_and(|s| s.to_string_lossy().to_lowercase() == stem.to_lowercase())
        }) {
            return paths.get(mode as usize).cloned();
        }
        // Steam can still report the old URL on later launches. Resolve a
        // numbered conflict using the archived original's own account record.
        if !family_name::legacy_ps(stem) || named::stem(stem).ok()? != stem || is_link(dir) {
            return None;
        }
        let prior = self.backups.as_deref()
            .and_then(|backups| snapshot::ps_target(backups, dir, stem));
        let base = prior.as_deref().unwrap_or_else(|| family_name::base(stem));
        let target = path_for(dir, base, mode).ok()?;
        target.is_file().then_some(target)
    }
    pub fn message(&self) -> Option<String> {
        if self.moves.is_empty()
            && self.suppressed == 0
            && self.errors.is_empty()
            && self.created == 0
        {
            return None;
        }
        let mut msg = format!(
            "已补齐 {} 份手柄布局，已归档 {} 份原件",
            self.created,
            self.moves.len() + self.suppressed
        );
        if let Some(first) = self.errors.first() {
            msg.push_str(&format!(" · {} 项未处理 · {}", self.errors.len(), first));
        }
        Some(msg)
    }
}

pub fn run() -> Report {
    let Some(root) = super::apps() else {
        return Report::default();
    };
    let studio = crate::shortcut::layout_folder();
    migrate(&root, &studio, &crate::desktop::backup_dir(), || {
        super::apps().as_ref() == Some(&root)
    })
}

pub fn manual(backups: &Path) -> Result<Report, String> {
    let root = super::apps().ok_or("请先登录 Steam 后再规范化布局")?;
    fs::read_dir(&root).map_err(|e| format!("无法读取 Steam 布局目录 · {e}"))?;
    let studio = crate::shortcut::layout_folder();
    Ok(migrate(&root, &studio, backups, || {
        super::apps().as_ref() == Some(&root)
    }))
}
fn migrate(root: &Path, studio: &str, backups: &Path, current: impl Fn() -> bool) -> Report {
    let mut report = Report::default();
    if !root.exists() {
        return report;
    }
    if is_link(root) || is_link(backups) || backups.starts_with(root) {
        report.errors.push("请检查布局和备份路径".into());
        return report;
    }
    report.backups = Some(backups.to_owned());
    let mut dirs = super::children(root);
    dirs.sort();
    for dir in dirs {
        let Some(folder) = dir.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !dir.is_dir()
            || !(folder.eq_ignore_ascii_case(studio)
                || folder.parse::<u32>().ok().and_then(game_id).as_deref() == Some(folder))
        {
            continue;
        }
        if let Err(err) = fs::read_dir(&dir) {
            report.errors.push(format!("{folder} · {err}"));
            continue;
        }
        let mut paths = super::children(&dir);
        // Process legacy files first, then repair any incomplete typed families.
        paths.sort_by_key(|p| {
            let name = p.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
            let rank = if family_name::legacy_ps(name) { 0 }
                else if family_name::canonical(name).is_none() { 1 } else { 2 };
            (rank, p.clone())
        });
        let mut checked = std::collections::HashSet::new();
        for path in paths {
            if !path.is_file()
                || !path
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("vdf"))
            {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let base = family_name::base(stem);
            let canonical = family_name::canonical(stem);
            let legacy_ps = family_name::legacy_ps(stem);
            if canonical.is_some() && !checked.insert(base.to_lowercase()) {
                continue;
            }
            if !current() {
                report.errors.push("Steam 账号已切换".into());
                return report;
            }
            let result = (|| -> Result<(), String> {
                named::stem(base)?;
                let doc = mapped(&path)?;
                if canonical.is_none()
                    && super::removal::already_deleted(&path, &doc.base, backups)
                    && current()
                {
                    snapshot::archive_original(&path, &doc.base, backups, None)?;
                    report.suppressed += 1;
                    return Ok(());
                }
                if legacy_ps && !compatible(&doc.profile.controller, "controller_ps4") {
                    return Err("旧版 PS 文件的手柄类型不匹配，已保留原件".into());
                }
                let mode = canonical.unwrap_or_else(|| {
                    let ty = doc.profile.controller.as_str();
                    if ty.contains("switch") {
                        2
                    } else if ty.contains("xbox") {
                        0
                    } else {
                        1
                    }
                });
                let mut index = 0;
                let (family, changes, expected) = 'candidates: loop {
                    index += 1;
                    if index > 999 {
                        return Err("找不到可用的布局名称".into());
                    }
                    let candidate = if index == 1 {
                        base.to_owned()
                    } else {
                        format!("{base} ({index})")
                    };
                    if index > 1
                        && (dir.join(format!("{candidate}.vdf")).try_exists().map_err(|e| e.to_string())?
                            || dir.join(format!("{candidate}__PS4.vdf")).try_exists().map_err(|e| e.to_string())?)
                    {
                        continue;
                    }
                    let family = (0..3)
                        .map(|i| path_for(&dir, &candidate, i))
                        .collect::<Result<Vec<_>, _>>()?;
                    if canonical.is_some() && family.iter().all(|p| p.is_file()) {
                        return Ok(());
                    }
                    let mut changes = vec![];
                    let mut expected = vec![];
                    let kinds = types(!folder.eq_ignore_ascii_case(studio));
                    for (dest, (_, kind)) in family.iter().zip(kinds) {
                        if dest.try_exists().map_err(|e| e.to_string())? {
                            let existing = mapped(dest)?;
                            let actual = existing.profile.controller.as_str();
                            // Legacy PS files used to be independent members of
                            // a family. Keep each Xbox/NS sibling's own edits.
                            let compatible_content = if legacy_ps && index == 1 && dest != &family[1] {
                                true
                            } else {
                                let text = render(&doc.base, dest, actual)?;
                                existing.base == text || render(&existing.base, dest, actual)? == text
                                    || (dest == &family[1] && shared_content(&existing.base)? == shared_content(&text)?)
                            };
                            if !compatible(actual, kind) || !compatible_content {
                                if canonical.is_some() {
                                    return Err("同组文件有差异，未覆盖".into());
                                }
                                continue 'candidates;
                            }
                            expected.push(existing.base);
                        } else {
                            let text = render(&doc.base, dest, kind)?;
                            changes.push((dest.clone(), None, text.clone()));
                            expected.push(text);
                        }
                    }
                    break (family, changes, expected);
                };
                if !current() || fs::read_to_string(&path).ok().as_ref() != Some(&doc.base) {
                    return Err("源文件或账号已改变".into());
                }
                let count = changes.len();
                if count > 0 {
                    batch::commit(changes, &backups.join("session"))?;
                    report.created += count;
                }
                for (dest, text) in family.iter().zip(expected) {
                    if mapped(dest)?.base != text {
                        return Err("新布局校验失败".into());
                    }
                }
                if canonical.is_none() {
                    if !current() {
                        return Err("账号已改变".into());
                    }
                    snapshot::archive_original(&path, &doc.base, backups, Some(&family[mode as usize]))?;
                    report.moves.insert(path.clone(), (mode as usize, family));
                }
                Ok(())
            })();
            if let Err(e) = result {
                report.errors.push(format!("{folder}/{stem} · {e}"))
            }
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sandbox() -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "startup-{}-{}",
            std::process::id(),
            crate::version()
        ));
        fs::create_dir(&p).unwrap();
        p
    }
    #[test]
    fn ps4_alias_keeps_siblings_and_redirects_a_numbered_conflict_after_restart() {
        let tmp = sandbox();
        let root = tmp.join("123/config");
        let dir = root.join("730");
        let backups = tmp.join("Backups");
        fs::create_dir_all(&dir).unwrap();
        let old = dir.join("训练__PS4.vdf");
        let ps = dir.join("训练__PS.vdf");
        let xbox = dir.join("训练__Xbox.vdf");
        let ns = dir.join("训练__NS.vdf");
        let gamepad = include_str!("../../templates/gamepad.vdf");
        let fps = include_str!("../../templates/keyboard-mouse-fps.vdf");
        let original = render(gamepad, &old, "controller_ps4").unwrap();
        let separate = render(fps, &xbox, "controller_xbox360").unwrap();
        fs::write(&old, &original).unwrap();
        fs::write(&xbox, &separate).unwrap();
        fs::write(&ns, render(gamepad, &ns, "controller_switch2_pro").unwrap()).unwrap();
        let report = migrate(&root, "sisrstudio", &backups, || true);
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert_eq!((report.created, report.moves.len()), (1, 1));
        assert_eq!(report.preferred(old.clone()), ps);
        assert_eq!(report.redirect(&dir, "训练__ps4", 2), Some(ns));
        assert_eq!(fs::read_to_string(&xbox).unwrap(), separate);
        assert!(!old.exists());
        let canonical = fs::read_to_string(&ps).unwrap();
        let doc = crate::vdf::read(&canonical).unwrap();
        assert_eq!(doc.text("title"), "训练__PS");
        assert!(doc.text("url").ends_with("/训练__PS"));
        fs::write(&old, &original).unwrap();
        let duplicate = migrate(&root, "sisrstudio", &backups, || true);
        assert_eq!(duplicate.created, 0);
        assert_eq!(duplicate.preferred(old.clone()), ps);
        fs::write(&old, render(fps, &old, "controller_ps4").unwrap()).unwrap();
        let conflict = migrate(&root, "sisrstudio", &backups, || true);
        assert!(conflict.errors.is_empty(), "{:?}", conflict.errors);
        let numbered = dir.join("训练 (2)__PS.vdf");
        assert_eq!(conflict.replacement(&old, 1), Some(numbered.clone()));
        assert_eq!(fs::read_to_string(&ps).unwrap(), canonical);
        assert!(!old.exists());
        let next = migrate(&root, "sisrstudio", &backups, || true);
        assert!(next.message().is_none(), "{:?}", next.errors);
        assert_eq!(next.redirect(&dir, "训练__ps4", 1), Some(numbered));
        assert_eq!(next.redirect(&dir, "训练__PS4", 0), Some(dir.join("训练 (2)__Xbox.vdf")));
        assert!(next.redirect(&dir, "../训练__PS4", 1).is_none());
        fs::remove_dir_all(tmp).unwrap();
    }
    #[test]
    fn startup_scope_repeat_conflict() {
        let tmp = sandbox();
        let root = tmp.join("123/config");
        let dest = tmp.join("Backups");
        let raw = include_str!("../../templates/gamepad.vdf");
        for folder in ["sisrstudio", "730", "769", "steaminput studio", "backup"] {
            let dir = root.join(folder);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("测试.vdf"), raw).unwrap();
        }
        let old = root.join("730/测试.vdf");
        let r = migrate(&root, "sisrstudio", &dest, || true);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        assert_eq!((r.created, r.moves.len()), (6, 2));
        assert_eq!(r.preferred(old.clone()), root.join("730/测试__PS.vdf"));
        assert_eq!(
            r.redirect(&root.join("730"), "测试", 0),
            Some(root.join("730/测试__Xbox.vdf"))
        );
        for folder in ["769", "steaminput studio", "backup"] {
            assert!(root.join(folder).join("测试.vdf").exists());
        }
        assert!(
            migrate(&root, "sisrstudio", &dest, || true)
                .message()
                .is_none()
        );
        fs::write(&old, include_str!("../../templates/keyboard-mouse-fps.vdf")).unwrap();
        let r = migrate(&root, "sisrstudio", &dest, || true);
        assert!(r.errors.is_empty());
        assert!(!old.exists());
        assert_eq!(r.preferred(old.clone()), root.join("730/测试 (2)__PS.vdf"));
        let mut history = Report::default();
        history.merge_moves(r);
        history.merge_moves(migrate(&root, "sisrstudio", &dest, || true));
        assert_eq!(
            history.replacement(&old, 2),
            Some(root.join("730/测试 (2)__NS.vdf"))
        );
        assert_eq!(snapshot::list(&dest, None).len(), 3);
        assert!(
            migrate(&root, "sisrstudio", &dest, || true)
                .message()
                .is_none()
        );
        fs::remove_dir_all(tmp).unwrap();
    }
    #[test]
    fn startup_local_fixture() {
        let Ok(input) = std::env::var("STUDIO_TEST_LAYOUT_COPIES") else {
            return;
        };
        let tmp = sandbox();
        let root = tmp.join("123/config");
        let dest = tmp.join("Backups");
        for dir in super::super::children(Path::new(&input)) {
            if !dir.is_dir() {
                continue;
            }
            let target = root.join(dir.file_name().unwrap());
            fs::create_dir_all(&target).unwrap();
            for path in super::super::children(&dir) {
                if path.is_file()
                    && path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("vdf"))
                {
                    fs::copy(&path, target.join(path.file_name().unwrap())).unwrap();
                }
            }
        }
        let first = migrate(&root, "sisrstudio", &dest, || true);
        let next = migrate(&root, "sisrstudio", &dest, || true);
        println!(
            "created={} moved={} errors={:?} second={:?}",
            first.created,
            first.moves.len(),
            first.errors,
            next.message()
        );
        assert_eq!(snapshot::list(&dest, None).len(), first.moves.len());
        assert_eq!((next.created, next.moves.len()), (0, 0));
        fs::remove_dir_all(tmp).unwrap();
    }
}

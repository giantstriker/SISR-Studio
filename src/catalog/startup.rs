//! Startup migration never writes an existing VDF. Steam may still report the
//! old URL after a move, so remember exact source-to-family associations.
use super::{
    batch, family_name, game_id, is_link, mapped, named,
    output::{TYPES, path_for, render},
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
    pub created: usize,
    suppressed: usize,
    pub errors: Vec<String>,
}

impl Report {
    pub fn merge_moves(&mut self, other: Self) {
        self.moves.extend(other.moves);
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
        let (_, (_, paths)) = self.moves.iter().find(|(old, _)| {
            old.parent() == Some(dir)
                && old
                    .file_stem()
                    .is_some_and(|s| s.to_string_lossy().to_lowercase() == stem)
        })?;
        paths.get(mode as usize).cloned()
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
            (
                p.file_stem()
                    .and_then(|s| s.to_str())
                    .and_then(family_name::canonical)
                    .is_some(),
                p.clone(),
            )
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
                    snapshot::archive_original(&path, &doc.base, backups)?;
                    report.suppressed += 1;
                    return Ok(());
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
                        && dir
                            .join(format!("{candidate}.vdf"))
                            .try_exists()
                            .map_err(|e| e.to_string())?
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
                    for (dest, (_, kind)) in family.iter().zip(TYPES) {
                        let text = render(&doc.base, dest, kind)?;
                        if dest.try_exists().map_err(|e| e.to_string())? {
                            let existing = mapped(dest)?;
                            if existing.profile.controller != kind
                                || (existing.base != text
                                    && render(&existing.base, dest, kind)? != text)
                            {
                                if canonical.is_some() {
                                    return Err("同组文件有差异，未覆盖".into());
                                }
                                continue 'candidates;
                            }
                            expected.push(existing.base);
                        } else {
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
                    snapshot::archive_original(&path, &doc.base, backups)?;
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
        assert_eq!(r.preferred(old.clone()), root.join("730/测试__PS4.vdf"));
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
        assert_eq!(r.preferred(old.clone()), root.join("730/测试 (2)__PS4.vdf"));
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

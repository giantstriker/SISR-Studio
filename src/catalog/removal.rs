use super::{batch, family_name, is_link, mapped, output, snapshot};
use std::path::{Path, PathBuf};

#[derive(PartialEq)]
pub struct Plan {
    pub entries: Vec<(PathBuf, String)>,
}

impl Plan {
    pub fn prepare(path: &Path, snapshot: bool) -> Result<Self, String> {
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("布局名称无效")?;
        let mut entries = vec![(path.to_owned(), mapped(path)?.base)];
        if !snapshot && let Some(selected) = family_name::canonical(stem) {
            let dir = path.parent().ok_or("布局目录无效")?;
            for mode in 0..3 {
                if mode == selected {
                    continue;
                }
                let sibling = output::path_for(dir, family_name::base(stem), mode)?;
                if sibling.try_exists().map_err(|e| e.to_string())? {
                    let original = mapped(&sibling)?.base;
                    entries.push((sibling, original));
                }
            }
        }
        Ok(Self { entries })
    }
    pub fn contains(&self, path: &Path) -> bool {
        self.entries
            .iter()
            .any(|(p, _)| p.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
    }
    pub fn execute(&self, root: &Path, backups: &Path, snap: Option<&Path>) -> Result<(), String> {
        let path = &self.entries.first().ok_or("未选中布局")?.0;
        let dir = path.parent().ok_or("无效布局目录")?;
        if self != &Self::prepare(path, snap.is_some())? {
            return Err("布局内容或数量已改变，请重新确认删除".into());
        }
        if snap.is_some() {
            snapshot::trash(root, backups, snap, path)?;
            return Ok(());
        }
        if dir.parent() != Some(root)
            || is_link(dir)
            || is_link(root)
            || is_link(backups)
            || backups.starts_with(root)
        {
            return Err("账号或布局目录已改变，取消删除".into());
        }
        let account = root
            .parent()
            .and_then(Path::file_name)
            .and_then(|n| n.to_str())
            .ok_or("账号无效")?;
        if account.parse::<u32>().is_err() {
            return Err("账号无效".into());
        }
        let (folder, ms) = snapshot::reserve(&backups.join("Deleted"))?;
        let dest = folder.join(dir.file_name().ok_or("应用目录无效")?);
        let meta = serde_json::json!({"format":1,"files":self.entries.len(),"source":crate::PRODUCT_NAME,"account":account,"created_ms":ms,"deleted":true});
        snapshot::write_new(&folder.join("meta.json"), &meta.to_string())?;
        batch::archive_group(&self.entries, &dest)
    }
}

// A leftover, identical legacy source must not recreate the group on startup.
// Later imports and restored files remain eligible for normal conversion.
pub(super) fn already_deleted(src: &Path, text: &str, backups: &Path) -> bool {
    let Some(dir) = src.parent() else {
        return false;
    };
    let Some(folder) = dir.file_name() else {
        return false;
    };
    let Some(account) = dir
        .parent()
        .and_then(Path::parent)
        .and_then(Path::file_name)
        .and_then(|s| s.to_str())
    else {
        return false;
    };
    let Some(stem) = src.file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    let Ok(modified) = src.metadata().and_then(|m| m.modified()) else {
        return false;
    };
    let Ok(age) = modified.duration_since(std::time::UNIX_EPOCH) else {
        return false;
    };
    let deleted = backups.join("Deleted");
    if is_link(&deleted) {
        return false;
    }
    super::children(&deleted).into_iter().any(|snap| {
        let Some(meta) = snapshot::manifest(&snap) else {
            return false;
        };
        if meta["deleted"] != true
            || meta["account"] != account
            || (meta["created_ms"].as_u64().unwrap_or(0) as u128) < age.as_millis()
        {
            return false;
        }
        let archived = snap.join(folder);
        if is_link(&archived) {
            return false;
        }
        (0..3).any(|mode| {
            let Ok(dest) = output::path_for(dir, family_name::base(stem), mode) else {
                return false;
            };
            let Ok(doc) = mapped(&archived.join(dest.file_name().unwrap())) else {
                return false;
            };
            let kind = output::TYPES[mode as usize].1;
            output::render(text, &dest, kind).is_ok_and(|expected| {
                output::render(&doc.base, &dest, kind).is_ok_and(|s| s == expected)
            })
        })
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn delete_only_exact_group_then_restore() {
        let tmp = std::env::temp_dir().join(format!(
            "sisr-trash-{}-{}",
            std::process::id(),
            crate::version()
        ));
        fs::create_dir(&tmp).unwrap();
        let root = tmp.join("123/config");
        let dir = root.join("730");
        let backups = tmp.join("Backups");
        let raw = include_str!("../../templates/gamepad.vdf");
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir(root.join("440")).unwrap();
        let untouched = [
            dir.join("练习 (2)__PS4.vdf"),
            dir.join("练习.vdf"),
            root.join("440/练习__PS4.vdf"),
        ];
        for p in &untouched {
            fs::write(p, raw).unwrap()
        }
        let ps = dir.join("练习__PS4.vdf");
        fs::write(&ps, raw).unwrap();
        let stale = Plan::prepare(&ps, false).unwrap();
        for mode in [0, 2] {
            let path = output::path_for(&dir, "练习", mode).unwrap();
            fs::write(
                &path,
                output::render(raw, &path, output::TYPES[mode as usize].1).unwrap(),
            )
            .unwrap();
        }
        assert!(stale.execute(&root, &backups, None).is_err());
        let plan = Plan::prepare(&ps, false).unwrap();
        assert_eq!(plan.entries.len(), 3);
        assert_eq!(Plan::prepare(&ps, true).unwrap().entries.len(), 1);
        fs::write(&ps, format!("{raw}\n")).unwrap();
        assert!(plan.execute(&root, &backups, None).is_err());
        fs::write(&ps, raw).unwrap();
        plan.execute(&root, &backups, None).unwrap();
        assert!(plan.entries.iter().all(|(p, _)| !p.exists()));
        assert!(untouched.iter().all(|p| p.exists()));
        assert!(already_deleted(&untouched[1], raw, &backups));
        assert!(!already_deleted(
            &untouched[1],
            include_str!("../../templates/keyboard-mouse-fps.vdf"),
            &backups
        ));
        let snapshots = snapshot::list(&backups, None);
        assert_eq!(snapshots.len(), 1);
        let snap = &snapshots[0].dir;
        let files = snapshot::files(snap);
        assert_eq!(files.len(), 3);
        for (p, doc) in crate::catalog::stage_restore(snap, &files, &root).unwrap() {
            crate::catalog::restore_file(&p, doc, &backups).unwrap();
        }
        assert!(
            plan.entries
                .iter()
                .all(|(p, text)| fs::read_to_string(p).unwrap() == *text)
        );
        fs::remove_dir_all(tmp).unwrap();
    }
}

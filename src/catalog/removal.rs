use super::{batch, mapped, snapshot};
use std::path::{Path, PathBuf};

#[derive(PartialEq)]
pub struct Plan {
    pub entries: [(PathBuf, String); 1],
}

impl Plan {
    // An old suffix is just part of this filename. Do not enumerate,
    // open or delete siblings, even if all three old outputs still exist.
    pub fn prepare(path: &Path, _snapshot: bool) -> Result<Self, String> {
        if !snapshot::safe_path(path) {
            return Err("布局路径无效或包含链接".into());
        }
        Ok(Self {
            entries: [(path.to_owned(), mapped(path)?.base)],
        })
    }
    pub fn contains(&self, path: &Path) -> bool {
        self.entries
            .iter()
            .any(|(p, _)| p.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
    }
    pub fn execute(
        &self,
        root: &Path,
        backups: &Path,
        snap: Option<&Path>,
        keep: i32,
    ) -> Result<Option<String>, String> {
        let (path, expected) = &self.entries[0];
        let dir = path.parent().ok_or("无效布局目录")?;
        if self != &Self::prepare(path, snap.is_some())? {
            return Err("布局内容已改变，请重新确认删除".into());
        }
        if snap.is_some() {
            snapshot::trash(root, backups, snap, path)?;
            return Ok(None);
        }
        if dir.parent() != Some(root) || !snapshot::safe_path(backups) || backups.starts_with(root)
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
        let dest = snapshot::deleted_file(&folder, dir, account, ms)?;
        batch::archive(
            path,
            expected,
            &dest.join(path.file_name().ok_or("文件名无效")?),
        )?;
        // The deletion has committed. A rotation failure must not leave the
        // editor believing the live layout still exists.
        Ok(
            snapshot::retain(backups, account, keep, snapshot::Category::Deleted)
                .err()
                .map(|e| format!("布局已删除，旧删除备份未能全部归档 · {e}")),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn deletion_addresses_only_one_exact_filename_in_every_mode() {
        let tmp = std::env::temp_dir().join(format!(
            "sisr-trash-{}-{}",
            std::process::id(),
            crate::version()
        ));
        let root = tmp.join("123/config");
        let dir = root.join("730");
        let backups = tmp.join("Backups");
        let raw = include_str!("../../templates/gamepad.vdf");
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir(root.join("440")).unwrap();
        let names = [
            "练习__PS.vdf",
            "练习__NS.vdf",
            "练习__Xbox.vdf",
            "练习__PS4.vdf",
            "练习.vdf",
        ];
        for name in names {
            fs::write(dir.join(name), raw).unwrap();
        }
        let other = root.join("440/练习__PS.vdf");
        fs::write(&other, raw).unwrap();
        for name in names {
            let path = dir.join(name);
            let plan = Plan::prepare(&path, false).unwrap();
            assert_eq!(plan.entries.len(), 1);
            assert!(plan.contains(&path));
            assert!(!plan.contains(&other));
            for sibling in names.into_iter().filter(|other| *other != name) {
                assert!(!plan.contains(&dir.join(sibling)));
            }
            fs::write(&path, format!("{raw}\n")).unwrap();
            assert!(plan.execute(&root, &backups, None, 30).is_err());
            fs::write(&path, raw).unwrap();
            assert_eq!(plan.execute(&root, &backups, None, 30).unwrap(), None);
            assert!(!path.exists());
            assert_eq!(fs::read_to_string(&other).unwrap(), raw);
            for sibling in names.into_iter().filter(|other| *other != name) {
                assert_eq!(fs::read_to_string(dir.join(sibling)).unwrap(), raw);
            }
            let snap = snapshot::list(&backups, None)
                .into_iter()
                .find(|snap| {
                    snapshot::files(&snap.dir)
                        .iter()
                        .any(|file| file.file_name() == path.file_name())
                })
                .unwrap();
            let files = snapshot::files(&snap.dir);
            assert_eq!(files.len(), 1);
            assert_eq!(
                snapshot::folder_id(&snap.dir, &files[0]).as_deref(),
                Some("730")
            );
            let plans = crate::catalog::stage_restore(&snap.dir, &files, &root).unwrap();
            for (target, restore) in plans {
                assert_eq!(target, path);
                crate::catalog::restore_file(&target, restore, &backups).unwrap();
            }
            assert_eq!(fs::read_to_string(&path).unwrap(), raw);
        }
        snapshot::retain(&backups, "123", 1, snapshot::Category::Deleted).unwrap();
        assert_eq!(snapshot::list(&backups, None).len(), 1);
        assert_eq!(
            fs::read_dir(backups.join("Archive/Deleted"))
                .unwrap()
                .count(),
            4
        );
        fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn invalid_sibling_cannot_block_deleting_the_selected_layout() {
        let tmp = std::env::temp_dir().join(format!(
            "sisr-trash-one-{}-{}",
            std::process::id(),
            crate::version()
        ));
        let root = tmp.join("123/config");
        let dir = root.join("730");
        fs::create_dir_all(&dir).unwrap();
        let selected = dir.join("Test__Xbox.vdf");
        let unrelated = dir.join("Test__PS.vdf");
        fs::write(&selected, include_str!("../../templates/gamepad.vdf")).unwrap();
        fs::write(&unrelated, "malformed").unwrap();
        let plan = Plan::prepare(&selected, false).unwrap();
        plan.execute(&root, &tmp.join("Backups"), None, 30).unwrap();
        assert!(!selected.exists());
        assert_eq!(fs::read_to_string(unrelated).unwrap(), "malformed");
        fs::remove_dir_all(tmp).unwrap();
    }
}

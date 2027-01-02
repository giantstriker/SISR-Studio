pub(crate) mod conflict;
mod watch;
pub(crate) use watch::Watch;
use crate::{Editor, profile::Profile};
use std::{fs, io::Write, path::Path};
pub enum Change {
    No,
    Read,
    Written,
}
pub(crate) fn write_file(path: &Path, s: &str) -> Result<(), String> {
    let mut f = fs::File::create_new(path).map_err(|e| e.to_string())?;
    f.write_all(s.as_bytes())
        .and_then(|_| f.sync_all())
        .map_err(|e| e.to_string())
}
impl Profile {
    pub(crate) fn visible_set(&self, requested: usize) -> usize {
        // parse_selected appends the selected layer after all base presets.
        let last = self.sets.len().saturating_sub(1);
        if self.layer.is_some() {
            last
        } else {
            requested.min(last)
        }
    }

    // Steam may reorder presets or remove a layer. A row number is never
    // proof that the same layer still belongs to the original parent.
    pub(crate) fn keep_external_layer(self, previous: &Self) -> Self {
        let Some(layer) = previous.layer.as_deref().filter(|id| !id.is_empty()) else {
            return self;
        };
        let parent = |text: &str| -> Option<String> {
            let tree = crate::vdf::read(text).ok()?;
            let mut entries = tree.all("preset").filter(|p| p.text("id") == layer);
            let entry = entries.next()?;
            let owner = entry.text("parent_preset");
            if owner.is_empty()
                || entries.next().is_some()
                || entry.all("id").count() != 1
                || entry.all("parent_preset").count() != 1
                || tree.all("preset").filter(|p| p.text("id") == owner).count() != 1
            {
                return None;
            }
            Some(owner.to_owned())
        };
        if let Some(owner) = parent(&previous.text)
            && parent(&self.text).as_ref() == Some(&owner)
            && let Ok(active) = Profile::parse_selected(self.text.clone(), Some(layer))
        {
            return active;
        }
        self
    }
}

impl Editor {
    pub fn sync(&mut self, allow: bool, backups: &Path) -> Result<Change, String> {
        let Some(path) = self.path.as_ref() else {
            return Ok(Change::No);
        };
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("vdf"))
        {
            return Err("请选择 Steam 手柄布局文件（.vdf）".into());
        }
        let disk = fs::read_to_string(path).map_err(|e| e.to_string())?;
        if disk != self.base {
            if self.profile.text != self.base && self.profile.text != disk {
                let remote = fs::metadata(path).and_then(|m| m.modified()).ok();
                let parsed = Profile::parse(disk.clone()).ok();
                self.conflict = Some(conflict::Conflict::new(self, &disk, parsed.as_ref(), remote));
                return Err(
                    "布局文件和当前草稿均有更改，已暂停同步。请先另存副本，再重新打开布局。".into(),
                );
            }
            let mut replacement = Editor::load(path)?;
            replacement.profile = replacement.profile.keep_external_layer(&self.profile);
            if self.base == self.profile.text && replacement.base == disk {
                replacement
                    .delays
                    .carry_from(&self.delays, self.version, &self.base, &disk);
            }
            *self = replacement;
            return Ok(Change::Read);
        }
        if crate::motion_ms::owns_steam_mapping()
            && let Ok((converted, true)) =
                crate::motion_ms::enforce_vdf_lossless_base(&self.profile.text)
            && let Ok(healed) = crate::profile::Profile::parse_selected(
                converted.clone(),
                self.profile.layer.as_deref(),
            )
            .or_else(|_| crate::profile::Profile::parse(converted))
        {
            self.profile = healed;
        }
        if allow && let Some(text)=crate::advanced::menus::ordered(&self.profile.text)? {
            self.profile=Profile::parse_selected(text,self.profile.layer.as_deref())?;
        }
        if !allow || self.profile.text == self.base {
            return Ok(Change::No);
        }
        if fs::symlink_metadata(path)
            .map_err(|e| e.to_string())?
            .file_type()
            .is_symlink()
        {
            return Err("无法同步链接文件，请直接打开原布局文件".into());
        }
        if !self.backed {
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            fs::create_dir_all(backups).map_err(|e| e.to_string())?;
            write_file(&backups.join(format!("{nonce}-{}", self.file)), &disk)?;
            self.backed = true;
        }
        // Pin the exact disk revision through publication. A separate read
        // followed by rename could overwrite a later edit from Steam.
        crate::catalog::save_editor(path, disk, &self.profile.text)?;
        self.base = self.profile.text.clone();
        self.saved = self.base.clone();
        Ok(Change::Written)
    }
}
#[test]
fn isolated_sync() {
    let dir = std::env::temp_dir().join(format!(
        "studio-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    // Existing imported files may contain spaces before the extension.
    let file = dir.join("布局 .vdf");
    let demo = include_str!("../examples/demo.vdf");
    fs::write(&file, demo).unwrap();
    let mut ed = Editor::load(&file).unwrap();
    ed.profile = ed.profile.replace(0, 0, "key_press B").unwrap();
    assert!(matches!(ed.sync(true, &dir), Ok(Change::Written)));
    assert_eq!(fs::read_to_string(&file).unwrap(), ed.profile.text);
    let original = ed.base.clone();
    ed.profile = ed.profile.replace(0, 0, "key_press Q").unwrap();
    let draft = ed.profile.text.clone();
    let alias = dir.join("linked.vdf");
    fs::hard_link(&file, &alias).unwrap();
    assert!(ed.sync(true, &dir).is_err());
    assert_eq!(ed.base, original);
    assert_eq!(ed.saved, original);
    assert_eq!(ed.profile.text, draft);
    assert_eq!(fs::read_to_string(&file).unwrap(), original);
    assert_eq!(fs::read_to_string(&alias).unwrap(), original);
    fs::remove_file(alias).unwrap();
    assert!(matches!(ed.sync(true, &dir), Ok(Change::Written)));
    assert_eq!(fs::read_to_string(&file).unwrap(), draft);
    let copies: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|p| p.unwrap().path())
        .filter(|p| p != &file)
        .collect();
    assert_eq!(copies.len(), 1);
    assert_eq!(fs::read_to_string(&copies[0]).unwrap(), demo);
    fs::write(&file, demo).unwrap();
    assert!(matches!(ed.sync(false, &dir), Ok(Change::Read)));
    ed.profile = ed.profile.replace(0, 0, "key_press Q").unwrap();
    fs::write(&file, format!("{demo}\n")).unwrap();
    assert!(ed.sync(true, &dir).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), format!("{demo}\n"));
    for item in fs::read_dir(&dir).unwrap() {
        fs::remove_file(item.unwrap().path()).unwrap()
    }
    fs::remove_dir(dir).unwrap()
}

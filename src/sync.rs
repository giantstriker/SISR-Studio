use crate::Editor;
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
                return Err(
                    "布局文件和当前草稿均有更改，已暂停同步。请先另存副本，再重新打开布局。".into(),
                );
            }
            *self = Editor::load(path)?;
            return Ok(Change::Read);
        }
        if crate::motion_ms::enabled()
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
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        if !self.backed {
            fs::create_dir_all(backups).map_err(|e| e.to_string())?;
            write_file(&backups.join(format!("{nonce}-{}", self.file)), &disk)?;
            self.backed = true;
        }
        let tmp = path.with_extension(format!("{nonce}.studio-tmp"));
        write_file(&tmp, &self.profile.text)?;
        let result = (|| {
            if fs::read_to_string(&tmp).map_err(|e| e.to_string())? != self.profile.text {
                return Err("临时文件校验失败".to_string());
            }
            if fs::read_to_string(path).map_err(|e| e.to_string())? != disk {
                return Err("布局文件已被其他应用修改，已取消本次保存".to_string());
            }
            fs::rename(&tmp, path).map_err(|e| e.to_string())
        })();
        if let Err(e) = result {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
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
    let file = dir.join("布局.vdf");
    let demo = include_str!("../examples/demo.vdf");
    fs::write(&file, demo).unwrap();
    let mut ed = Editor::load(&file).unwrap();
    ed.profile = ed.profile.replace(0, 0, "key_press B").unwrap();
    assert!(matches!(ed.sync(true, &dir), Ok(Change::Written)));
    assert_eq!(fs::read_to_string(&file).unwrap(), ed.profile.text);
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

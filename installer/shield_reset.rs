//! A fresh installation must not inherit an automatic controller takeover.
//! Preserve the editor document, unrelated settings and recovery journals.
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};

fn replace(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let temp = dir.join(format!(".shield-{}-{}.tmp", std::process::id(), stamp()));
    let mut file = File::create_new(&temp)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, dir.join(name))
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

fn stamp() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}

pub(crate) fn reset(root: &Path) -> io::Result<()> {
    let data = root.join("Data");
    // Pin the directory against replacement. Do not follow a junction when elevated.
    let dir = match OpenOptions::new()
        .access_mode(0x80)
        .share_mode(3)
        .custom_flags(0x02200000)
        .open(&data)
    {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        other => other?,
    };
    let m = dir.metadata()?;
    if !m.is_dir() || m.file_attributes() & 0x400 != 0 {
        return Err(io::Error::other("设置目录不是普通目录"));
    }
    // The install-local stamp invalidates redirected preferences for every
    // Windows user, without editing other accounts or trusting LOCALAPPDATA.
    let generation = format!("{}-{}", std::process::id(), stamp());
    replace(&data, "shield-reset.id", generation.as_bytes())?;
    let mut input = match OpenOptions::new()
        .read(true)
        .share_mode(5)
        .custom_flags(0x00200000)
        .open(data.join("settings.json"))
    {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        other => other?,
    };
    let meta = input.metadata()?;
    if !meta.is_file() || meta.file_attributes() & 0x400 != 0 {
        return Err(io::Error::other("设置文件不是普通文件"));
    }
    let mut bytes = Vec::new();
    input.read_to_end(&mut bytes)?;
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes);
    // Invalid/legacy documents are left byte-for-byte intact. The stamp
    // alone prevents even a subsequently repaired old file from taking over.
    let Ok(serde_json::Value::Object(mut obj)) = serde_json::from_slice(bytes) else {
        return Ok(());
    };
    if obj.contains_key("ShieldMode")
        || obj.contains_key("GihShieldEnabled")
        || obj.contains_key("ShieldInstall")
    {
        obj.insert("ShieldMode".into(), "none".into());
        obj.insert("GihShieldEnabled".into(), false.into());
        obj.remove("ShieldInstall");
        replace(&data, "settings.json", &serde_json::to_vec(&obj)?)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disarm_without_touching_layouts_or_other_preferences() {
        let root =
            std::env::temp_dir().join(format!("sisr-reset-{}-{}", std::process::id(), stamp()));
        let data = root.join("Data");
        fs::create_dir(&root).unwrap();
        reset(&root).unwrap();
        assert!(!data.exists());
        fs::create_dir(&data).unwrap();
        fs::write(data.join("1.vdf"), "layout").unwrap();
        fs::write(data.join("gih_known_devices.json"), "recovery").unwrap();
        for input in [
            r#"{"ShieldMode":"hidhide","GihShieldEnabled":true}"#,
            r#"{"GihShieldEnabled":true}"#,
            r#"{"ShieldMode":"gih","ShieldInstall":"old"}"#,
        ] {
            let file = data.join("settings.json");
            let mut j: serde_json::Value = serde_json::from_str(input).unwrap();
            j["Other"] = serde_json::json!({"保留":[1,true]});
            fs::write(&file, format!("\u{feff}{j}")).unwrap();
            reset(&root).unwrap();
            let saved: serde_json::Value =
                serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
            assert_eq!(saved["ShieldMode"], "none");
            assert_eq!(saved["GihShieldEnabled"], false);
            assert!(saved.get("ShieldInstall").is_none());
            assert_eq!(saved["Other"], j["Other"]);
        }
        assert_eq!(fs::read_to_string(data.join("1.vdf")).unwrap(), "layout");
        assert_eq!(
            fs::read_to_string(data.join("gih_known_devices.json")).unwrap(),
            "recovery"
        );
        fs::remove_dir_all(root).unwrap();
    }
}

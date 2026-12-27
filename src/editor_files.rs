//! Editor-owned storage. Keep portable installs self-contained. A standard
//! user cannot create files in a default Program Files install. Do not grant
//! write access to the executable tree or move driver state to a user folder.
use std::{
    fs, io,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::OnceLock,
};

pub fn id(key: &str) -> u64 {
    key.as_bytes().iter().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    })
}

fn needs_user_folder(dir: &Path) -> bool {
    // Ask for FILE_ADD_FILE and FILE_ADD_SUBDIRECTORY on the existing folder,
    // without creating probe files or modifying permissions.
    let result = fs::OpenOptions::new()
        .read(true)
        .access_mode(0x6)
        .custom_flags(0x02200000)
        .open(dir);
    matches!(result, Err(e) if e.kind() == io::ErrorKind::PermissionDenied)
}

fn choose(base: &Path, local: Option<&Path>, protected: bool) -> PathBuf {
    if protected && let Some(dir) = local.filter(|p| p.is_absolute()) {
        let key = base.to_string_lossy().to_ascii_lowercase();
        return dir
            .join("SISR Studio/Editor")
            .join(format!("{:016x}", id(&key)));
    }
    base.to_owned()
}

pub fn root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let app = crate::root();
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        let data = app.join("Data");
        let protected = needs_user_folder(if data.is_dir() { &data } else { &app });
        choose(&app, local.as_deref(), protected)
    })
}

pub fn settings(destination: &Path, original: &Path) -> io::Result<String> {
    match fs::read_to_string(destination.join("settings.json")) {
        Err(e) if e.kind() == io::ErrorKind::NotFound && destination != original => {
            fs::read_to_string(original.join("settings.json"))
        }
        other => other,
    }
}

// Older versions saved the displayed default as an absolute path. Treat
// that exact path as the default after relocation, preserving explicit choices.
pub fn backups(original: &Path, destination: &Path, stored: Option<&str>) -> PathBuf {
    let default = destination.join("Backups");
    let Some(value) = stored.filter(|p| !p.is_empty()) else {
        return default;
    };
    let previous = original
        .join("Backups")
        .to_string_lossy()
        .replace('/', "\\");
    if value
        .replace('/', "\\")
        .trim_end_matches('\\')
        .eq_ignore_ascii_case(&previous)
    {
        return default;
    }
    PathBuf::from(value)
}

// The cache only remembers grouping. Never fall back past a malformed, locked
// or redirected replacement to a stale older grouping.
pub fn lanes(active: &Path, legacy: &Path) -> io::Result<String> {
    use std::io::Read;
    use std::os::windows::fs::MetadataExt;
    fn read(path: &Path) -> io::Result<String> {
        const LIMIT: u64 = 16 * 1024 * 1024;
        let dir = path.parent().ok_or_else(|| io::Error::other("无宏目录"))?;
        let _pins = crate::catalog::pin_directories(dir, false)?;
        let file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(0x00200000)
            .open(path)?;
        let meta = file.metadata()?;
        if !meta.is_file() || meta.file_attributes() & 0x400 != 0 || meta.len() > LIMIT {
            return Err(io::Error::other("宏分轨文件无效或过大"));
        }
        let mut text = String::new();
        file.take(LIMIT + 1).read_to_string(&mut text)?;
        if text.len() as u64 > LIMIT {
            return Err(io::Error::other("宏分轨文件过大"));
        }
        Ok(text)
    }
    match read(active) {
        Err(e) if e.kind() == io::ErrorKind::NotFound && active != legacy => read(legacy),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_previously_saved_default_backup_path_moves() {
        let app = Path::new(r"C:\Program Files\SISR Studio");
        let local = Path::new(r"C:\Users\Test\AppData\Local\Editor");
        for setting in [
            None,
            Some(""),
            Some("c:/program files/sisr studio/Backups/"),
        ] {
            assert_eq!(backups(app, local, setting), local.join("Backups"));
        }
        let other = r"D:\User\Backups";
        assert_eq!(backups(app, local, Some(other)), Path::new(other));
        assert_eq!(backups(app, app, None), app.join("Backups"));
    }

    #[test]
    fn editor_fallback_is_scoped_and_keeps_the_original_preferences() {
        let tmp = std::env::temp_dir().join(format!(
            "sisr-storage-{}-{}",
            std::process::id(),
            crate::version()
        ));
        let app = tmp.join("Studio");
        let old = app.join("Data");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("settings.json"), r#"{"LiveSync":true}"#).unwrap();
        assert!(!needs_user_folder(&old));
        let local = tmp.join("Local");
        assert_eq!(choose(&app, Some(&local), false), app);
        assert_eq!(choose(&app, Some(Path::new("relative")), true), app);
        let alternate = choose(&app, Some(&local), true);
        assert!(alternate.starts_with(&local));
        assert_ne!(alternate, choose(&tmp.join("Other"), Some(&local), true));
        let active = alternate.join("Data");
        assert_eq!(settings(&active, &old).unwrap(), r#"{"LiveSync":true}"#);
        fs::create_dir_all(&active).unwrap();
        fs::write(active.join("settings.json"), r#"{"LiveSync":false}"#).unwrap();
        assert_eq!(settings(&active, &old).unwrap(), r#"{"LiveSync":false}"#);
        assert_eq!(settings(&old, &old).unwrap(), r#"{"LiveSync":true}"#);
        let prior = old.join("lanes.json");
        let current = active.join("lanes.json");
        fs::write(&prior, "old").unwrap();
        assert_eq!(lanes(&current, &prior).unwrap(), "old");
        fs::write(&current, "new").unwrap();
        assert_eq!(lanes(&current, &prior).unwrap(), "new");
        fs::write(&current, [0xff]).unwrap();
        assert!(lanes(&current, &prior).is_err());
        assert_eq!(fs::read_to_string(prior).unwrap(), "old");
        fs::remove_dir_all(tmp).unwrap();
    }
}

//! Isolated Win32 file tests. No setup, driver call, process termination,
//! registry access or reboot scheduling is performed.
use super::*;
use std::{
    fs,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Fixture {
    base: PathBuf,
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let base = std::env::temp_dir().join(format!(
            "sisr-test-{}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&base).unwrap();
        let root = base.join("中文 & SISR (Studio)");
        fs::create_dir(&root).unwrap();
        for folder in app_folders() {
            fs::create_dir(root.join(folder)).unwrap();
        }
        for name in FILES {
            fs::write(root.join(name), name.as_bytes()).unwrap();
        }
        Self { base, root }
    }
    fn open(&self) -> io::Result<Installation> {
        Installation::check(&self.root, &self.root.join(SELF))
    }
    fn assert_untouched(&self) {
        for name in FILES {
            assert_eq!(fs::read(self.root.join(name)).unwrap(), name.as_bytes());
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        for name in FILES {
            let _ = fs::remove_file(self.root.join(name));
        }
        for folder in app_folders() {
            let _ = fs::remove_dir(self.root.join(folder));
        }
        let _ = fs::remove_dir(&self.root);
        let _ = fs::remove_dir(&self.base);
    }
}

// Delete only the dummy text file. Never call MoveFileEx or run an uninstaller.
fn finish(file: &File, _: &Path) -> io::Result<bool> {
    disposition(file, true)?;
    Ok(false)
}

#[test]
fn uninstall_only_removes_the_package_and_empty_subdirectories() {
    let fx = Fixture::new();
    for dir in ["Data", "Backups", "SteamCloud"] {
        fs::create_dir(fx.root.join(dir)).unwrap();
    }
    let saved = [
        "Data/settings.json",
        "Data/gih_known_devices.json",
        "Backups/test.vdf",
        "SteamCloud/test.vdf",
        "SISR Studio.exe.orig",
        "notes.txt",
        "Engine/report.log",
        "Drivers/USBip-custom.exe",
        "templates/我的手柄.vdf",
        "Uninstall-previous.exe",
    ];
    for name in saved {
        fs::write(fx.root.join(name), b"private").unwrap();
    }
    fx.open().unwrap().remove_with(finish).unwrap();
    for name in FILES {
        assert!(!fx.root.join(name).exists(), "{name}");
    }
    for dir in ["assets", "Licenses"] {
        assert!(!fx.root.join(dir).exists());
    }
    for name in saved {
        let file = fx.root.join(name);
        assert_eq!(fs::read(&file).unwrap(), b"private", "{name}");
        fs::remove_file(file).unwrap();
    }
    for dir in ["Data", "Backups", "SteamCloud"] {
        fs::remove_dir(fx.root.join(dir)).unwrap();
    }
}

#[test]
fn removes_an_empty_installation_when_a_payload_file_was_already_absent() {
    let fx = Fixture::new();
    fs::remove_file(fx.root.join("Engine/SDL3.dll")).unwrap();
    fx.open().unwrap().remove_with(finish).unwrap();
    assert!(!fx.root.exists());
    assert!(fx.base.is_dir());
}

#[test]
fn rejects_missing_restore_helper_before_marking_any_file() {
    let fx = Fixture::new();
    fs::remove_file(fx.root.join("GIH.Switch.exe")).unwrap();
    assert!(fx.open().is_err());
    assert!(fx.root.join(SELF).is_file());
    assert!(fx.root.join("SISR Studio.exe").is_file());
}

#[test]
fn hardlink_before_check_or_after_restore_never_deletes_the_other_copy() {
    for before in [true, false] {
        let fx = Fixture::new();
        let outside = fx.base.join("kept");
        let original = fx.root.join("Engine/SDL3.dll");
        let checked = (!before).then(|| fx.open().unwrap());
        fs::hard_link(&original, &outside).unwrap();
        match checked {
            Some(install) => assert!(install.remove_with(finish).is_err()),
            None => assert!(fx.open().is_err()),
        }
        fx.assert_untouched();
        assert_eq!(fs::read(&outside).unwrap(), b"Engine/SDL3.dll");
        fs::remove_file(outside).unwrap();
    }
}

#[test]
fn locked_file_and_failed_self_cleanup_leave_all_originals() {
    let fx = Fixture::new();
    let install = fx.open().unwrap();
    let lock = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(fx.root.join("templates/gamepad.vdf"))
        .unwrap();
    assert!(install.remove_with(finish).is_err());
    drop(lock);
    fx.assert_untouched();
    let mut reached = false;
    assert!(
        fx.open()
            .unwrap()
            .remove_with(|_, _| {
                reached = true;
                Err(io::Error::other("simulated final cleanup failure"))
            })
            .is_err()
    );
    assert!(reached);
    fx.assert_untouched();
}

#[test]
fn rename_fallback_never_overwrites_a_new_file() {
    let fx = Fixture::new();
    let image = regular(&fx.root.join(SELF), DELETE).unwrap();
    let destination = fx.root.join("temporary-name.tmp");
    fs::write(&destination, b"user").unwrap();
    assert!(rename_owned(&image, &destination).is_err());
    assert_eq!(fs::read(&destination).unwrap(), b"user");
    fs::remove_file(&destination).unwrap();
    rename_owned(&image, &destination).unwrap();
    rename_owned(&image, &fx.root.join(SELF)).unwrap();
    drop(image);
    fx.assert_untouched();
}

#[test]
fn refuses_unsafe_roots_and_different_processes_or_registrations() {
    for invalid in [
        r"C:\",
        ".",
        "..",
        r"C:\a\..\b",
        r"\\remote\share\folder",
        r"D:\games:stream",
    ] {
        assert!(validate_root(Path::new(invalid)).is_err(), "{invalid}");
    }
    let fx = Fixture::new();
    let exe = fx.root.join(SELF);
    let peer = fx.base.join("SISR Studio.exe");
    assert!(Installation::check(&fx.root, &fx.base.join(SELF)).is_err());
    let studio = fx.root.join("SISR Studio.exe");
    assert!(crate::session::studio_name(studio.file_name().unwrap()));
    assert!(!crate::session::studio_name(exe.file_name().unwrap()));
    assert!(crate::session::same_folder(&studio, &fx.root));
    assert!(!crate::session::same_folder(&peer, &fx.root));
    assert!(super::super::registration_matches(
        &fx.root,
        &fx.root.to_string_lossy(),
        &format!("\"{}\"", exe.display())
    ));
    assert!(!super::super::registration_matches(
        &fx.root,
        &fx.root.to_string_lossy(),
        &peer.to_string_lossy()
    ));
}

#[test]
fn rejects_reparse_flags_and_pins_the_actual_root_until_cleanup() {
    for attributes in [0, 0x20, 0x80, 0x100, 0x4000] {
        assert!(!plain_directory(attributes));
        assert!(plain_directory(attributes | 0x10));
        assert!(!plain_directory(attributes | 0x10 | REPARSE));
    }
    let fx = Fixture::new();
    let install = fx.open().unwrap();
    let other = fx.base.join("different");
    assert!(fs::rename(&fx.root, &other).is_err());
    drop(install);
    fx.assert_untouched();
    fs::rename(&fx.root, &other).unwrap();
    fs::rename(&other, &fx.root).unwrap();
}

fn link(target: &Path) -> Vec<u8> {
    let mut header = vec![0u8; 76];
    header[0] = 76;
    header[4..20].copy_from_slice(&[1, 20, 2, 0, 0, 0, 0, 0, 192, 0, 0, 0, 0, 0, 0, 70]);
    header[20] = 2;
    let mut block = vec![0u8; 36];
    block[4] = 36;
    block[8] = 1;
    block[28] = 36;
    for c in target.as_os_str().encode_wide().chain([0]) {
        block.extend(c.to_le_bytes());
    }
    let length = block.len() as u32;
    block[..4].copy_from_slice(&length.to_le_bytes());
    header.extend(block);
    header
}

#[test]
fn same_named_shortcut_for_another_application_and_unknown_data_survive() {
    let fx = Fixture::new();
    let folder = fx.base.join("menu");
    fs::create_dir(&folder).unwrap();
    let owned = folder.join("SISR Studio.lnk");
    let other = folder.join("卸载 SISR Studio.lnk");
    let notes = folder.join("readme.txt");
    let bytes = link(&fx.root.join("SISR Studio.exe"));
    for end in 0..bytes.len() {
        assert!(local_target(&bytes[..end]).is_none());
    }
    fs::write(&owned, &bytes).unwrap();
    fs::write(&other, link(&fx.base.join(SELF))).unwrap();
    fs::write(&notes, b"user data").unwrap();
    remove_start_folder(&folder, &fx.root);
    assert!(!owned.exists());
    assert!(other.is_file());
    assert_eq!(fs::read(&notes).unwrap(), b"user data");
    fs::remove_file(other).unwrap();
    fs::remove_file(notes).unwrap();
    fs::remove_dir(folder).unwrap();
}

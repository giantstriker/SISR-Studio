//! Program files shared by setup and uninstall. User data is never part of this list.
pub const FILES: &[&str] = &[
    "assets/app.ico",
    "assets/app.png",
    "assets/ps.png",
    "assets/steam-hero.png",
    "assets/steam-logo.png",
    "assets/steam-portrait.png",
    "assets/steam-wide.png",
    "assets/switch.png",
    "assets/target_actionset.png",
    "assets/target_camera.png",
    "assets/target_gamepad.png",
    "assets/target_keyboard.png",
    "assets/target_mouse.png",
    "assets/target_numpad.png",
    "assets/target_system.png",
    "assets/xbox.png",
    "Drivers/HidHide-1.5.230-x64.exe",
    "Drivers/USBip-0.9.8.1-x64.exe",
    "Engine/SDL3.dll",
    "Engine/sisrcore.dll",
    "Engine/StudioPads.dll",
    "Engine/vcruntime140.dll",
    "Engine/vcruntime140_1.dll",
    "GIH.Mapped.exe",
    "GIH.Switch.exe",
    "Licenses/MotionStudio-MIT.txt",
    "Licenses/SDL.txt",
    "Licenses/SISR.txt",
    "Licenses/Studio.txt",
    "Licenses/USBip.txt",
    "Licenses/viiper-licenses.txt",
    "Licenses/VIIPER.txt",
    "SISR Studio.exe",
    "templates/gamepad.vdf",
    "templates/keyboard-mouse-fps.vdf",
    "Uninstall.exe",
];

pub fn is_hidhide_msi(guid: &str, display: &str, publisher: &str) -> bool {
    let Some(id) = guid.strip_prefix('{').and_then(|s| s.strip_suffix('}')) else {
        return false;
    };
    if id.len() != 36 || !id.bytes().enumerate().all(|(i, b)| {
        if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() }
    }) {
        return false;
    }
    let vendor = publisher.trim().to_ascii_lowercase();
    if !matches!(vendor.as_str(), "nefarius software solutions e.u." | "nefarius software solutions" | "nefarius") {
        return false;
    }
    let name = display.trim().to_ascii_lowercase();
    let simple = name.strip_prefix(&format!("{vendor} ")).unwrap_or(&name);
    matches!(simple, "hidhide" | "hidhide (x64)" | "hidhide (x86)" | "hidhide (arm64)")
}

use std::os::windows::io::{FromRawHandle, OwnedHandle};

// Keep the object alive (without thread ownership) until the last update,
// driver operation, registry entry and shortcut change has finished.
pub fn installation_guard() -> Result<OwnedHandle, String> {
    reserve(r"Global\SISR.Studio.Install.v1")
}

fn reserve(name: &str) -> Result<OwnedHandle, String> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateMutexW(attr: *mut std::ffi::c_void, owner: i32, name: *const u16) -> *mut std::ffi::c_void;
    }
    let name: Vec<_> = name.encode_utf16().chain(Some(0)).collect();
    let raw = unsafe { CreateMutexW(std::ptr::null_mut(), 0, name.as_ptr()) };
    let error = std::io::Error::last_os_error();
    if raw.is_null() {
        return Err(format!("无法确认安装程序状态，请稍后重试。{error}"));
    }
    let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
    if error.raw_os_error() == Some(183) {
        return Err("另一个 SISR Studio 安装或卸载任务正在进行，请等待其结束后再试。".into());
    }
    Ok(handle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_install_and_uninstall_are_exclusive_across_processes() {
        use std::os::windows::process::CommandExt;
        const KEY: &str = "SISR_TEST_SETUP_LOCK_OWNER";
        if let Ok(parent) = std::env::var(KEY) {
            let parent: u32 = parent.parse().unwrap();
            assert!(reserve(&format!(r"Local\SISR.Test.Setup.{parent}")).is_err());
            return;
        }
        let pid = std::process::id();
        let name = format!(r"Local\SISR.Test.Setup.{pid}");
        let guard = reserve(&name).unwrap();
        assert!(reserve(&name).is_err());
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .creation_flags(0x08000000)
            .args(["--exact", "payload::tests::concurrent_install_and_uninstall_are_exclusive_across_processes"])
            .env(KEY, pid.to_string()).output().unwrap();
        assert!(result.status.success() && String::from_utf8_lossy(&result.stdout).contains("1 passed"),
                "{result:?}");
        drop(guard);
        assert!(reserve(&name).is_ok());
    }

    #[test]
    fn hidhide_has_to_be_the_vendor_driver_and_a_real_product_code() {
        let guid = "{00000000-0000-0000-0000-000000000000}";
        let vendor = "Nefarius Software Solutions e.U.";
        assert!(is_hidhide_msi(guid, "HidHide", vendor));
        assert!(is_hidhide_msi(guid, &format!("{vendor} HidHide (x64)"), vendor));
        assert!(!is_hidhide_msi("{other}", "HidHide", vendor));
        assert!(!is_hidhide_msi(guid, "Other HidHide", vendor));
        assert!(!is_hidhide_msi(guid, "HidHide", "Other"));
    }
}

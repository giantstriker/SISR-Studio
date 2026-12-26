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

#[cfg(test)]
mod tests {
    use super::*;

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

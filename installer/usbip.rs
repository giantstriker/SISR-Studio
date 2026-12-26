use super::*;
pub(super) fn reg_string(key: HKEY, name: &str) -> Option<String> {
    let mut buf = vec![0u16; 32768];
    let mut len = (buf.len() * 2) as u32;
    let mut typ = 0;
    let rc = unsafe {
        RegQueryValueExW(
            key,
            wide(name).as_ptr(),
            null_mut(),
            &mut typ,
            buf.as_mut_ptr().cast(),
            &mut len,
        )
    };
    if rc != 0 || typ != 1 || len < 2 || len % 2 != 0 {
        return None;
    }
    String::from_utf16(&buf[..len as usize / 2])
        .ok()
        .map(|v| v.trim_end_matches('\0').to_owned())
}
fn usbip_path(dir: &str, command: &str) -> Option<PathBuf> {
    let dir = Path::new(dir);
    let exe = dir.join("unins000.exe");
    let cmd = command.trim();
    let name = cmd
        .strip_prefix('"')
        .and_then(|s| s.split_once('"'))
        .map_or(cmd, |(name, _)| name);
    if !matches!(dir.components().next(), Some(std::path::Component::Prefix(p))
        if matches!(p.kind(), std::path::Prefix::Disk(_)))
        || !dir.is_absolute()
        || dir
            .components()
            .any(|c| c == std::path::Component::ParentDir)
        || !exe.to_str()?.eq_ignore_ascii_case(name)
    {
        return None;
    }
    Some(exe)
}
// Only accept the bundled usbip-win2 product. Never run registry command lines.
pub(super) fn usbip_uninstaller() -> Result<Option<PathBuf>, String> {
    let mut found = None;
    for view in ["SOFTWARE", "SOFTWARE\\WOW6432Node"] {
        let key = format!(
            r"{view}\Microsoft\Windows\CurrentVersion\Uninstall\{{199505b0-b93d-4521-a8c7-897818e0205a}}_is1"
        );
        let mut k = null_mut();
        match unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide(&key).as_ptr(), 0, KEY_READ, &mut k) }
        {
            2 | 3 => continue,
            0 => (),
            rc => return Err(format!("无法读取 USBip 注册信息 ({rc})")),
        }
        let path = (|| {
            if reg_string(k, "Publisher")? != "usbip-win2" {
                return None;
            }
            usbip_path(
                &reg_string(k, "InstallLocation")?,
                &reg_string(k, "UninstallString")?,
            )
        })();
        unsafe { RegCloseKey(k) };
        let exe = path
            .filter(|p| p.is_file())
            .ok_or("USBip 卸载路径无效，请先通过 Windows 设置处理驱动")?;
        if found.as_ref().is_some_and(|old| old != &exe) {
            return Err("发现多个 USBip 安装位置".into());
        }
        found = Some(exe);
    }
    Ok(found)
}
#[test]
fn custom_install_path() {
    let dir = r"D:\设备 Tools\USBip\";
    assert!(usbip_path(dir, r#""D:\设备 Tools\USBip\unins000.exe" /LOG"#).is_some());
    assert!(usbip_path(dir, r"C:\other\unins000.exe").is_none());
    assert!(usbip_path("relative", r"relative\unins000.exe").is_none());
}
#[test]
fn registry_read_only() {
    println!("USBip detected: {}", usbip_uninstaller().unwrap().is_some());
}

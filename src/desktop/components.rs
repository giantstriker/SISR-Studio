//! Component checks, driver setup and coordinated restart.
use super::*;

pub(super) fn restart_steam_and_studio() {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let steam_exe = catalog::steam()
        .map(|d| d.join("steam.exe"))
        .filter(|p| p.exists())
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| r"C:\Program Files (x86)\Steam\steam.exe".into());
    let self_exe = std::env::current_exe()
        .ok()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let launch_studio = if let Some(id) = shortcut_id() {
        format!("Start-Process 'steam://rungameid/{id}'")
    } else if !self_exe.is_empty() {
        format!("Start-Process '{}'", self_exe.replace('\'', "''"))
    } else {
        String::new()
    };
    let script = format!(
        "Start-Sleep -Milliseconds 400; \
         if (Test-Path '{steam}') {{ Start-Process '{steam}' -ArgumentList '-shutdown' }}; \
         for ($i=0; $i -lt 15; $i++) {{ if (-not (Get-Process steam -ErrorAction SilentlyContinue)) {{ break }}; Start-Sleep -Milliseconds 400 }}; \
         Stop-Process -Name steam -Force -ErrorAction SilentlyContinue; \
         Start-Sleep -Milliseconds 800; \
         if (Test-Path '{steam}') {{ Start-Process '{steam}' }}; \
         Start-Sleep -Seconds 3; \
         {launch}",
        steam = steam_exe.replace('\'', "''"),
        launch = launch_studio
    );
    let _ = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

pub(super) const USBIP_INSTALLER: &str = "Drivers/USBip-0.9.8.1-x64.exe";
pub(super) const HIDHIDE_INSTALLER: &str = "Drivers/HidHide-1.5.230-x64.exe";

fn service_installed(name: &str) -> bool {
    use windows_sys::Win32::System::Registry::{
        HKEY_LOCAL_MACHINE, RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegGetValueW,
    };
    let path: Vec<_> = format!(r"SYSTEM\CurrentControlSet\Services\{name}")
        .encode_utf16()
        .chain([0])
        .collect();
    let mut size = 0;
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            path.as_ptr(),
            windows_sys::w!("ImagePath"),
            RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut size,
        ) == 0
            && size > 2
    }
}

// mausbip.sys is an inbox Windows component, not the USBip-Win2 driver.
pub(super) fn usbip_installed() -> bool {
    ["usbip2_ude", "usbip2_filter"]
        .iter()
        .all(|name| service_installed(name))
}

pub(super) fn hidhide_installed() -> bool {
    service_installed("HidHide")
}

pub(crate) fn drivers_ready() -> bool {
    usbip_installed() && hidhide_installed()
}

pub(super) fn install_hidhide() -> Result<bool, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{GetExitCodeProcess, WaitForSingleObject},
        UI::Shell::{
            SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
        },
    };
    let name = "HidHide";
    let installer = engine::verified(HIDHIDE_INSTALLER)?;
    let exe: Vec<u16> = installer.as_os_str().encode_wide().chain([0]).collect();
    let args: Vec<u16> = "/exenoui /qn /norestart\0".encode_utf16().collect();
    let mut info = SHELLEXECUTEINFOW::default();
    info.cbSize = std::mem::size_of_val(&info) as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
    info.lpVerb = windows_sys::w!("runas");
    info.lpFile = exe.as_ptr();
    info.lpParameters = args.as_ptr();
    info.nShow = 0;
    let mut code = 0;
    unsafe {
        if ShellExecuteExW(&mut info) == 0 || info.hProcess.is_null() {
            return Err(format!(
                "{name} 安装未启动，{}",
                std::io::Error::last_os_error()
            ));
        }
        let ok = WaitForSingleObject(info.hProcess, u32::MAX) == 0
            && GetExitCodeProcess(info.hProcess, &mut code) != 0;
        CloseHandle(info.hProcess);
        if !ok {
            return Err(format!("无法确认 {name} 安装结果，请重新检测"));
        }
    }
    match code {
        0 => Ok(false),
        3010 => Ok(true),
        _ => Err(format!(
            "{name} 安装未完成（错误码 {code}），请重新检测后重试。"
        )),
    }
}

#[cfg(test)]
fn needs_usbip(installed: bool, repair: bool) -> bool {
    !installed || repair
}

#[test]
fn offline_install_plan() {
    assert!(needs_usbip(false, false));
    assert!(!needs_usbip(true, false));
    assert!(needs_usbip(true, true));
}

pub(super) fn install_usbip() -> Result<bool, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{GetExitCodeProcess, WaitForSingleObject},
        UI::Shell::{
            SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
        },
    };
    let name = "USB/IP";
    let args = "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /RESTARTEXITCODE=3010";
    let path = engine::verified(USBIP_INSTALLER)?;
    let path = path
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let args = args.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut info = SHELLEXECUTEINFOW::default();
    info.cbSize = std::mem::size_of_val(&info) as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
    info.lpVerb = windows_sys::w!("runas");
    info.lpFile = path.as_ptr();
    info.lpParameters = args.as_ptr();
    info.nShow = 1;
    let mut code = 0;
    unsafe {
        if ShellExecuteExW(&mut info) == 0 || info.hProcess.is_null() {
            return Err(format!(
                "{name} 安装未启动，{}",
                std::io::Error::last_os_error()
            ));
        }
        let ok = WaitForSingleObject(info.hProcess, u32::MAX) == 0
            && GetExitCodeProcess(info.hProcess, &mut code) != 0;
        CloseHandle(info.hProcess);
        if !ok {
            return Err(format!("无法确认 {name} 安装结果，请重新检测"));
        }
    }
    match code {
        0 => Ok(false),
        3010 => Ok(true),
        _ => Err(format!(
            "{name} 安装未完成（错误码 {code}），请重新检测后重试。"
        )),
    }
}

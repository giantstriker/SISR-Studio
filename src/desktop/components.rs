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
    let launch_studio = if let Ok(id) = crate::shortcut::registered_id() {
        format!("Start-Process '{}'", crate::shortcut::launch_uri(id))
    } else if !self_exe.is_empty() {
        format!("Start-Process '{}'", self_exe.replace('\'', "''"))
    } else {
        String::new()
    };
    let script = format!(
        "Wait-Process -Id {pid} -Timeout 30 -ErrorAction SilentlyContinue; \
         if (Get-Process -Id {pid} -ErrorAction SilentlyContinue) {{ exit 1 }}; \
         if (Test-Path '{steam}') {{ Start-Process '{steam}' -ArgumentList '-shutdown' }}; \
         for ($i=0; $i -lt 15; $i++) {{ if (-not (Get-Process steam -ErrorAction SilentlyContinue)) {{ break }}; Start-Sleep -Milliseconds 400 }}; \
         if (Get-Process steam -ErrorAction SilentlyContinue) {{ exit 1 }}; \
         Start-Sleep -Milliseconds 800; \
         if (Test-Path '{steam}') {{ Start-Process '{steam}' }}; \
         Start-Sleep -Seconds 3; \
         {launch}",
        pid = std::process::id(),
        steam = steam_exe.replace('\'', "''"),
        launch = launch_studio
    );
    let _ = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

pub(super) const USBIP_INSTALLER: &str = "Drivers/USBip-0.9.8.1-x64.exe";
pub(super) const HIDHIDE_INSTALLER: &str = "Drivers/HidHide-1.5.230-x64.exe";

pub(super) fn state_label(state: crate::driver_status::State) -> &'static str {
    use crate::driver_status::State::*;
    match state {
        Ready => "已可用",
        Missing => "未安装",
        Incomplete => "未就绪",
        Restart => "需重启",
        Unknown => "检测失败",
    }
}

#[test]
fn status_labels_keep_partial_and_unknown_distinct_from_missing() {
    use crate::driver_status::State::*;
    assert_eq!([Ready, Missing, Incomplete, Restart, Unknown].map(state_label),
        ["已可用", "未安装", "未就绪", "需重启", "检测失败"]);
}

pub(super) const REBOOT_USBIP: &str = "USB/IP 驱动正在等待卸载。请重启 Windows，再到组件管理安装 USB/IP。";

pub(crate) fn require_usbip() -> Result<(), String> {
    use crate::driver_status::State::*;
    match crate::driver_status::usbip() {
        Ready => Ok(()),
        Restart => Err(REBOOT_USBIP.into()),
        Unknown => Err("无法确认驱动状态，请重新检测。".into()),
        _ => Err("USB/IP 未就绪。请在「组件管理」检查虚拟总线驱动。".into()),
    }
}

pub(crate) fn usbip_installed() -> bool {
    crate::driver_status::usbip() == crate::driver_status::State::Ready
}

pub(super) fn hidhide_installed() -> bool {
    crate::driver_status::hidhide() == crate::driver_status::State::Ready
}

#[cfg(test)]
pub(crate) fn drivers_ready() -> bool {
    usbip_installed() && hidhide_installed()
}

fn run_driver(
    name: &str,
    file: &Path,
    arguments: &str,
    ready: fn() -> bool,
) -> Result<bool, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{GetExitCodeProcess, WaitForSingleObject},
        UI::Shell::{
            SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
        },
    };
    let exe: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    let args: Vec<u16> = arguments.encode_utf16().chain([0]).collect();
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
        0 => {
            for _ in 0..25 {
                if ready() {
                    return Ok(false);
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            Err(format!("{name} 仍不可用，请重启 Windows 后重新检测。"))
        }
        3010 | 1641 => Ok(true),
        _ => Err(format!(
            "{name} 安装未完成（错误码 {code}），请重新检测后重试。"
        )),
    }
}

fn msi_executable() -> Result<PathBuf, String> {
    use std::os::windows::ffi::OsStringExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetSystemDirectoryW(buf: *mut u16, size: u32) -> u32;
    }
    let mut buf = [0u16; 32768];
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return Err("无法定位 Windows Installer。".into());
    }
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&buf[..n])).join("msiexec.exe"))
}

pub(super) fn install_hidhide() -> Result<bool, String> {
    let installer = engine::verified(HIDHIDE_INSTALLER)?;
    let _guard = crate::driver_support::DriverGate::acquire()?;
    match crate::driver_support::hidhide_products()?.as_slice() {
        [] => run_driver(
            "HidHide",
            &installer,
            "/exenoui /qn /norestart",
            hidhide_installed,
        ),
        [id] => run_driver(
            "HidHide",
            &msi_executable()?,
            &format!("/fomus {id} /qn /norestart"),
            hidhide_installed,
        ),
        _ => Err("存在多个 HidHide 安装记录，请先在 Windows 设置中检查。".into()),
    }
}

pub(super) fn install_usbip() -> Result<bool, String> {
    if crate::driver_status::usbip() == crate::driver_status::State::Restart {
        return Err(REBOOT_USBIP.into());
    }
    let installer = engine::verified(USBIP_INSTALLER)?;
    let _guard = crate::driver_support::DriverGate::acquire()?;
    run_driver(
        "USB/IP",
        &installer,
        "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /RESTARTEXITCODE=3010",
        usbip_installed,
    )
}

// Use the same decision in tests and in the UI. A stale install button must
// not silently reinstall a component that became ready during the session.
pub(super) fn needs_driver(installed: bool, repair: bool) -> bool {
    !installed || repair
}

#[test]
fn offline_install_plan() {
    assert!(needs_driver(false, false));
    assert!(!needs_driver(true, false));
    assert!(needs_driver(true, true));
    assert!(msi_executable().unwrap().is_file());
}

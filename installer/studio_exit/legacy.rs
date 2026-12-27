//! Last resort for a previous installer that destroyed winit's dispatcher.
//! Do not offer this for ordinary shutdown delays or a declined save dialog.
use super::*;

#[derive(Default)]
pub(super) struct Evidence {
    original: Option<HWND>,
    disqualified: bool,
}

impl Evidence {
    pub(super) fn observe(&mut self, windows: &Windows) {
        if windows.blocked
            || windows.inconclusive
            || windows.dispatcher
            || windows.dialog
            || windows.main.is_none()
            || self.original.is_some() && self.original != windows.main
        {
            self.disqualified = true;
        }
        self.original = windows.main;
    }

    pub(super) fn candidate(&self) -> Option<HWND> {
        self.original.filter(|_| !self.disqualified)
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> HANDLE;
    fn GetProcessTimes(
        h: HANDLE,
        created: *mut u64,
        exited: *mut u64,
        kernel: *mut u64,
        user: *mut u64,
    ) -> i32;
    fn ProcessIdToSessionId(pid: u32, id: *mut u32) -> i32;
    fn TerminateProcess(process: HANDLE, exit_code: u32) -> i32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(process: HANDLE, access: u32, out: *mut HANDLE) -> i32;
    fn GetTokenInformation(
        token: HANDLE,
        class: i32,
        data: *mut c_void,
        len: u32,
        used: *mut u32,
    ) -> i32;
    fn EqualSid(first: *const c_void, second: *const c_void) -> i32;
}

fn user_sid_source(process: HANDLE, storage: &mut [usize; 64]) -> Option<*const c_void> {
    let mut raw = null_mut();
    if unsafe { OpenProcessToken(process, 8, &mut raw) } == 0 || raw.is_null() {
        return None;
    }
    let token = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut used = 0;
    // TOKEN_USER begins with a pointer to the SID in the caller's buffer.
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            1,
            storage.as_mut_ptr().cast(),
            std::mem::size_of_val(storage) as u32,
            &mut used,
        )
    } == 0
        || used < std::mem::size_of::<usize>() as u32
        || storage[0] == 0
    {
        return None;
    }
    Some(storage[0] as *const c_void)
}

fn same_user_and_session(app: &Instance) -> bool {
    let mut local = 0;
    let mut remote = 0;
    let mut a = [0usize; 64];
    let mut b = [0usize; 64];
    unsafe {
        if ProcessIdToSessionId(std::process::id(), &mut local) == 0
            || ProcessIdToSessionId(app.pid, &mut remote) == 0
            || local != remote
        {
            return false;
        }
        let Some(system_user) = user_sid_source(GetCurrentProcess(), &mut a) else {
            return false;
        };
        let Some(owner) = user_sid_source(app.process.as_raw_handle(), &mut b) else {
            return false;
        };
        EqualSid(system_user, owner) != 0
    }
}

fn registered(target: &Path) -> bool {
    let mut key = null_mut();
    let sub = wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\SISRStudio");
    if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, sub.as_ptr(), 0, KEY_READ, &mut key) } != 0 {
        return false;
    }
    let matches = |name: &str, expected: &str| {
        usbip::reg_string(key, name).is_some_and(|s| s.eq_ignore_ascii_case(expected))
    };
    let ok = matches("InstallLocation", &target.to_string_lossy())
        && matches("Publisher", "SISR Studio")
        && matches("DisplayIcon", &target.join(APP).to_string_lossy())
        && matches(
            "UninstallString",
            &format!("\"{}\"", target.join("Uninstall.exe").display()),
        );
    unsafe {
        RegCloseKey(key);
    }
    ok && target.join("Uninstall.exe").is_file()
}

fn created(process: HANDLE) -> Option<u64> {
    let (mut start, mut end, mut kernel, mut user) = (0, 0, 0, 0);
    (unsafe { GetProcessTimes(process, &mut start, &mut end, &mut kernel, &mut user) } != 0
        && start != 0)
        .then_some(start)
}

fn exact(app: &Instance, target: &Path, window: HWND) -> Result<bool, String> {
    if app.exited()?
        || !same_user_and_session(app)
        || !app
            .image()?
            .as_os_str()
            .eq_ignore_ascii_case(target.join(APP).as_os_str())
        || !check_destination(target)?
        || !registered(target)
    {
        return Ok(false);
    }
    // An unrelated installation's helper can block the upgrade. Discover it
    // before offering to stop the old host, not just after it has exited.
    let _ = helpers(target)?;
    let current = instances(target)?;
    if current.len() != 1 || current[0].pid != app.pid {
        return Ok(false);
    }
    let w = Windows::inspect(app.pid)?;
    Ok(unchanged(&w, window) && !app.exited()?)
}

fn unchanged(w: &Windows, window: HWND) -> bool {
    !w.inconclusive && !w.blocked && !w.dialog && !w.dispatcher && w.main == Some(window)
}

// A delayed save dialog can appear and be dismissed while the user is
// reading Setup's confirmation. Any observed change vetoes this attempt.
fn confirm_while_stable(
    pid: u32,
    window: HWND,
    prompt: impl FnOnce() -> bool,
) -> Result<bool, String> {
    use std::sync::mpsc::{RecvTimeoutError, channel};
    let (stop, until) = channel::<()>();
    let original = window as usize;
    let monitor = std::thread::Builder::new()
        .spawn(move || {
            loop {
                let Ok(w) = Windows::inspect(pid) else {
                    return false;
                };
                if !unchanged(&w, original as HWND) {
                    return false;
                }
                match until.recv_timeout(Duration::from_millis(40)) {
                    Err(RecvTimeoutError::Timeout) => {}
                    _ => return true,
                }
            }
        })
        .map_err(|_| "无法监视 Studio 的保存提示，请手动退出后重试。")?;
    let yes = prompt();
    drop(stop);
    let stable = monitor.join().unwrap_or(false);
    if yes && !stable {
        return Err(
            "Studio 的窗口或保存提示发生了变化，未强制结束进程。请先处理提示并正常退出。".into(),
        );
    }
    Ok(yes)
}

pub(super) fn offer(
    hwnd: usize,
    target: &Path,
    app: &Instance,
    window: HWND,
) -> Result<(), String> {
    if app.exited()? {
        return Ok(());
    }
    if !exact(app, target, window)? {
        return Err(timeout_message(app.pid, BUDGET));
    }
    post_progress(hwnd, 30, "旧版无法正常退出，等待确认...");
    const DEFAULT_NO: u32 = 0x100;
    let text = format!(
        "旧版 Studio 的内部消息窗口已丢失，正常退出已超时。\n\n{}\nPID {}\n\n是否结束这个旧版进程，再检查手柄恢复情况？\n未保存的布局可能丢失，Steam 设置可能要在下次启动时恢复。\n\n选「否」会保留进程并取消安装。",
        target.join(APP).display(),
        app.pid
    );
    if !confirm_while_stable(app.pid, window, || unsafe {
        MessageBoxW(
            hwnd as HWND,
            wide(&text).as_ptr(),
            wide("是否结束无响应的旧版 Studio？").as_ptr(),
            MB_YESNO | MB_ICONWARNING | DEFAULT_NO | FOREGROUND,
        ) == IDYES
    })? {
        return Err(CANCELLED.into());
    }
    if app.exited()? {
        return Ok(());
    }
    // Request this right only after the user explicitly chooses Yes. Keep the
    // original handle throughout so PID reuse cannot retarget the operation.
    const PROCESS_TERMINATE: u32 = 1;
    let raw = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE,
            0,
            app.pid,
        )
    };
    if raw.is_null() {
        return if app.exited()? {
            Ok(())
        } else {
            Err(format!(
                "无法结束已确认的旧版进程（PID {}）。请手动退出后重试。",
                app.pid
            ))
        };
    }
    let selected = Instance {
        pid: app.pid,
        process: unsafe { OwnedHandle::from_raw_handle(raw) },
    };
    let original = created(app.process.as_raw_handle());
    if original.is_none()
        || original != created(raw)
        || app.exited()?
        || !exact(&selected, target, window)?
    {
        return Err("Studio 进程、窗口或安装记录已变化，已停止更新。".into());
    }
    post_progress(hwnd, 30, "正在结束已确认的旧版进程...");
    if unsafe { TerminateProcess(raw, 1223) } == 0 && !app.exited()? {
        return Err(format!(
            "旧版进程仍在运行（PID {}），请正常退出后重试。",
            app.pid
        ));
    }
    if unsafe { WaitForSingleObject(app.process.as_raw_handle(), 5000) } != 0 {
        return Err("未能确认旧版进程已结束，未替换程序文件。".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn present_dispatcher_changed_window_or_dialog_permanently_excludes_fallback() {
        let h = std::ptr::dangling_mut::<u8>().cast::<c_void>();
        let healthy = Windows {
            main: Some(h),
            dispatcher: true,
            ..Windows::default()
        };
        let broken = Windows {
            main: Some(h),
            ..Windows::default()
        };
        let mut e = Evidence::default();
        e.observe(&broken);
        e.observe(&broken);
        assert_eq!(e.candidate(), Some(h));
        for excluded in [
            healthy,
            Windows::default(),
            Windows {
                main: Some(h),
                blocked: true,
                ..Windows::default()
            },
            Windows {
                main: Some(h),
                dialog: true,
                ..Windows::default()
            },
            Windows {
                main: Some(std::ptr::dangling_mut::<u64>().cast()),
                ..Windows::default()
            },
        ] {
            let mut e = Evidence::default();
            e.observe(&broken);
            e.observe(&excluded);
            e.observe(&broken);
            assert_eq!(e.candidate(), None);
        }
    }

    #[test]
    fn independent_query_handles_identify_the_same_test_user_and_process() {
        let pid = std::process::id();
        let a = Instance::open(pid).unwrap().unwrap();
        let b = Instance::open(pid).unwrap().unwrap();
        assert!(same_user_and_session(&a));
        let time = created(a.process.as_raw_handle()).unwrap();
        assert_eq!(created(b.process.as_raw_handle()), Some(time));
    }
}

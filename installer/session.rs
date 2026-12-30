//! Process and window checks used by setup and uninstall. Never terminate a
//! process in this module. Only Setup may offer a separate legacy recovery.
use super::*;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::{Duration, Instant};

pub(crate) const BUDGET: Duration = Duration::from_secs(30);
const STARTUP_GRACE: Duration = Duration::from_millis(1500);
const GW_OWNER: u32 = 4;
const WAIT_TIMEOUT: u32 = 258;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetClassNameW(window: HWND, buf: *mut u16, max: i32) -> i32;
    fn IsWindowEnabled(window: HWND) -> i32;
}

pub(crate) struct Instance {
    pub(crate) pid: u32,
    pub(crate) process: OwnedHandle,
}

impl Instance {
    pub(crate) fn exited(&self) -> Result<bool, String> {
        match unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) } {
            0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(format!(
                "无法确认 Studio 是否已退出（PID {}）：{}",
                self.pid,
                std::io::Error::last_os_error()
            )),
        }
    }

    pub(crate) fn open(pid: u32) -> Result<Option<Self>, String> {
        let raw = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                0,
                pid,
            )
        };
        if raw.is_null() {
            let err = std::io::Error::last_os_error();
            // A snapshot can include a process that has already exited.
            if err.raw_os_error() == Some(87) && pid != 0 {
                return Ok(None);
            }
            return Err(format!(
                "无法检查 Studio（PID {pid}）：{err}。请先正常退出后重试。"
            ));
        }
        Ok(Some(Self {
            pid,
            process: unsafe { OwnedHandle::from_raw_handle(raw) },
        }))
    }

    pub(crate) fn image(&self) -> Result<PathBuf, String> {
        let mut path = vec![0u16; 32768];
        let mut n = path.len() as u32;
        if unsafe {
            QueryFullProcessImageNameW(self.process.as_raw_handle(), 0, path.as_mut_ptr(), &mut n)
        } == 0
        {
            return Err(format!(
                "无法读取 Studio 路径（PID {}）：{}",
                self.pid,
                std::io::Error::last_os_error()
            ));
        }
        Ok(PathBuf::from(OsString::from_wide(&path[..n as usize])))
    }
}

pub(crate) fn studio_name(name: &OsStr) -> bool {
    [
        APP,
        "SISRStudio.exe",
        "sisr-studio.exe",
        "SteamInputStudio.exe",
    ]
    .iter()
    .any(|n| name.eq_ignore_ascii_case(n))
}

pub(crate) fn same_folder(image: &Path, target: &Path) -> bool {
    let Some(folder) = image.parent() else {
        return false;
    };
    folder.as_os_str().eq_ignore_ascii_case(target.as_os_str())
        || matches!((folder.canonicalize(),target.canonicalize()),(Ok(a),Ok(b)) if a.as_os_str().eq_ignore_ascii_case(b.as_os_str()))
}

pub(crate) fn instances(target: &Path) -> Result<Vec<Instance>, String> {
    scan(target, |_, name| studio_name(name))
}

pub(crate) fn scan(
    target: &Path,
    matches: impl Fn(u32, &OsStr) -> bool,
) -> Result<Vec<Instance>, String> {
    let mut found = Vec::new();
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap.is_null() || snap as isize == -1 {
        return Err(format!(
            "无法检查运行中的程序：{}",
            std::io::Error::last_os_error()
        ));
    }
    let snap = unsafe { OwnedHandle::from_raw_handle(snap) };
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dw_size = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    let mut more = unsafe { Process32FirstW(snap.as_raw_handle(), &mut entry) };
    while more != 0 {
        let pid = entry.th32_process_id;
        let n = entry
            .sz_exe_file
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.sz_exe_file.len());
        if pid != std::process::id()
            && matches(pid, &OsString::from_wide(&entry.sz_exe_file[..n]))
            && let Some(app) = Instance::open(pid)?
        {
            let path = app.image();
            if !app.exited()? {
                let image = path?;
                // A reused PID can have an unrelated image. Recheck it on
                // the open handle and keep the handle until the wait ends.
                if image.file_name().is_some_and(|name| matches(pid, name)) {
                    if !same_folder(&image, target) {
                        return Err(format!(
                            "另一个目录的 Studio 或其组件仍在运行（PID {pid}）。\n{}\n\n请先保存布局并退出该程序，再重试。未关闭该程序。",
                            image.display()
                        ));
                    }
                    found.push(app);
                }
            }
        }
        more = unsafe { Process32NextW(snap.as_raw_handle(), &mut entry) };
    }
    let error = std::io::Error::last_os_error();
    if error.raw_os_error() != Some(18) {
        return Err(format!("未能完整检查运行中的程序：{error}"));
    }
    Ok(found)
}

pub(crate) fn ensure_idle(target: &Path) -> Result<(), String> {
    if let Some(app) = instances(target)?.first() {
        return Err(format!(
            "Studio 仍在运行或已重新启动（PID {}），请保存布局并退出后重试。",
            app.pid
        ));
    }
    Ok(())
}

pub(crate) fn helpers(target: &Path) -> Result<Vec<Instance>, String> {
    scan(target, |_, name| {
        ["GIH.Switch.exe", "GIH.Mapped.exe"]
            .iter()
            .any(|n| name.eq_ignore_ascii_case(n))
    })
}

pub(crate) fn ensure_helpers_idle(target: &Path) -> Result<(), String> {
    if let Some(helper) = helpers(target)?.first() {
        return Err(format!(
            "手柄组件还在退出（PID {}），请等设备恢复后重试。",
            helper.pid
        ));
    }
    Ok(())
}

#[derive(Default)]
pub(crate) struct Windows {
    pub(crate) pid: u32,
    pub(crate) main: Option<HWND>,
    pub(crate) dispatcher: bool,
    pub(crate) inconclusive: bool,
    pub(crate) dialog: bool,
    pub(crate) blocked: bool,
}

impl Windows {
    pub(crate) fn consider(
        &mut self,
        hwnd: HWND,
        class: &str,
        title: &str,
        owned: bool,
        enabled: bool,
        visible: bool,
    ) {
        self.inconclusive |= class.is_empty();
        self.dispatcher |= class == "Winit Thread Event Target";
        self.dialog |= class == "#32770";
        if class == "#32770" && visible {
            self.blocked = true;
        }
        let studio = title == "SISR Studio"
            || title
                .strip_prefix("SISR Studio ")
                .is_some_and(|v| v.starts_with(|c: char| c.is_ascii_digit()));
        if class == "Window Class" && studio && !owned {
            if !enabled || self.main.is_some() {
                self.blocked = true;
            }
            self.main = Some(hwnd);
        }
    }

    pub(crate) fn inspect(pid: u32) -> Result<Self, String> {
        let mut windows = Self {
            pid,
            ..Self::default()
        };
        if unsafe { EnumWindows(collect, (&mut windows as *mut Self) as LPARAM) } == 0 {
            return Err(format!(
                "无法检查 Studio 窗口（PID {pid}），请先退出程序再重试。"
            ));
        }
        Ok(windows)
    }

    pub(crate) fn eligible(&self) -> Result<Option<HWND>, String> {
        let pid = self.pid;
        if self.blocked {
            return Err(format!(
                "Studio 有待处理的对话框或多个窗口（PID {pid}）。请先确认保存提示并退出，再重试。"
            ));
        }
        Ok(self.main)
    }
}

unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> i32 {
    // EnumWindows calls us synchronously on this thread.
    let windows = unsafe { &mut *(data as *mut Windows) };
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
    }
    if pid != windows.pid {
        return 1;
    }
    let mut class = [0u16; 64];
    let mut title = [0u16; 64];
    unsafe {
        let nc = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
        let nt = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32).max(0) as usize;
        windows.consider(
            hwnd,
            &String::from_utf16_lossy(&class[..nc]),
            &String::from_utf16_lossy(&title[..nt]),
            !GetWindow(hwnd, GW_OWNER).is_null(),
            IsWindowEnabled(hwnd) != 0,
            IsWindowVisible(hwnd) != 0,
        );
    }
    1
}

// Do not bring a minimized or hidden Studio to the foreground. Recheck
// its identity and all open dialogs before posting a single ordinary close.
fn request_close(app: &Instance, window: HWND) -> Result<(), String> {
    if app.exited()? {
        return Ok(());
    }
    if Windows::inspect(app.pid)?.eligible()? != Some(window) {
        return if app.exited()? {
            Ok(())
        } else {
            Err("Studio 窗口已变化，请先退出后重试。".into())
        };
    }
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(window, &mut pid);
        if pid != app.pid || IsWindowEnabled(window) == 0 {
            return Err(format!(
                "Studio 窗口状态已改变（PID {}）。请处理保存提示后重试。",
                app.pid
            ));
        }
        if PostMessageW(window, WM_CLOSE, 0, 0) == 0 {
            let error = std::io::Error::last_os_error();
            if !app.exited()? {
                return Err(format!(
                    "无法请求 Studio 退出（PID {}）：{error}。请手动退出后重试。",
                    app.pid
                ));
            }
        }
    }
    Ok(())
}

pub(crate) fn timeout_message(pid: u32) -> String {
    format!("Studio 未能正常退出（PID {pid}）。请先在 Studio 中处理保存提示，再重试。")
}

pub(crate) fn wait_for_close(
    apps: &[Instance],
    budget: Duration,
    check: impl Fn() -> Result<(), String>,
    mut observe: impl FnMut(&Windows) -> Option<HWND>,
) -> Result<Option<HWND>, String> {
    let mut candidate = None;
    let start = Instant::now();
    let mut requested = Vec::new();
    loop {
        check()?;
        let mut live = None;
        let mut windows = Vec::new();
        for app in apps {
            if app.exited()? {
                continue;
            }
            live = Some(app.pid);
            let sent = requested.contains(&app.pid);
            if !sent || apps.len() == 1 {
                let snapshot = Windows::inspect(app.pid)?;
                if apps.len() == 1 {
                    candidate = observe(&snapshot);
                }
                if !sent && let Some(window) = snapshot.eligible()? {
                    windows.push((app, window));
                }
            }
        }
        let Some(pid) = live else {
            return Ok(None);
        };
        let elapsed = start.elapsed();
        if elapsed >= budget {
            if budget == BUDGET
                && apps.len() == 1
                && requested.contains(&pid)
                && let Some(window) = candidate
            {
                return Ok(Some(window));
            }
            return Err(timeout_message(pid));
        }
        if requested.is_empty() && windows.is_empty() && elapsed >= STARTUP_GRACE {
            return Err(format!(
                "Studio 后台进程仍在运行（PID {pid}），但没有可安全关闭的主窗口。\n请等待后台清理完成，再重试。若持续出现，请保存其他工作并重启 Windows。"
            ));
        }
        // Validate the complete set first and post at most one close per
        // window. Child brokers with no UI exit when their parent releases.
        for (app, window) in windows {
            check()?;
            request_close(app, window)?;
            requested.push(app.pid);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

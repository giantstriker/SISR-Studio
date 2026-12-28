//! Upgrade handshake. Only a verified Studio main window gets WM_CLOSE.
//! Recovery touches a machine-wide lease, so another installation must also
//! be idle. A missing legacy dispatcher requires separate, explicit consent.
mod legacy;
use super::*;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::{Duration, Instant};

pub(super) const FOREGROUND: u32 = 0x10000;
pub(super) const CANCELLED: &str = "已取消安装";
const BUDGET: Duration = Duration::from_secs(30);
const STARTUP_GRACE: Duration = Duration::from_millis(1500);
const GW_OWNER: u32 = 4;
const WAIT_TIMEOUT: u32 = 258;
const SW_RESTORE: i32 = 9;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetClassNameW(window: HWND, buf: *mut u16, max: i32) -> i32;
    fn IsWindowEnabled(window: HWND) -> i32;
    fn IsIconic(window: HWND) -> i32;
    fn ShowWindowAsync(window: HWND, how: i32) -> i32;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Wait {
    Idle,
    Active,
    Cancelling,
}

impl Wait {
    pub(super) fn cancel(&mut self) -> bool {
        if *self != Self::Active {
            return false;
        }
        *self = Self::Cancelling;
        true
    }

    fn finish<T>(&mut self, result: Result<T, String>) -> Result<T, String> {
        // Close the cancellation window and consume the last cancellation
        // atomically before driver recovery / file publication may begin.
        if std::mem::replace(self, Self::Idle) == Self::Cancelling {
            Err(CANCELLED.into())
        } else {
            result
        }
    }
}

struct Instance {
    pid: u32,
    process: OwnedHandle,
}

impl Instance {
    fn exited(&self) -> Result<bool, String> {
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

    fn open(pid: u32) -> Result<Option<Self>, String> {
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

    fn image(&self) -> Result<PathBuf, String> {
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

fn studio_name(name: &OsStr) -> bool {
    [
        APP,
        "SISRStudio.exe",
        "sisr-studio.exe",
        "SteamInputStudio.exe",
    ]
    .iter()
    .any(|n| name.eq_ignore_ascii_case(n))
}

fn same_folder(image: &Path, target: &Path) -> bool {
    let Some(folder) = image.parent() else {
        return false;
    };
    folder.as_os_str().eq_ignore_ascii_case(target.as_os_str())
        || matches!((folder.canonicalize(),target.canonicalize()),(Ok(a),Ok(b)) if a.as_os_str().eq_ignore_ascii_case(b.as_os_str()))
}

fn instances(target: &Path) -> Result<Vec<Instance>, String> {
    scan(target, |_, name| studio_name(name))
}

fn scan(target: &Path, matches: impl Fn(u32, &OsStr) -> bool) -> Result<Vec<Instance>, String> {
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
                            "另一个目录的 Studio 或其组件仍在运行（PID {pid}）。\n{}\n\n请先保存布局并退出该程序，再重试。安装程序没有关闭它。",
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

pub(super) fn ensure_idle(target: &Path) -> Result<(), String> {
    if let Some(app) = instances(target)?.first() {
        return Err(format!(
            "Studio 仍在运行或已重新启动（PID {}），请保存布局并退出后重试。",
            app.pid
        ));
    }
    Ok(())
}

fn helpers(target: &Path) -> Result<Vec<Instance>, String> {
    scan(target, |_, name| {
        ["GIH.Switch.exe", "GIH.Mapped.exe"]
            .iter()
            .any(|n| name.eq_ignore_ascii_case(n))
    })
}

pub(super) fn ensure_helpers_idle(target: &Path) -> Result<(), String> {
    if let Some(helper) = helpers(target)?.first() {
        return Err(format!(
            "手柄组件还在退出（PID {}），请等设备恢复后重试。",
            helper.pid
        ));
    }
    Ok(())
}

pub(super) fn wait_helpers(hwnd: usize, target: &Path) -> Result<(), String> {
    let apps = helpers(target)?;
    let start = Instant::now();
    let mut previous = None;
    loop {
        let mut pending = false;
        for app in &apps {
            pending |= !app.exited()?;
        }
        if !pending || start.elapsed() >= Duration::from_secs(15) {
            return ensure_helpers_idle(target);
        }
        let left = 15u64.saturating_sub(start.elapsed().as_secs());
        if previous != Some(left) {
            previous = Some(left);
            post_progress(hwnd, 31, &format!("等待手柄组件自行退出 · 剩余 {left} 秒"));
        }
        std::thread::sleep(Duration::from_millis(125));
    }
}

#[derive(Default)]
struct Windows {
    pid: u32,
    main: Option<HWND>,
    dispatcher: bool,
    inconclusive: bool,
    dialog: bool,
    blocked: bool,
}

impl Windows {
    fn consider(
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
            || title.strip_prefix("SISR Studio ")
                .is_some_and(|v| v.starts_with(|c: char| c.is_ascii_digit()));
        if class == "Window Class" && studio && !owned {
            if !enabled || self.main.is_some() {
                self.blocked = true;
            }
            self.main = Some(hwnd);
        }
    }

    fn inspect(pid: u32) -> Result<Self, String> {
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

    fn eligible(&self) -> Result<Option<HWND>, String> {
        let pid = self.pid;
        if self.blocked {
            return Err(format!(
                "Studio 有待处理的对话框或多个窗口（PID {pid}）。请先确认保存提示并退出，再重试安装。"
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

#[derive(PartialEq, Eq, Debug)]
enum Step {
    Restore,
    Recheck,
    Close,
}

fn next_step(hidden: bool, restoring: Option<Duration>) -> Step {
    if !hidden {
        return Step::Close;
    }
    match restoring {
        None => Step::Restore,
        Some(elapsed) if elapsed < STARTUP_GRACE => Step::Recheck,
        // A background-only version can intentionally keep its window hidden.
        // Its own close callback still makes the save / exit decision.
        Some(_) => Step::Close,
    }
}

fn request_close(
    app: &Instance,
    window: HWND,
    reveal: bool,
    restoring: &mut std::collections::HashMap<(u32, HWND), Instant>,
) -> Result<bool, String> {
    if app.exited()? {
        return Ok(true);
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
        // ShowWindowAsync is queued on a different thread. A WM_CLOSE posted
        // in the same pass can arrive first. Re-enumerate (including dialogs)
        // before sending it. All instances continue to share the same deadline.
        let key = (app.pid, window);
        let hidden = reveal && (IsWindowVisible(window) == 0 || IsIconic(window) != 0);
        match next_step(hidden, restoring.get(&key).map(Instant::elapsed)) {
            Step::Restore => {
                ShowWindowAsync(window, SW_RESTORE);
                restoring.insert(key, Instant::now());
                return Ok(false);
            }
            Step::Recheck => return Ok(false),
            Step::Close => {}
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
    Ok(true)
}

fn timeout_message(pid: u32, budget: Duration) -> String {
    format!(
        "Studio 未在 {} 秒内退出（PID {pid}）。\n请检查 Studio 保存提示，等手柄恢复完成后重试。\n未强制结束进程，也未替换安装文件。",
        budget.as_secs()
    )
}

fn wait_for_exit(
    apps: &[Instance],
    budget: Duration,
    reveal: bool,
    cancelled: impl Fn() -> bool,
    mut progress: impl FnMut(u64),
) -> Result<Option<HWND>, String> {
    let mut evidence = legacy::Evidence::default();
    let start = Instant::now();
    let mut requested = Vec::new();
    let mut restoring = std::collections::HashMap::new();
    let mut previous = None;
    loop {
        if cancelled() {
            return Err(CANCELLED.into());
        }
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
                    evidence.observe(&snapshot);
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
            if reveal
                && budget == BUDGET
                && apps.len() == 1
                && requested.contains(&pid)
                && let Some(window) = evidence.candidate()
            {
                return Ok(Some(window));
            }
            return Err(timeout_message(pid, budget));
        }
        if requested.is_empty() && windows.is_empty() && elapsed >= STARTUP_GRACE {
            return Err(format!(
                "Studio 后台进程仍在运行（PID {pid}），但没有可安全关闭的主窗口。\n请等待后台清理完成，再重试。若持续出现，请保存其他工作并重启 Windows。"
            ));
        }
        let left = budget.as_secs().saturating_sub(elapsed.as_secs());
        if previous != Some(left) {
            progress(left);
            previous = Some(left);
        }
        // Validate the complete set first and post at most one close per
        // window. Child brokers with no UI exit when their parent releases.
        for (app, window) in windows {
            if cancelled() {
                return Err(CANCELLED.into());
            }
            if request_close(app, window, reveal, &mut restoring)? {
                requested.push(app.pid);
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn confirm_set(apps: &[Instance], current: &[Instance]) -> Result<(), String> {
    // A different PID after the prompt needs fresh consent. Disappeared
    // processes are harmless. Only the original, held handles receive WM_CLOSE.
    for next in current {
        if !apps.iter().any(|p| p.pid == next.pid) {
            return Err(format!(
                "检测到新启动的 Studio（PID {}），请先退出后重试。",
                next.pid
            ));
        }
    }
    Ok(())
}

fn consent_text(apps: &[Instance]) -> String {
    let ids = apps
        .iter()
        .map(|a| a.pid.to_string())
        .collect::<Vec<_>>()
        .join("、");
    format!(
        "此目录有 {} 个 Studio 进程（PID {ids}），主窗口可能已隐藏。\n\n是否请求这些实例正常退出并继续安装？请先保存更改。若出现保存提示，请在 Studio 中确认。\n\n本次只请求正常退出。取消等待将停止安装，已发送的退出请求无法撤回。",
        apps.len()
    )
}

pub(super) fn close(hwnd: usize, target: &Path) -> Result<bool, String> {
    let apps = instances(target)?;
    // Reject an unrelated active helper before asking any Studio to exit.
    let _ = helpers(target)?;
    if apps.is_empty() {
        return Ok(false);
    }
    let text = consent_text(&apps);
    let answer = unsafe {
        MessageBoxW(
            hwnd as HWND,
            wide(&text).as_ptr(),
            wide("关闭正在运行的 SISR Studio").as_ptr(),
            MB_YESNO | MB_ICONWARNING | FOREGROUND,
        )
    };
    if answer != IDYES {
        return Err(CANCELLED.into());
    }
    confirm_set(&apps, &instances(target)?)?;
    state().lock().unwrap().wait = Wait::Active;
    let result = wait_for_exit(
        &apps,
        BUDGET,
        true,
        || state().lock().unwrap().wait == Wait::Cancelling,
        |secs| {
            let text = format!("等待 Studio 退出 · 剩余 {secs} 秒，请确认保存提示");
            post_progress(hwnd, 25 + ((BUDGET.as_secs() - secs) / 5) as i32, &text);
        },
    );
    let result = state().lock().unwrap().wait.finish(result);
    let result = result.and_then(|candidate| match candidate {
        Some(window) => legacy::offer(hwnd, target, &apps[0], window),
        None => Ok(()),
    });
    post_progress(
        hwnd,
        if result.is_ok() { 30 } else { 0 },
        if result.is_ok() {
            "正在确认退出状态..."
        } else {
            "正在清理临时文件..."
        },
    );
    result.map(|_| true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn PeekMessageW(msg: *mut MSG, window: HWND, min: u32, max: u32, remove: u32) -> i32;
    }

    #[test]
    fn scoped_by_real_install_folder_and_known_file_names() {
        let folder = Path::new(r"C:\Program Files\SISR Studio");
        assert!(same_folder(
            Path::new(r"c:\PROGRAM FILES\SISR Studio\SISR Studio.exe"),
            folder
        ));
        assert!(!same_folder(
            Path::new(r"C:\Program Files\SISR Studio 2\SISR Studio.exe"),
            folder
        ));
        for image in [
            APP,
            "sisr-studio.exe",
            "SISRSTUDIO.EXE",
            "SteamInputStudio.exe",
        ] {
            assert!(studio_name(OsStr::new(image)));
        }
        for image in [
            "SISR Studio.exe.bak",
            "SISR.Studio.QA.exe",
            "Steam Input Studio Rust.exe",
            "GIH.Switch.exe",
            "SISR-Studio-Setup-win-x64.exe",
        ] {
            assert!(!studio_name(OsStr::new(image)));
        }
    }

    #[test]
    fn versioned_main_is_eligible_but_setup_is_not() {
        let h = std::ptr::dangling_mut();
        let mut w = Windows::default();
        w.consider(h, "Window Class", "SISR Studio Setup", false, true, true);
        assert_eq!(w.main, None);
        w.consider(h, "Window Class", "SISR Studio 0.2.2 Alpha", false, true, true);
        assert_eq!(w.main, Some(h));
        assert!(!w.blocked);
    }

    #[test]
    fn hidden_main_is_eligible_but_never_discard_prompts_or_overlays() {
        let h = std::ptr::dangling_mut();
        let mut w = Windows::default();
        w.consider(h, "SDL_app", "SISR Studio", false, true, true);
        w.consider(h, "Window Class", "SISR Studio", true, true, true);
        w.consider(h, "Window Class", "Other", false, true, true);
        assert_eq!(w.main, None);
        w.consider(h, "Window Class", "SISR Studio", false, true, false);
        assert_eq!(w.main, Some(h));
        assert!(!w.blocked);
        w.consider(h, "#32770", "SISR Studio", false, true, true);
        assert!(w.blocked);
        let mut w = Windows::default();
        w.consider(h, "Window Class", "SISR Studio", false, false, true);
        assert!(w.blocked);
        let mut w = Windows::default();
        for _ in 0..2 {
            w.consider(h, "Window Class", "SISR Studio", false, true, true);
        }
        assert!(w.blocked);
    }

    #[test]
    fn asynchronous_restore_is_rechecked_before_posting_close() {
        assert_eq!(next_step(false, None), Step::Close);
        assert_eq!(next_step(true, None), Step::Restore);
        assert_eq!(next_step(true, Some(Duration::ZERO)), Step::Recheck);
        assert_eq!(
            next_step(true, Some(Duration::from_millis(250))),
            Step::Recheck
        );
        assert_eq!(
            next_step(false, Some(Duration::from_millis(300))),
            Step::Close
        );
        assert_eq!(next_step(true, Some(STARTUP_GRACE)), Step::Close);
    }

    #[test]
    fn cancelled_or_failed_wait_cannot_commit_even_if_process_just_exited() {
        let mut state = Wait::Idle;
        assert!(!state.cancel());
        state = Wait::Active;
        assert!(state.cancel());
        assert!(!state.cancel());
        assert_eq!(state.finish(Ok(())), Err(CANCELLED.into()));
        assert_eq!(state, Wait::Idle);
        state = Wait::Active;
        assert!(state.finish::<()>(Err("timeout".into())).is_err());
        assert!(!state.cancel());
        assert_eq!(
            wait_for_exit(&[], BUDGET, false, || false, |_| panic!("no wait")),
            Ok(None)
        );
        assert_eq!(
            wait_for_exit(&[], BUDGET, false, || true, |_| panic!("no wait")),
            Err(CANCELLED.into())
        );
    }

    // A disposable child, never the installed program, owns a real hidden
    // top-level window of the class and title used by Slint / winit on Windows.
    fn hidden_child(veto: bool) {
        let cls = wide("Window Class");
        let inst = unsafe { GetModuleHandleW(null()) };
        let mut wc: WNDCLASSEXW = unsafe { std::mem::zeroed() };
        wc.cb_size = std::mem::size_of::<WNDCLASSEXW>() as u32;
        wc.h_instance = inst;
        wc.lpsz_class_name = cls.as_ptr();
        wc.lpfn_wnd_proc = Some(DefWindowProcW);
        assert_ne!(unsafe { RegisterClassExW(&wc) }, 0);
        let window = unsafe {
            CreateWindowExW(
                0,
                cls.as_ptr(),
                wide("SISR Studio").as_ptr(),
                0,
                0,
                0,
                80,
                40,
                null_mut(),
                null_mut(),
                inst,
                null_mut(),
            )
        };
        assert!(!window.is_null());
        assert_eq!(unsafe { IsWindowVisible(window) }, 0);
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        let start = Instant::now();
        let mut received = None;
        // Pin the vetoing window until the parent actually observed the result.
        // If the parent exits, its stdin pipe closes and the child fails promptly.
        let release = veto.then(|| {
            std::thread::spawn(|| {
                let mut byte = [0u8];
                std::io::Read::read_exact(&mut std::io::stdin(), &mut byte).unwrap();
                assert_eq!(byte, [1]);
            })
        });
        loop {
            if unsafe { PeekMessageW(&mut msg, window, WM_CLOSE, WM_CLOSE, 1) } != 0 {
                assert_eq!(msg.message, WM_CLOSE);
                assert!(received.is_none(), "duplicate close request");
                received = Some(Instant::now());
            }
            if received.is_some()
                && release.as_ref().is_none_or(|signal| signal.is_finished())
            {
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "child timed out waiting for WM_CLOSE or test release"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        if let Some(signal) = release {
            signal.join().unwrap();
        }
        assert_eq!(
            unsafe { PeekMessageW(&mut msg, window, WM_CLOSE, WM_CLOSE, 1) },
            0,
            "duplicate close request"
        );
        unsafe {
            DestroyWindow(window);
        }
    }

    #[test]
    fn real_hidden_window_exits_once_and_veto_is_respected() {
        const MODE: &str = "SISR_SETUP_TEST_CHILD_MODE";
        if let Ok(mode) = std::env::var(MODE) {
            if mode == "late" {
                std::thread::sleep(Duration::from_millis(400));
            }
            return hidden_child(mode == "veto");
        }
        let exe = std::env::current_exe().unwrap();
        let spawn = |mode: &str| {
            Command::new(&exe)
                .args([
                    "--exact",
                    "studio_exit::tests::real_hidden_window_exits_once_and_veto_is_respected",
                ])
                .env(MODE, mode)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .unwrap()
        };
        let dir = exe.parent().unwrap();
        for mode in ["accept", "veto"] {
            let mut child = spawn(mode);
            let only_child =
                |pid: u32, name: &OsStr| pid == child.id() && Some(name) == exe.file_name();
            assert!(
                scan(&dir.join("not-the-target"), only_child)
                    .err()
                    .unwrap()
                    .contains(&child.id().to_string())
            );
            let mut apps = scan(dir, only_child).unwrap();
            assert_eq!(apps.len(), 1);
            let app = &apps[0];
            assert_eq!(
                app.image().unwrap().canonicalize().unwrap(),
                exe.canonicalize().unwrap()
            );
            let start = Instant::now();
            while Windows::inspect(child.id())
                .unwrap()
                .eligible()
                .unwrap()
                .is_none()
            {
                assert!(start.elapsed() < Duration::from_secs(8));
                std::thread::sleep(Duration::from_millis(10));
            }
            let budget = if mode == "veto" {
                Duration::from_secs(1)
            } else {
                Duration::from_secs(4)
            };
            let mut late = None;
            if mode == "accept" {
                let next = spawn("late");
                let snapshot = scan(dir, |pid, n| {
                    (pid == child.id() || pid == next.id()) && Some(n) == exe.file_name()
                })
                .unwrap();
                assert_eq!(snapshot.len(), 2);
                assert!(
                    confirm_set(&apps, &snapshot)
                        .unwrap_err()
                        .contains(&next.id().to_string())
                );
                apps = snapshot;
                let text = consent_text(&apps);
                assert!(
                    text.contains(&child.id().to_string()) && text.contains(&next.id().to_string())
                );
                assert!(confirm_set(&apps, &apps[..1]).is_ok());
                late = Some(next);
            }
            let result = wait_for_exit(&apps, budget, false, || false, |_| {});
            if mode == "accept" {
                assert_eq!(result.unwrap(), None);
            } else {
                assert!(result.unwrap_err().contains(&format!("PID {}", child.id())));
                assert!(child.try_wait().unwrap().is_none());
                std::io::Write::write_all(&mut child.stdin.take().unwrap(), &[1]).unwrap();
            }
            assert!(child.wait().unwrap().success());
            if let Some(mut next) = late {
                assert!(next.wait().unwrap().success());
            }
            assert!(apps.iter().all(|p| p.exited().unwrap()));
        }
    }
}

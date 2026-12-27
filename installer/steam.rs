//! Register only through the installed Studio executable as the desktop user.
//! Never run it as the administrator who entered alternate UAC credentials.
use super::status::Status;
use super::*;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

const CHECKED_BY_DEFAULT: bool = true;

#[repr(C)]
struct Startup {
    size: u32,
    reserved: *mut u16,
    desktop: *mut u16,
    title: *mut u16,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    cols: u32,
    rows: u32,
    fill: u32,
    flags: u32,
    show: u16,
    reserved_size: u16,
    reserved_bytes: *mut u8,
    stdin: HANDLE,
    stdout: HANDLE,
    stderr: HANDLE,
}
#[repr(C)]
struct Process {
    process: HANDLE,
    thread: HANDLE,
    pid: u32,
    tid: u32,
}
#[link(name = "user32")]
unsafe extern "system" {
    fn GetShellWindow() -> HWND;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetExitCodeProcess(process: HANDLE, code: *mut u32) -> i32;
}
#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(process: HANDLE, access: u32, result: *mut HANDLE) -> i32;
    fn GetTokenInformation(
        token: HANDLE,
        class: i32,
        result: *mut c_void,
        size: u32,
        used: *mut u32,
    ) -> i32;
    fn CreateProcessWithTokenW(
        token: HANDLE,
        flags: u32,
        app: *const u16,
        command: *mut u16,
        creation: u32,
        environment: *mut c_void,
        cwd: *const u16,
        start: *const Startup,
        out: *mut Process,
    ) -> i32;
}
#[link(name = "userenv")]
unsafe extern "system" {
    fn CreateEnvironmentBlock(block: *mut *mut c_void, token: HANDLE, inherit: i32) -> i32;
    fn DestroyEnvironmentBlock(block: *mut c_void) -> i32;
}

fn desktop_user() -> Option<OwnedHandle> {
    let mut pid = 0;
    unsafe {
        let shell = GetShellWindow();
        if shell.is_null() || GetWindowThreadProcessId(shell, &mut pid) == 0 || pid == 0 {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let process = OwnedHandle::from_raw_handle(process);
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        if QueryFullProcessImageNameW(process.as_raw_handle(), 0, buf.as_mut_ptr(), &mut n) == 0
            || !OsString::from_wide(buf.get(..n as usize)?)
                .eq_ignore_ascii_case(system_dir().parent()?.join("explorer.exe").as_os_str())
        {
            return None;
        }
        let mut token = null_mut();
        // TOKEN_QUERY | TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY
        if OpenProcessToken(process.as_raw_handle(), 0x0b, &mut token) == 0 || token.is_null() {
            return None;
        }
        let token = OwnedHandle::from_raw_handle(token);
        let mut elevated = 1u32;
        let mut size = 0;
        if GetTokenInformation(
            token.as_raw_handle(),
            20,
            (&mut elevated as *mut u32).cast(),
            4,
            &mut size,
        ) == 0
            || size != 4
            || elevated != 0
        {
            return None;
        }
        Some(token)
    }
}

fn launch(stage: &Path, exe: &Path) -> Option<Status> {
    let user = desktop_user()?;
    let cwd = exe.parent()?;
    check_path(cwd).ok()?;
    if exe.file_name() != Some(OsStr::new("SISR Studio.exe")) {
        return None;
    }
    // Recompare the published executable with the original package and deny
    // writes/deletes until the helper exits. Never use a path from preferences.
    let _program = verified_copy(&stage.join("SISR Studio.exe"), exe, false).ok()?;
    let app = wide(exe.to_str()?);
    let dir = wide(cwd.to_str()?);
    let mut command = wide(&format!("\"{}\" --setup-steam", exe.to_str()?));
    unsafe {
        let mut start: Startup = std::mem::zeroed();
        start.size = std::mem::size_of::<Startup>() as u32;
        let mut child: Process = std::mem::zeroed();
        let mut env = null_mut();
        if CreateEnvironmentBlock(&mut env, user.as_raw_handle(), 0) == 0 {
            return None;
        }
        let launched = CreateProcessWithTokenW(
            user.as_raw_handle(),
            0,
            app.as_ptr(),
            command.as_mut_ptr(),
            CREATE_NO_WINDOW | 0x400,
            env,
            dir.as_ptr(),
            &start,
            &mut child,
        );
        DestroyEnvironmentBlock(env);
        if launched == 0 {
            return None;
        }
        let process = OwnedHandle::from_raw_handle(child.process);
        let _thread = OwnedHandle::from_raw_handle(child.thread);
        // The user may take time to save a game before retrying. Never report
        // completion or start another helper while this one can still write.
        if WaitForSingleObject(process.as_raw_handle(), u32::MAX) != 0 {
            return Some(Status::Unverified);
        }
        let mut code = 0;
        if GetExitCodeProcess(process.as_raw_handle(), &mut code) == 0 {
            return Some(Status::Unverified);
        }
        Some(Status::from(code as i32))
    }
}

pub fn default_check() -> WPARAM {
    if CHECKED_BY_DEFAULT { BST_CHECKED } else { 0 }
}

pub fn register(hwnd: usize, stage: &Path, exe: &Path, enabled: bool) -> Option<Status> {
    register_with(enabled, || {
        post_progress(hwnd, 98, "正在核对 Steam 库中的非 Steam 游戏入口…");
        launch(stage, exe).unwrap_or(Status::Failed)
    })
}
fn register_with(enabled: bool, run: impl FnOnce() -> Status) -> Option<Status> {
    enabled.then(run)
}

pub fn result(status: Option<Status>, reboot: bool) -> (String, bool) {
    use Status::*;
    let (line, warn) = match status {
        Some(Added) => (
            "已将 SISR Studio 添加到 Steam 库，可在非 Steam 游戏中找到。",
            false,
        ),
        Some(Updated) => (
            "已更新 Steam 库中的原入口，保留名称、编号和布局关联。",
            false,
        ),
        Some(Present) => ("Steam 库中已有可用入口，未重复添加。", false),
        Some(Artwork) => ("Steam 入口已核对。部分封面未能添加，已有图片会保留。", true),
        Some(NoSteam) => (
            "未在当前 Windows 用户下找到 Steam。安装并登录后可手动添加。",
            true,
        ),
        Some(NoAccount) => ("无法确认唯一的 Steam 账号。请登录目标账号后重试。", true),
        Some(Busy) => ("Steam 正在运行，未完成登记。可退出 Steam 后重试。", true),
        Some(RecoveryRequired) => (
            "检测到上次登记中断。请先退出 Steam，暂勿新增入口。\n请保留账号 config 目录中的 .sisr-shortcuts.original 和 shortcuts.vdf（如有）。在 Steam 关闭时重试安装，原库缺失且备份一致时可自动恢复。若仍提示中断，请先核对并备份两份文件。",
            true,
        ),
        Some(Conflict) => (
            "库文件格式、同名入口、自定义工作目录或启动参数存在冲突，未覆盖。请检查 Steam 库。",
            true,
        ),
        Some(Failed) => (
            "未能在桌面用户下完成 Steam 登记。请检查账号、目录权限和已有入口。",
            true,
        ),
        Some(Unverified) => (
            "未确认 Steam 已保存入口。请先检查游戏库，避免重复添加。",
            true,
        ),
        None => ("已按选择跳过添加到 Steam 库。", false),
    };
    let mut msg = String::from(line);
    if warn && !matches!(status, Some(Artwork | RecoveryRequired)) {
        msg.push_str("\n若库中没有入口，可在 Steam 中选择「添加非 Steam 游戏」，浏览到安装目录下的 SISR Studio.exe。");
    }
    if reboot {
        msg.push_str("\n\n驱动安装要求重启 Windows。请重启后再启动 SISR Studio。");
    } else if status != Some(RecoveryRequired) {
        msg.push_str("\n\n请重启 Steam 后再启动 SISR Studio。");
    }
    (msg, warn)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_enabled_opt_out_makes_no_calls() {
        assert_eq!(default_check(), BST_CHECKED);
        assert_eq!(register_with(false, || panic!()), None);
        for n in 40..=49 {
            let status = Status::from(n);
            assert_eq!(register_with(true, || status), Some(status));
        }
    }
    #[test]
    fn reports_only_verified_success_and_preserves_reboot() {
        for n in 40..=49 {
            let status = Status::from(n);
            assert_eq!(status as i32, n);
            let (text, warn) = result(Some(status), true);
            assert!(text.contains("重启 Windows"));
            assert_eq!(warn, n >= 43);
        }
        let (recovery, warn) = result(Some(Status::from(50)), false);
        assert!(warn && recovery.contains(".sisr-shortcuts.original"));
        assert!(!recovery.contains("添加非 Steam 游戏") && !recovery.contains("请重启 Steam"));
        assert_eq!(Status::from(0), Status::Failed);
        assert_eq!(Status::from(-1), Status::Failed);
        assert!(result(None, false).0.contains("跳过"));
        assert!(
            !result(Some(Status::Unverified), false)
                .0
                .contains("已将 SISR Studio 添加")
        );
        assert_eq!(std::mem::size_of::<Startup>(), 104);
        assert_eq!(std::mem::size_of::<Process>(), 24);
    }
}

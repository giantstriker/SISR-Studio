//! GIH protocol v3. The elevated broker is never an input reader.
use super::{Guid, device_paths, unwide, wide};
use std::{
    ffi::OsString,
    fs::File,
    os::windows::{
        ffi::OsStringExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::{Diagnostics::ToolHelp::*, IO::DeviceIoControl, Threading::*},
};
type Res<T> = Result<T, String>;
const CLAIM: u32 = 0xb20;
const STOP: u32 = 0xb21;
const QUERY: u32 = 0xb22;
const RENEW: u32 = 0xb23;
const ACK: u32 = 0x33484947;
const fn ctl(n: u32) -> u32 {
    (0x22 << 16) | (1 << 14) | (n << 2)
}
fn single<T>(mut v: Vec<T>) -> Res<T> {
    if v.len() != 1 {
        return Err(format!(
            "需要连接一只 USB DS4 (054C:09CC)，检测到 {} 只",
            v.len()
        ));
    }
    Ok(v.remove(0))
}
fn candidate(id: &str) -> bool {
    id.starts_with(r"HID\VID_054C&PID_09CC\")
}
fn endpoint() -> Res<String> {
    target().and_then(driver_path)
}
fn target() -> Res<String> {
    let id = single(
        super::checked_pads()
            .ok_or("无法读取手柄列表")?
            .into_iter()
            .filter(|(id, path)| candidate(id) && super::wired_ds4(path))
            .map(|p| p.0)
            .collect(),
    )?;
    Ok(id)
}
fn driver_path(id: String) -> Res<String> {
    let guid = Guid {
        a: 0x47e9f044,
        b: 0x698e,
        c: 0x4c38,
        d: [0x9b, 0x0f, 0x46, 0x01, 0x2c, 0xc2, 0xde, 0xc1],
    };
    let mut paths = device_paths(guid, wide(&id).as_ptr());
    if paths.is_empty() {
        return Err(format!(
            "{} · 当前使用 HID，未检测到 GIH 过滤驱动接口",
            super::devices::detail(&id)
        ));
    }
    if paths.len() != 1 {
        return Err(format!(
            "{} · 未找到唯一的 GIH 驱动接口",
            super::devices::detail(&id)
        ));
    }
    Ok(paths.remove(0))
}
fn open(path: &str) -> Res<File> {
    File::open(path).map_err(|e| format!("GIH 控制接口不可用 · {e}"))
}
fn send(file: &File, n: u32, readers: Option<[usize; 2]>) -> Res<()> {
    let mut ack = 0u32;
    let mut size = 0;
    let (buf, len) = match &readers {
        Some(h) => (h.as_ptr().cast(), std::mem::size_of_val(h) as u32),
        None => (null(), 0),
    };
    let ok = unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            ctl(n),
            buf,
            len,
            (&mut ack as *mut u32).cast(),
            4,
            &mut size,
            null_mut(),
        )
    };
    if ok == 0 {
        return Err(format!(
            "GIH 操作失败 · {}",
            std::io::Error::last_os_error()
        ));
    }
    if (size, ack) != (4, ACK) {
        return Err("GIH 驱动协议不兼容".into());
    }
    Ok(())
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn ProcessIdToSessionId(pid: u32, session: *mut u32) -> i32;
    fn GetProcessTimes(
        process: *mut std::ffi::c_void,
        creation: *mut u64,
        exit: *mut u64,
        kernel: *mut u64,
        user: *mut u64,
    ) -> i32;
    fn GetCurrentProcess() -> *mut std::ffi::c_void;
    fn WaitForMultipleObjects(
        count: u32,
        handles: *const *mut std::ffi::c_void,
        wait_all: i32,
        ms: u32,
    ) -> u32;
}
#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(
        process: *mut std::ffi::c_void,
        desired: u32,
        token: *mut *mut std::ffi::c_void,
    ) -> i32;
    fn GetTokenInformation(
        token: *mut std::ffi::c_void,
        class: u32,
        info: *mut u8,
        len: u32,
        ret_len: *mut u32,
    ) -> i32;
    fn EqualSid(sid1: *mut std::ffi::c_void, sid2: *mut std::ffi::c_void) -> i32;
    fn GetSidSubAuthorityCount(sid: *mut std::ffi::c_void) -> *mut u8;
    fn GetSidSubAuthority(sid: *mut std::ffi::c_void, sub: u32) -> *mut u32;
}

const TOKEN_QUERY: u32 = 0x0008;
const TOKEN_USER_CLASS: u32 = 1;
const TOKEN_INTEGRITY_LEVEL_CLASS: u32 = 25;
const TOKEN_IS_APP_CONTAINER_CLASS: u32 = 29;
const SECURITY_MANDATORY_MEDIUM_RID: u32 = 0x2000;

#[repr(C)]
struct SidAndAttributes {
    sid: *mut std::ffi::c_void,
    attributes: u32,
}

fn token_info(token: *mut std::ffi::c_void, class: u32) -> Res<Vec<u8>> {
    let mut len = 0u32;
    unsafe {
        GetTokenInformation(token, class, null_mut(), 0, &mut len);
    }
    if len == 0 || len > 65536 {
        return Err("无法读取进程令牌信息".into());
    }
    let mut buf = vec![0u8; len as usize];
    if unsafe { GetTokenInformation(token, class, buf.as_mut_ptr(), len, &mut len) } == 0 {
        return Err("无法验证进程令牌信息".into());
    }
    Ok(buf)
}

fn open_token(process: *mut std::ffi::c_void) -> Res<OwnedHandle> {
    let mut tok = null_mut();
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut tok) } == 0 || tok.is_null() {
        return Err("无法打开进程访问令牌".into());
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(tok) })
}

fn verify_token_matches_current(target_proc: *mut std::ffi::c_void) -> Res<()> {
    let cur_tok = open_token(unsafe { GetCurrentProcess() })?;
    let tgt_tok = open_token(target_proc)?;

    let cur_user = token_info(cur_tok.as_raw_handle(), TOKEN_USER_CLASS)?;
    let tgt_user = token_info(tgt_tok.as_raw_handle(), TOKEN_USER_CLASS)?;
    let cur_sid = unsafe { (*(cur_user.as_ptr() as *const SidAndAttributes)).sid };
    let tgt_sid = unsafe { (*(tgt_user.as_ptr() as *const SidAndAttributes)).sid };
    if cur_sid.is_null() || tgt_sid.is_null() || unsafe { EqualSid(cur_sid, tgt_sid) } == 0 {
        return Err("拒绝不同用户 SID 的进程授权".into());
    }

    let app_container = token_info(tgt_tok.as_raw_handle(), TOKEN_IS_APP_CONTAINER_CLASS)?;
    if app_container.len() >= 4
        && u32::from_ne_bytes(app_container[..4].try_into().unwrap()) != 0
    {
        return Err("拒绝 AppContainer 进程授权".into());
    }

    let integrity = token_info(tgt_tok.as_raw_handle(), TOKEN_INTEGRITY_LEVEL_CLASS)?;
    let label_sid = unsafe { (*(integrity.as_ptr() as *const SidAndAttributes)).sid };
    if !label_sid.is_null() {
        let count_ptr = unsafe { GetSidSubAuthorityCount(label_sid) };
        if !count_ptr.is_null() {
            let count = unsafe { *count_ptr } as u32;
            if count > 0 {
                let rid_ptr = unsafe { GetSidSubAuthority(label_sid, count - 1) };
                if !rid_ptr.is_null() && unsafe { *rid_ptr } < SECURITY_MANDATORY_MEDIUM_RID {
                    return Err("拒绝低完整性级别进程授权".into());
                }
            }
        }
    }
    Ok(())
}

fn creation_time(h: *mut std::ffi::c_void) -> Res<u64> {
    let (mut c, mut e, mut k, mut u) = (0u64, 0u64, 0u64, 0u64);
    if unsafe { GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) } == 0 {
        return Err("无法读取进程创建时间".into());
    }
    Ok(c)
}

fn session(pid: u32) -> Res<u32> {
    let mut n = 0;
    if unsafe { ProcessIdToSessionId(pid, &mut n) } == 0 {
        return Err("无法确认进程所属会话".into());
    }
    Ok(n)
}

/// Handle-pinned process identity (PID + creation time + session + User SID + canonical image).
pub(crate) struct VerifiedProcess {
    handle: OwnedHandle,
    creation: u64,
}

impl VerifiedProcess {
    pub(crate) fn open(pid: u32, expected: &Path) -> Res<Self> {
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | 0x100000, 0, pid) };
        if h.is_null() {
            return Err("无法打开授权进程".into());
        }
        let handle = unsafe { OwnedHandle::from_raw_handle(h) };
        if session(pid)? != session(std::process::id())? {
            return Err("拒绝跨登录会话授权".into());
        }
        verify_token_matches_current(handle.as_raw_handle())?;
        let mut path = vec![0u16; 32768];
        let mut len = path.len() as u32;
        if unsafe { QueryFullProcessImageNameW(h, 0, path.as_mut_ptr(), &mut len) } == 0 {
            return Err("无法确认进程路径".into());
        }
        let actual = std::path::PathBuf::from(OsString::from_wide(&path[..len as usize]));
        if !expected.is_absolute() {
            return Err("需要绝对路径".into());
        }
        // QueryFullProcessImageName can resolve SUBST while current_exe retains it.
        let actual = actual.canonicalize().map_err(|e| e.to_string())?;
        let expected = expected.canonicalize().map_err(|e| e.to_string())?;
        if !actual
            .as_os_str()
            .eq_ignore_ascii_case(expected.as_os_str())
            || !alive(&handle)
        {
            return Err("进程路径不匹配或已退出".into());
        }
        let creation = creation_time(handle.as_raw_handle())?;
        Ok(Self {
            handle,
            creation,
        })
    }

    pub(crate) fn is_valid(&self) -> bool {
        alive(&self.handle)
            && creation_time(self.handle.as_raw_handle()).ok() == Some(self.creation)
    }

    pub(crate) fn as_raw_handle(&self) -> *mut std::ffi::c_void {
        self.handle.as_raw_handle()
    }
}

pub(super) fn process(pid: u32, expected: &Path) -> Res<OwnedHandle> {
    Ok(VerifiedProcess::open(pid, expected)?.handle)
}
pub(super) fn alive(p: &OwnedHandle) -> bool {
    unsafe { WaitForSingleObject(p.as_raw_handle(), 0) == WAIT_TIMEOUT }
}
pub(crate) fn verify_self() -> Res<VerifiedProcess> {
    VerifiedProcess::open(std::process::id(), &exe()?)
}
pub(crate) fn verify_steam() -> Res<VerifiedProcess> {
    let expected =
        crate::catalog::registered_steam_exe().ok_or("没有找到已注册的 Steam 安装路径")?;
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if raw == INVALID_HANDLE_VALUE {
        return Err("无法枚举 Steam 进程".into());
    }
    let snapshot = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut item = PROCESSENTRY32W::default();
    item.dwSize = std::mem::size_of_val(&item) as u32;
    let mut next = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut item) };
    let mut found = None;
    while next != 0 {
        if unwide(&item.szExeFile).eq_ignore_ascii_case("steam.exe")
            && let Ok(p) = VerifiedProcess::open(item.th32ProcessID, &expected)
        {
            if found.is_some() {
                return Err("检测到多个 Steam 主进程，未授权".into());
            }
            found = Some(p)
        }
        next = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut item) };
    }
    found.ok_or("请先启动已注册路径中的 Steam".into())
}
fn exe() -> Res<std::path::PathBuf> {
    std::env::current_exe().map_err(|e| e.to_string())
}
pub(crate) fn broker(args: &[OsString]) -> Res<()> {
    if args.len() != 2 {
        return Err("GIH 参数无效".into());
    }
    let pid = args[1]
        .to_str()
        .and_then(|v| v.parse::<u32>().ok())
        .ok_or("无效进程")?;
    let studio = VerifiedProcess::open(pid, &exe()?)?;
    let steam = verify_steam()?;
    let path = endpoint()?;
    let f = open(&path)?;
    send(
        &f,
        CLAIM,
        Some([
            studio.as_raw_handle() as usize,
            steam.as_raw_handle() as usize,
        ]),
    )?;
    let handles = [studio.as_raw_handle(), steam.as_raw_handle()];
    loop {
        let wait = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, 750) };
        // Only Studio can issue STOP. The broker can only renew. On owner
        // loss, end renewal and let the driver's existing 3-second lease expire.
        if !broker_should_renew(wait)? || !studio.is_valid() || !steam.is_valid()
            || endpoint().as_ref() != Ok(&path)
        {
            return Ok(());
        }
        if send(&f, RENEW, None).is_err() {
            return Ok(());
        }
    }
}
fn broker_should_renew(wait: u32) -> Res<bool> {
    match wait {
        WAIT_TIMEOUT => Ok(true),
        v if v == WAIT_OBJECT_0 || v == WAIT_OBJECT_0 + 1 => Ok(false),
        _ => Err("无法确认 GIH 授权进程，已停止续期，请等待驱动租期到期".into()),
    }
}

pub fn active() -> bool {
    endpoint()
        .and_then(|path| send(&open(&path)?, QUERY, None))
        .is_ok()
}
pub fn status() -> String {
    snapshot().0
}
pub fn snapshot() -> (String, bool, bool, bool) {
    let id = match target() {
        Ok(id) => id,
        Err(e) => return (e, false, false, false),
    };
    let (message, active, available) = match driver_path(id).and_then(|p| open(&p)) {
        Err(e) => (e, false, false),
        Ok(f) if send(&f, QUERY, None).is_ok() => (
            "GIH 已确认授权 · 其他程序的读取权限仍需实测".into(),
            true,
            true,
        ),
        Ok(_) => (
            "未取得 GIH 授权 · 请确认 Steam 已启动且驱动版本匹配".into(),
            false,
            true,
        ),
    };
    (message, active, available, true)
}
pub fn stop() -> Res<()> {
    let f = open(&endpoint()?)?;
    send(&f, STOP, None)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_live_broker_pair_can_renew() {
        assert!(broker_should_renew(WAIT_TIMEOUT).unwrap());
        for ended in [WAIT_OBJECT_0, WAIT_OBJECT_0 + 1] {
            assert!(!broker_should_renew(ended).unwrap());
        }
        assert!(broker_should_renew(u32::MAX).is_err());
        assert!(broker_should_renew(2).is_err());
    }
    #[test]
    fn ioctl_abi() {
        assert_eq!(
            [CLAIM, STOP, QUERY, RENEW].map(ctl),
            [0x226c80, 0x226c84, 0x226c88, 0x226c8c]
        );
    }
    #[test]
    fn exact_target() {
        assert!(candidate(r"HID\VID_054C&PID_09CC\A"));
        assert!(!candidate(r"HID\VID_054C&PID_09CC0\A"));
        assert!(!candidate(r"HID\VID_054C&PID_05C4\A"));
    }
    #[test]
    fn refuses_ambiguity() {
        assert!(single::<u8>(vec![]).is_err());
        assert!(single(vec![1, 2]).is_err());
        assert_eq!(single(vec![3]), Ok(3));
    }
    #[test]
    fn exact_process_path() {
        process(std::process::id(), &exe().unwrap()).unwrap();
        assert!(process(std::process::id(), Path::new("steam.exe")).is_err());
        let other = std::env::var_os("SystemRoot")
            .map(std::path::PathBuf::from)
            .unwrap()
            .join("System32")
            .join("kernel32.dll");
        assert!(other.is_file() && process(std::process::id(), &other).is_err());
    }
}

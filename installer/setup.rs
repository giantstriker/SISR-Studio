#![windows_subsystem = "windows"]
//! Native Win32 Rust installer for SISR Studio (~1 MB shell + appended payload.zip).
//! Zero .NET runtime, ComCtl32 v6 visual styles, full parity with the previous installer:
//! directory selection, running-process prompt, ZIP extraction, settings.json preservation,
//! HidHide & USB/IP overwrite/skip prompts, shortcuts & Add/Remove Programs registration.

use std::ffi::{OsStr, OsString, c_void};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};
use std::sync::{Mutex, OnceLock};

type HWND = *mut c_void;
type HINSTANCE = *mut c_void;
type HICON = *mut c_void;
type HCURSOR = *mut c_void;
type HBRUSH = *mut c_void;
type HFONT = *mut c_void;
type HMENU = *mut c_void;
type HDC = *mut c_void;
type HKEY = *mut c_void;
type HANDLE = *mut c_void;
type WPARAM = usize;
type LPARAM = isize;
type LRESULT = isize;

const PAYLOAD_MAGIC: &[u8; 8] = b"SISRPAYL";

const WS_OVERLAPPED: u32 = 0x0000_0000;
const WS_CAPTION: u32 = 0x00C0_0000;
const WS_SYSMENU: u32 = 0x0008_0000;
const WS_MINIMIZEBOX: u32 = 0x0002_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_CHILD: u32 = 0x4000_0000;
const WS_TABSTOP: u32 = 0x0001_0000;
const WS_BORDER: u32 = 0x0080_0000;
const WS_EX_CLIENTEDGE: u32 = 0x0000_0200;
const ES_AUTOHSCROLL: u32 = 0x0080;
const BS_PUSHBUTTON: u32 = 0x0000;
const BS_DEFPUSHBUTTON: u32 = 0x0001;
const BS_AUTOCHECKBOX: u32 = 0x0003;
const WM_CREATE: u32 = 0x0001;
const WM_DESTROY: u32 = 0x0002;
const WM_CLOSE: u32 = 0x0010;
const WM_SETFONT: u32 = 0x0030;
const WM_SETICON: u32 = 0x0080;
const WM_COMMAND: u32 = 0x0111;
const WM_CTLCOLORSTATIC: u32 = 0x0138;
const WM_APP: u32 = 0x8000;
const WM_APP_PROGRESS: u32 = WM_APP + 1;
const WM_APP_DONE: u32 = WM_APP + 2;
const WM_APP_ERROR: u32 = WM_APP + 3;
const BM_GETCHECK: u32 = 0x00F0;
const BM_SETCHECK: u32 = 0x00F1;
const BST_CHECKED: WPARAM = 1;
const PBM_SETRANGE: u32 = 0x0401;
const PBM_SETPOS: u32 = 0x0402;
const MB_OK: u32 = 0x0000_0000;
const MB_YESNO: u32 = 0x0000_0004;
const MB_ICONERROR: u32 = 0x0000_0010;
const MB_ICONQUESTION: u32 = 0x0000_0020;
const MB_ICONWARNING: u32 = 0x0000_0030;
const MB_ICONINFORMATION: u32 = 0x0000_0040;
const IDYES: i32 = 6;
const COLOR_WINDOW: usize = 5;
const IDC_ARROW: *const u16 = 32512 as *const u16;
const SM_CXSCREEN: i32 = 0;
const SM_CYSCREEN: i32 = 1;
const FW_NORMAL: i32 = 400;
const FW_BOLD: i32 = 700;
const DEFAULT_CHARSET: u32 = 1;
const CLEARTYPE_QUALITY: u32 = 5;
const TRANSPARENT: i32 = 1;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const PROCESS_SYNCHRONIZE: u32 = 0x0010_0000;
const HKEY_LOCAL_MACHINE: HKEY = 0x8000_0002usize as HKEY;
const KEY_READ: u32 = 0x20019;
const KEY_WRITE: u32 = 0x20006;
const REG_SZ: u32 = 1;
const REG_DWORD: u32 = 4;
const CSIDL_DESKTOPDIRECTORY: i32 = 0x0010;
const CSIDL_COMMON_PROGRAMS: i32 = 0x0017;
const CSIDL_PROGRAM_FILES: i32 = 0x0026;
const ICC_PROGRESS_CLASS: u32 = 0x0000_0020;
const BIF_RETURNONLYFSDIRS: u32 = 0x0001;
const BIF_NEWDIALOGSTYLE: u32 = 0x0040;

const ID_EDIT_DIR: usize = 101;
const ID_BTN_BROWSE: usize = 102;
const ID_CHK_DESKTOP: usize = 103;
const ID_PROGRESS: usize = 104;
const ID_LBL_STATUS: usize = 105;
const ID_BTN_INSTALL: usize = 106;
const ID_LBL_SUBTITLE: usize = 107;
const ID_CHK_STEAM: usize = 108;
const ID_LBL_TITLE: usize = 109;
const ID_LBL_DIR: usize = 110;

#[repr(C)]
struct WNDCLASSEXW {
    cb_size: u32,
    style: u32,
    lpfn_wnd_proc: Option<unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>,
    cb_cls_extra: i32,
    cb_wnd_extra: i32,
    h_instance: HINSTANCE,
    h_icon: HICON,
    h_cursor: HCURSOR,
    hbr_background: HBRUSH,
    lpsz_menu_name: *const u16,
    lpsz_class_name: *const u16,
    h_icon_sm: HICON,
}

#[repr(C)]
struct MSG {
    hwnd: HWND,
    message: u32,
    w_param: WPARAM,
    l_param: LPARAM,
    time: u32,
    pt_x: i32,
    pt_y: i32,
}

#[repr(C)]
struct RECT {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct INITCOMMONCONTROLSEX {
    dw_size: u32,
    dw_icc: u32,
}

#[repr(C)]
struct BROWSEINFOW {
    hwnd_owner: HWND,
    pidl_root: *const c_void,
    psz_display_name: *mut u16,
    lpsz_title: *const u16,
    ul_flags: u32,
    lpfn: *const c_void,
    lparam: LPARAM,
    i_image: i32,
}

#[repr(C)]
struct PROCESSENTRY32W {
    dw_size: u32,
    cnt_usage: u32,
    th32_process_id: u32,
    th32_default_heap_id: usize,
    th32_module_id: u32,
    cnt_threads: u32,
    th32_parent_process_id: u32,
    pc_pri_class_base: i32,
    dw_flags: u32,
    sz_exe_file: [u16; 260],
}

#[link(name = "user32")]
unsafe extern "system" {
    fn EnumWindows(callback: unsafe extern "system" fn(HWND, LPARAM) -> i32, param: LPARAM) -> i32;
    fn GetWindowThreadProcessId(hwnd: HWND, pid: *mut u32) -> u32;
    fn IsWindowVisible(hwnd: HWND) -> i32;
    fn GetWindow(hwnd: HWND, cmd: u32) -> HWND;
    fn RegisterClassExW(wc: *const WNDCLASSEXW) -> u16;
    fn CreateWindowExW(
        ex: u32, cls: *const u16, title: *const u16, style: u32,
        x: i32, y: i32, w: i32, h: i32,
        parent: HWND, menu: HMENU, inst: HINSTANCE, param: *mut c_void,
    ) -> HWND;
    fn ShowWindow(hwnd: HWND, cmd: i32) -> i32;
    fn MoveWindow(hwnd: HWND, x: i32, y: i32, width: i32, height: i32, repaint: i32) -> i32;
    fn SetFocus(hwnd: HWND) -> HWND;
    fn UpdateWindow(hwnd: HWND) -> i32;
    fn GetMessageW(msg: *mut MSG, hwnd: HWND, min: u32, max: u32) -> i32;
    fn TranslateMessage(msg: *const MSG) -> i32;
    fn DispatchMessageW(msg: *const MSG) -> LRESULT;
    fn DefWindowProcW(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT;
    fn PostQuitMessage(code: i32);
    fn PostMessageW(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> i32;
    fn SendMessageW(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT;
    fn SetWindowTextW(hwnd: HWND, text: *const u16) -> i32;
    fn GetWindowTextW(hwnd: HWND, buf: *mut u16, max: i32) -> i32;
    fn EnableWindow(hwnd: HWND, enable: i32) -> i32;
    fn GetDlgItem(hwnd: HWND, id: i32) -> HWND;
    fn DestroyWindow(hwnd: HWND) -> i32;
    fn LoadCursorW(inst: HINSTANCE, name: *const u16) -> HCURSOR;
    fn LoadIconW(inst: HINSTANCE, name: *const u16) -> HICON;
    fn GetSystemMetrics(index: i32) -> i32;
    fn AdjustWindowRectEx(rect: *mut RECT, style: u32, menu: i32, ex: u32) -> i32;
    fn MessageBoxW(hwnd: HWND, text: *const u16, caption: *const u16, utype: u32) -> i32;
    fn GetSysColorBrush(index: i32) -> HBRUSH;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateFontW(
        h: i32, w: i32, esc: i32, ori: i32, weight: i32,
        italic: u32, under: u32, strike: u32, charset: u32,
        out_prec: u32, clip_prec: u32, quality: u32, pitch: u32, face: *const u16,
    ) -> HFONT;
    fn SetBkMode(hdc: HDC, mode: i32) -> i32;
    fn SetTextColor(hdc: HDC, color: u32) -> u32;
}

#[link(name = "comctl32")]
unsafe extern "system" {
    fn InitCommonControlsEx(picce: *const INITCOMMONCONTROLSEX) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> HINSTANCE;
    fn GetSystemDirectoryW(buf: *mut u16, size: u32) -> u32;
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> HANDLE;
    fn Process32FirstW(snap: HANDLE, entry: *mut PROCESSENTRY32W) -> i32;
    fn Process32NextW(snap: HANDLE, entry: *mut PROCESSENTRY32W) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> HANDLE;
    fn QueryFullProcessImageNameW(proc: HANDLE, flags: u32, buf: *mut u16, count: *mut u32) -> i32;
    fn MoveFileW(src: *const u16, dest: *const u16) -> i32;
    fn WaitForSingleObject(handle: HANDLE, ms: u32) -> u32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegOpenKeyExW(hkey: HKEY, sub: *const u16, opt: u32, sam: u32, out: *mut HKEY) -> i32;
    fn RegCreateKeyExW(
        hkey: HKEY, sub: *const u16, res: u32, cls: *const u16, opt: u32,
        sam: u32, sec: *const c_void, out: *mut HKEY, disp: *mut u32,
    ) -> i32;
    fn RegEnumKeyExW(
        hkey: HKEY, idx: u32, name: *mut u16, len: *mut u32,
        res: *mut u32, cls: *mut u16, cls_len: *mut u32, ft: *mut c_void,
    ) -> i32;
    fn RegQueryValueExW(
        hkey: HKEY, name: *const u16, res: *mut u32, typ: *mut u32,
        data: *mut u8, len: *mut u32,
    ) -> i32;
    fn RegSetValueExW(
        hkey: HKEY, name: *const u16, res: u32, typ: u32,
        data: *const u8, len: u32,
    ) -> i32;
    fn RegCloseKey(hkey: HKEY) -> i32;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHGetFolderPathW(hwnd: HWND, csidl: i32, token: HANDLE, flags: u32, path: *mut u16) -> i32;
    fn SHBrowseForFolderW(bi: *mut BROWSEINFOW) -> *mut c_void;
    fn SHGetPathFromIDListW(pidl: *const c_void, path: *mut u16) -> i32;
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *mut c_void, init: u32) -> i32;
    fn CoTaskMemFree(pv: *mut c_void);
}

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn special_dir(csidl: i32) -> Option<PathBuf> {
    let mut buf = [0u16; 260];
    let hr = unsafe { SHGetFolderPathW(null_mut(), csidl, null_mut(), 0, buf.as_mut_ptr()) };
    if hr != 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(PathBuf::from(OsString::from_wide(&buf[..len])))
}

fn system_dir() -> PathBuf {
    let mut buf = [0u16; 260];
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n > 0 && n <= buf.len() {
        PathBuf::from(OsString::from_wide(&buf[..n]))
    } else {
        PathBuf::from(r"C:\Windows\System32")
    }
}

struct AppState {
    status_text: String,
    progress: i32,
    busy: bool,
    wait: studio_exit::Wait,
    target_dir: String,
    steam_status: Option<status::Status>,
    error_text: String,
    completion: Option<(String, u32)>,
    lbl_subtitle: HWND,
}

unsafe impl Send for AppState {}

fn state() -> &'static Mutex<AppState> {
    static STATE: OnceLock<Mutex<AppState>> = OnceLock::new();
    STATE.get_or_init(|| {
        Mutex::new(AppState {
            status_text: "准备就绪".into(),
            progress: 0,
            busy: false,
            wait: studio_exit::Wait::Idle,
            target_dir: String::new(),
            steam_status: None,
            error_text: String::new(),
            completion: None,
            lbl_subtitle: null_mut(),
        })
    })
}

fn post_progress(hwnd: usize, pct: i32, text: &str) {
    if let Ok(mut st) = state().lock() {
        st.status_text = text.to_string();
        st.progress = pct.clamp(0, 100);
    }
    unsafe { PostMessageW(hwnd as HWND, WM_APP_PROGRESS, 0, 0) };
}

mod studio_exit;

fn request_cancel(hwnd: HWND) -> bool {
    let (busy, cancelled) = {
        let mut st = state().lock().unwrap();
        (st.busy, st.wait.cancel())
    };
    if cancelled {
        unsafe { PostMessageW(hwnd, WM_APP_PROGRESS, 0, 0) };
    }
    busy
}

fn run_hidden(exe: &Path, args: &[&str]) -> i32 {
    Command::new(exe)
        .args(args)
        .current_dir(exe.parent().unwrap_or(Path::new(".")))
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .ok()
        .and_then(|s| s.code())
        .unwrap_or(-1)
}

fn hklm_key_exists(sub: &str) -> bool {
    let mut h: HKEY = null_mut();
    if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide(sub).as_ptr(), 0, KEY_READ, &mut h) } == 0 {
        unsafe { RegCloseKey(h) };
        true
    } else {
        false
    }
}

fn find_hidhide_product_codes() -> Vec<String> {
    let mut out = Vec::new();
    for root in [
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    ] {
        let mut hroot: HKEY = null_mut();
        if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide(root).as_ptr(), 0, KEY_READ, &mut hroot) } != 0 {
            continue;
        }
        let mut idx = 0u32;
        loop {
            let mut name_buf = [0u16; 256];
            let mut name_len = name_buf.len() as u32;
            let rc = unsafe {
                RegEnumKeyExW(
                    hroot, idx, name_buf.as_mut_ptr(), &mut name_len,
                    null_mut(), null_mut(), null_mut(), null_mut(),
                )
            };
            if rc != 0 {
                break;
            }
            idx += 1;
            let sub_name = OsString::from_wide(&name_buf[..name_len as usize])
                .to_string_lossy()
                .into_owned();
            if !(sub_name.starts_with('{') && sub_name.ends_with('}')) {
                continue;
            }
            let mut hsub: HKEY = null_mut();
            if unsafe { RegOpenKeyExW(hroot, name_buf.as_ptr(), 0, KEY_READ, &mut hsub) } == 0 {
                let display = usbip::reg_string(hsub, "DisplayName").unwrap_or_default();
                let publisher = usbip::reg_string(hsub, "Publisher").unwrap_or_default();
                if payload::is_hidhide_msi(&sub_name, &display, &publisher)
                    && !out.iter().any(|c: &String| c.eq_ignore_ascii_case(&sub_name))
                {
                    out.push(sub_name);
                }
                unsafe { RegCloseKey(hsub) };
            }
        }
        unsafe { RegCloseKey(hroot) };
    }
    out
}

const APP: &str = "SISR Studio.exe";
const REPARSE_POINT: u32 = 0x400;

fn existing(path: &Path, directory: bool) -> Result<bool, String> {
    use std::os::windows::fs::MetadataExt;
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_attributes() & REPARSE_POINT == 0 &&
            if directory { m.is_dir() } else { m.is_file() } => Ok(true),
        Ok(_) => Err(format!("目标已被其他文件或链接占用：{}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("无法检查 {}：{e}", path.display())),
    }
}

fn check_path(path: &Path) -> Result<(), String> {
    use std::path::{Component, Prefix};
    let mut parts = path.components();
    if !matches!(parts.next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)))
        || !matches!(parts.next(), Some(Component::RootDir)) || path.file_name().is_none()
        || parts.any(|c| !matches!(c, Component::Normal(name) if name.to_str().is_some_and(|s|
            !s.ends_with([' ', '.']) && !s.contains([':', '*', '?', '"', '<', '>', '|']))))
    {
        return Err("请选择本机磁盘上的独立安装目录，不能使用盘符根目录或相对路径。".into());
    }
    for part in path.ancestors() {
        existing(part, true)?;
    }
    Ok(())
}

// The uninstaller deliberately keeps these diagnostics. A pending removal
// of its renamed image must not prevent reinstalling before the next reboot.
fn retained_runtime_file(name: &OsStr) -> bool {
    if ["engine.log", "winusb-errors.log", "winusb-errors.log.1", "cycle.log", "native-panic.log"]
        .iter().any(|s| name.eq_ignore_ascii_case(s))
    {
        return true;
    }
    let Some((pid, stamp)) = name.to_str()
        .and_then(|s| s.strip_prefix("SISR-Uninstall-"))
        .and_then(|s| s.strip_suffix(".tmp"))
        .and_then(|s| s.split_once('-')) else { return false };
    pid.parse::<u32>().is_ok_and(|n| n > 0 && n.to_string() == pid)
        && stamp.parse::<u128>().is_ok_and(|n| n.to_string() == stamp)
}

fn check_destination(path: &Path) -> Result<bool, String> {
    check_path(path)?;
    if !path.is_dir() {
        return Ok(false);
    }
    existing(&path.join("Data"), true)?;
    let updating = existing(&path.join(APP), false)? ||
        (existing(&path.join("GIH.Switch.exe"), false)? && existing(&path.join("Uninstall.exe"), false)?);
    if !updating {
        for entry in fs::read_dir(path).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let item = entry.path();
            let name = entry.file_name();
            if retained_runtime_file(&name) && existing(&item, false)? {
                continue;
            }
            let retained = ["Data", "Backups", "Exports", "Archive"].iter()
                .any(|s| name.eq_ignore_ascii_case(s));
            let empty = payload::FILES.iter().any(|file| Path::new(file).parent() == Some(Path::new(&name)))
                && existing(&item, true)? && fs::read_dir(&item).map_err(|e| e.to_string())?.next().is_none();
            if (!retained && !empty) || !existing(&item, true)? {
                return Err("目录已有其他文件，请选择空文件夹或已有的 SISR Studio 安装目录。".into());
            }
        }
    }
    for name in payload::FILES {
        let file = path.join(name);
        existing(file.parent().unwrap(), true)?;
        existing(&file, false)?;
    }
    Ok(updating)
}

fn check_payload(stage: &Path) -> Result<(), String> {
    for name in payload::FILES {
        let file = stage.join(name);
        if !existing(file.parent().unwrap(), true)? || !existing(&file, false)?
            || fs::metadata(&file).map_err(|e| e.to_string())?.len() == 0
        {
            return Err(format!("安装包缺少有效文件：{name}"));
        }
    }
    Ok(())
}

// The private extraction tree lives under Program Files even for installs on
// other volumes. Only the new distribution's helpers run from this directory.
struct Stage(PathBuf);
impl Stage {
    fn create() -> Result<Self, String> {
        let base = special_dir(CSIDL_PROGRAM_FILES).ok_or("找不到 Program Files")?;
        check_path(&base)?;
        let path = base.join(unique_name());
        fs::create_dir(&path).map_err(|e| format!("无法准备安装临时目录：{e}"))?;
        Ok(Self(path))
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        if check_path(&self.0).is_ok()
            && special_dir(CSIDL_PROGRAM_FILES).as_deref() == self.0.parent()
            && self.0.file_name().is_some_and(|n| n.to_string_lossy().starts_with(".SISR-Setup-"))
        {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}
fn unique_name() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default().as_nanos();
    unique_name_at(now)
}
fn unique_name_at(now: u128) -> String {
    // Windows can return the same timestamp to unrelated threads. The PID
    // separates concurrent processes and this counter separates their calls.
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    format!(".SISR-Setup-{}-{now}-{sequence}", std::process::id())
}

fn copy_exclusive(src: &Path, dst: &Path) -> Result<(), String> {
    let mut input = File::open(src).map_err(|e| format!("无法读取 {}：{e}", src.display()))?;
    let mut output = File::create_new(dst).map_err(|e| format!("无法创建 {}：{e}", dst.display()))?;
    std::io::copy(&mut input, &mut output).and_then(|_| output.sync_all())
        .map_err(|e| format!("复制 {} 失败：{e}", src.display()))
}

fn recover_existing(target: &Path, stage: &Path, restore: impl FnOnce(&Path) -> i32) -> Result<(), String> {
    // GIH.Switch uses AppContext.BaseDirectory/Data and the machine HKLM
    // journal. Only copy the existing device information, never remove it.
    let data = target.join("Data");
    if existing(&data, true)? {
        let scratch = stage.join("Data");
        if !existing(&scratch, true)? {
            fs::create_dir(&scratch).map_err(|e| format!("无法准备恢复信息：{e}"))?;
        }
        for name in ["gih_known_devices.json", "gih_state.json"] {
            let src = data.join(name);
            if existing(&src, false)? {
                copy_exclusive(&src, &scratch.join(name))?;
            }
        }
    }
    let code = restore(&stage.join("GIH.Switch.exe"));
    if code == 4 {
        return Err("另一手柄会话正在运行或恢复中。未中断该会话，请稍后重试。".into());
    }
    if code != 0 {
        return Err(format!("手柄恢复尚未确认（退出码 {code}），已保留原版程序和恢复资料。请检查设备后重试。"));
    }
    Ok(())
}

// std::fs::rename replaces an existing Windows file. MoveFileW instead fails
// if another writer took the destination or a previous rollback is pending.
fn move_new(from: &Path, to: &Path) -> Result<(), String> {
    let wide_path = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    if unsafe { MoveFileW(wide_path(from).as_ptr(), wide_path(to).as_ptr()) } == 0 {
        return Err(format!("无法移动 {}：{}", from.display(), std::io::Error::last_os_error()));
    }
    Ok(())
}

// Compare with bounded memory and keep writes blocked until the caller
// publishes the main executable or moves this particular copy back.
fn verified_copy(source: &Path, path: &Path, movable: bool) -> Result<File, String> {
    use std::os::windows::fs::OpenOptionsExt;
    check_path(path.parent().ok_or("程序文件目录无效")?)?;
    if !existing(path, false)? {
        return Err(format!("程序文件缺失：{}", path.display()));
    }
    let verify = || -> std::io::Result<File> {
        let mut original = File::open(source)?;
        let mut copy = fs::OpenOptions::new().read(true)
            .share_mode(if movable { 1 | 4 } else { 1 }) // READ, optionally DELETE
            .open(path)?;
        let mut left = original.metadata()?.len();
        if left == 0 || left != copy.metadata()?.len() {
            return Err(std::io::Error::other("大小不一致"));
        }
        let (mut a, mut b) = ([0u8; 32768], [0u8; 32768]);
        while left != 0 {
            let n = left.min(a.len() as u64) as usize;
            original.read_exact(&mut a[..n])?;
            copy.read_exact(&mut b[..n])?;
            if a[..n] != b[..n] {
                return Err(std::io::Error::other("内容不一致"));
            }
            left -= n as u64;
        }
        Ok(copy)
    };
    verify().map_err(|e| format!("校验程序文件失败：{}（{e}）", path.display()))
}

/// Copy from the protected stage to the installation volume before replacing
/// files. Move the old exe first and the new one last so it cannot start in
/// the middle of the update. Never move Data, layouts or backup directories.
fn publish(target: &Path, stage: &Path, drivers: impl FnOnce() -> Result<bool, String>) -> Result<bool, String> {
    let create = |dir: &Path| fs::create_dir_all(dir).map_err(|e| format!("无法创建 {}：{e}", dir.display()));
    let updating = check_destination(target)?;
    check_payload(stage)?;
    create(target)?;
    let work = target.join(unique_name());
    fs::create_dir(&work).map_err(|e| format!("无法暂存原版文件：{e}"))?;
    let backup = work.join("old");
    let staged = work.join("new");
    let mut saved = Vec::new();
    let mut installed = Vec::new();
    let outcome = (|| {
        create(&target.join("Data"))?;
        for &name in payload::FILES {
            let file = target.join(name);
            check_path(file.parent().unwrap())?;
            create(file.parent().unwrap())?;
            create(backup.join(name).parent().unwrap())?;
            let temp = staged.join(name);
            create(temp.parent().unwrap())?;
            copy_exclusive(&stage.join(name), &temp)?;
        }
        let rest = || payload::FILES.iter().copied().filter(|&n| n != APP);
        for name in std::iter::once(APP).chain(rest()) {
            let file = target.join(name);
            if updating && existing(&file, false)? {
                move_new(&file, &backup.join(name))?;
                saved.push(name);
            }
        }
        for name in rest() {
            move_new(&staged.join(name), &target.join(name))?;
            installed.push(name);
        }
        let reboot = drivers()?;
        // A driver prompt can leave the folder exposed for minutes. Recheck
        // every file before committing and keep the verified files open.
        let mut verified = Vec::with_capacity(installed.len());
        for &name in &installed {
            verified.push(verified_copy(&stage.join(name), &target.join(name), false)?);
        }
        let _app = verified_copy(&stage.join(APP), &staged.join(APP), true)?;
        move_new(&staged.join(APP), &target.join(APP))?;
        Ok::<bool, String>(reboot)
    })();
    if let Err(reason) = &outcome {
        let mut complete = true;
        for name in installed.into_iter().rev() {
            // A file claimed by another writer during a driver prompt must
            // survive rollback. Keep its original in the rollback directory.
            let path = target.join(name);
            complete &= match existing(&path, false) {
                Ok(false) => true, // Already gone. Restore the original below if there was one.
                Ok(true) => verified_copy(&stage.join(name), &path, true)
                    .is_ok_and(|_held| move_new(&path, &staged.join(name)).is_ok()),
                Err(_) => false,
            };
        }
        for &name in saved.iter().rev() {
            complete &= move_new(&backup.join(name), &target.join(name)).is_ok();
        }
        if !complete {
            return Err(format!("{reason}\n回退未全部完成，原文件保存在 {}。请勿删除该目录。", backup.display()));
        }
    }
    // The rollback directory can be inside a user-selected path. Never remove
    // it recursively. Leave any unrecognized entries intact.
    for folder in [&staged, &backup] {
        for name in payload::FILES {
            let f = folder.join(name);
            if check_path(f.parent().unwrap()).is_ok() {
                if folder == &backup {
                    if outcome.is_ok() && saved.contains(name) {
                        let _ = fs::remove_file(&f);
                    }
                } else if outcome.is_err()
                    && let Ok(_held) = verified_copy(&stage.join(name), &f, true)
                {
                    let _ = fs::remove_file(&f);
                }
                let _ = fs::remove_dir(f.parent().unwrap());
            }
        }
        let _ = fs::remove_dir(folder);
    }
    let _ = fs::remove_dir(work);
    outcome
}


fn powershell() -> PathBuf {
    system_dir().join(r"WindowsPowerShell\v1.0\powershell.exe")
}

// No extraction into the live install. Do not trust an existing executable
// in the user-chosen folder when running recovery or installing drivers.
fn extract_payload(staging: &Path) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("无法定位安装包：{e}"))?;
    let mut f = File::open(&exe).map_err(|e| format!("无法读取安装包：{e}"))?;
    let len = f.metadata().map_err(|e| e.to_string())?.len();
    let mut footer = [0u8; 16];
    f.seek(SeekFrom::End(-16)).and_then(|_| f.read_exact(&mut footer))
        .map_err(|e| format!("安装包载荷不完整：{e}"))?;
    let offset = u64::from_le_bytes(footer[8..16].try_into().unwrap());
    if &footer[..8] != PAYLOAD_MAGIC || offset < 64 || offset >= len - 16 {
        return Err("安装包载荷或偏移量无效。".into());
    }
    let zip = staging.join("payload.zip");
    let save = || -> std::io::Result<()> {
        let mut out = File::create_new(&zip)?;
        let mut data = f;
        data.seek(SeekFrom::Start(offset))?;
        let count = len - 16 - offset;
        if std::io::copy(&mut data.take(count), &mut out)? != count {
            return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof));
        }
        out.sync_all()
    };
    save().map_err(|e| format!("写入临时压缩包失败：{e}"))?;

    // Extract only literal manifest entries. A failed tar extraction can leave
    // partial files, so the PowerShell fallback re-extracts every known entry.
    let tar = system_dir().join("tar.exe");
    let extracted = tar.is_file() && Command::new(&tar)
        .arg("-xf").arg(&zip).arg("-C").arg(staging)
        .args(payload::FILES).creation_flags(CREATE_NO_WINDOW)
        .status().is_ok_and(|s| s.success());
    if !extracted {
        let ps = format!(
            r#"$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$z=[IO.Compression.ZipFile]::OpenRead('{}')
try {{
    foreach($name in @('{}')) {{
        $e=$z.GetEntry($name)
        if(!$e) {{throw $name}}
        $p=[IO.Path]::Combine('{}',$name)
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($p))
        [IO.Compression.ZipFileExtensions]::ExtractToFile($e,$p,$true)
    }}
}} finally {{$z.Dispose()}}"#,
            zip.to_string_lossy().replace('\'',"''"),
            payload::FILES.join("','"),
            staging.to_string_lossy().replace('\'',"''")
        );
        if run_hidden(&powershell(), &["-NoProfile", "-NonInteractive", "-Command", &ps]) != 0 {
            return Err("解压安装包失败，尚未更新程序文件。".into());
        }
    }
    check_payload(staging)
}


fn set_reg_sz(hkey: HKEY, name: &str, value: &str) -> bool {
    let wv = wide(value);
    unsafe {
        RegSetValueExW(
            hkey,
            wide(name).as_ptr(),
            0,
            REG_SZ,
            wv.as_ptr() as *const u8,
            (wv.len() * 2) as u32,
        ) == 0
    }
}

fn set_reg_dword(hkey: HKEY, name: &str, value: u32) -> bool {
    unsafe {
        RegSetValueExW(
            hkey,
            wide(name).as_ptr(),
            0,
            REG_DWORD,
            &value as *const u32 as *const u8,
            4,
        ) == 0
    }
}

fn register_uninstall(install_dir: &Path, exe_path: &Path, uninst_exe: &Path) -> bool {
    let mut hkey: HKEY = null_mut();
    let rc = unsafe {
        RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\SISRStudio").as_ptr(),
            0,
            null(),
            0,
            KEY_WRITE,
            null(),
            &mut hkey,
            null_mut(),
        )
    };
    if rc != 0 {
        return false;
    }
    let version = include_str!("../Cargo.toml").lines()
        .find_map(|s| s.strip_prefix("version = \"").and_then(|v| v.strip_suffix('"')))
        .unwrap_or("0.2.4-alpha");
    let written = [
        set_reg_sz(hkey, "InstallLocation", &install_dir.to_string_lossy()),
        set_reg_sz(hkey, "UninstallString", &format!("\"{}\"", uninst_exe.display())),
        set_reg_sz(hkey, "DisplayName", "SISR Studio (GIH)"),
        set_reg_sz(hkey, "DisplayVersion", version),
        set_reg_sz(hkey, "Publisher", "SISR Studio"),
        set_reg_sz(hkey, "DisplayIcon", &exe_path.to_string_lossy()),
        set_reg_dword(hkey, "NoModify", 1),
        set_reg_dword(hkey, "NoRepair", 1),
    ];
    let closed = unsafe { RegCloseKey(hkey) } == 0;
    closed && written.into_iter().all(|ok| ok)
}

fn create_shortcut(lnk_path: &Path, target_exe: &Path, work_dir: &Path) -> bool {
    let esc = |p: &Path| p.to_string_lossy().replace('\'', "''");
    let ps = format!(
        "$ErrorActionPreference='Stop';$s=(New-Object -COM WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.WorkingDirectory='{}';$s.IconLocation='{},0';$s.Save()",
        esc(lnk_path), esc(target_exe), esc(work_dir), esc(target_exe)
    );
    run_hidden(&powershell(), &["-NoProfile", "-NonInteractive", "-Command", &ps]) == 0
        && lnk_path.is_file()
}

mod payload;
#[path = "../src/shortcut/status.rs"]
mod status;
mod steam;
mod usbip;

fn install_error(hwnd: usize, message: String) {
    if let Ok(mut st) = state().lock() {
        st.status_text = if message == studio_exit::CANCELLED {
            "已取消安装，原安装未更改"
        } else { "安装未完成，请查看提示后重试" }.into();
        st.error_text = message;
        st.progress = 0;
        st.wait = studio_exit::Wait::Idle;
    }
    unsafe { PostMessageW(hwnd as HWND, WM_APP_ERROR, 0, 0) };
}

fn driver_exit(label: &str, code: i32, msi: bool) -> Result<bool, String> {
    match code {
        0 => Ok(false),
        3010 | 1641 if msi => Ok(true),
        n => Err(format!("{label}失败（退出码 {n}）。请在 Windows 中检查驱动，程序文件会尝试回退。")),
    }
}

fn install_drivers(hwnd: usize, stage: &Path, target: &Path) -> Result<bool, String> {
    let mut reboot = false;
    post_progress(hwnd, 55, "正在检查 HidHide 驱动状态...");
    let codes = find_hidhide_product_codes();
    let sys_drivers = system_dir().join("drivers");
    let installed = !codes.is_empty() || sys_drivers.join("HidHide.sys").is_file()
        || hklm_key_exists(r"SYSTEM\CurrentControlSet\Services\HidHide");
    let proceed = !installed || unsafe {
        MessageBoxW(hwnd as HWND,
            wide("检测到系统已安装 HidHide。\n\n点击「是」将卸载旧版并重新安装内置版本（1.5.230）。\n点击「否」将沿用当前驱动。").as_ptr(),
            wide("检测到已有 HidHide").as_ptr(), MB_YESNO | MB_ICONWARNING) == IDYES
    };
    if proceed {
        // The confirmation can stay open while another Studio starts.
        studio_exit::ensure_idle(target)?;
        studio_exit::ensure_helpers_idle(target)?;
        if installed && codes.is_empty() {
            return Err("未能确认 HidHide 安装记录，已停止重装。请保留现有驱动或通过 Windows 设置卸载。".into());
        }
        for code in codes {
            post_progress(hwnd, 65, "正在卸载旧版 HidHide...");
            reboot |= driver_exit("旧版 HidHide 卸载", run_hidden(&system_dir().join("msiexec.exe"),
                &["/x", &code, "/qn", "/norestart"]), true)?;
        }
        post_progress(hwnd, 76, "正在安装内置 HidHide 驱动...");
        reboot |= driver_exit("HidHide 安装", run_hidden(&stage.join("Drivers/HidHide-1.5.230-x64.exe"),
            &["/exenoui", "/qn", "/norestart"]), true)?;
    }
    let usbip_uninst = usbip::usbip_uninstaller();
    let installed = sys_drivers.join("mausbip.sys").is_file()
        || sys_drivers.join("usbip2_ude.sys").is_file()
        || !matches!(&usbip_uninst, Ok(None))
        || hklm_key_exists(r"SYSTEM\CurrentControlSet\Services\usbip2_ude")
        || hklm_key_exists(r"SYSTEM\CurrentControlSet\Services\mausbip");
    let proceed = !installed || unsafe {
        MessageBoxW(hwnd as HWND,
            wide("检测到系统已安装 USB/IP 虚拟总线驱动。\n\n点击「是」将卸载旧版并重新安装内置版本（0.9.8.1）。\n点击「否」将沿用当前驱动。").as_ptr(),
            wide("检测到已有 USB/IP").as_ptr(), MB_YESNO | MB_ICONQUESTION) == IDYES
    };
    if proceed {
        studio_exit::ensure_idle(target)?;
        studio_exit::ensure_helpers_idle(target)?;
        if installed {
            let old = usbip_uninst?.ok_or("未找到匹配的 USBip 卸载程序，请保留现有驱动或通过 Windows 设置卸载。")?;
            post_progress(hwnd, 84, "正在卸载旧版 USB/IP 驱动...");
            driver_exit("旧版 USBip 卸载", run_hidden(&old, &["/VERYSILENT", "/NORESTART"]), false)?;
        }
        post_progress(hwnd, 88, "正在安装内置 USB/IP 虚拟总线驱动...");
        driver_exit("USBip 安装", run_hidden(&stage.join("Drivers/USBip-0.9.8.1-x64.exe"),
            &["/VERYSILENT", "/NORESTART"]), false)?;
    }
    Ok(reboot)
}

fn stage_and_update(hwnd: usize, target: &Path) -> Result<(bool, Stage), String> {
    let updating = check_destination(target)?;
    post_progress(hwnd, 5, "正在校验和解压安装包...");
    let stage = Stage::create()?;
    extract_payload(&stage.0)?;
    post_progress(hwnd, 25, "正在检查运行中的 SISR Studio...");
    let close_running = studio_exit::close(hwnd, target)?;
    studio_exit::ensure_idle(target)?;
    if check_destination(target)? != updating {
        return Err("安装目录已变化，请重新检查后重试。".into());
    }
    if updating || close_running {
        post_progress(hwnd, 31, "正在确认旧版驱动和手柄屏蔽已恢复...");
        studio_exit::wait_helpers(hwnd, target)?;
        studio_exit::ensure_idle(target)?;
        recover_existing(target, &stage.0, |helper| run_hidden(helper, &["--restore-if-idle"]))?;
    }
    studio_exit::ensure_idle(target)?;
    studio_exit::ensure_helpers_idle(target)?;
    post_progress(hwnd, 39, "正在更新程序文件...");
    let reboot = publish(target, &stage.0, || install_drivers(hwnd, &stage.0, target))?;
    Ok((reboot, stage))
}

fn do_install(hwnd: usize, target_dir: PathBuf, create_desktop: bool, add_steam: bool) {
    let _guard = match payload::installation_guard() {
        Ok(guard) => guard,
        Err(e) => return install_error(hwnd, e),
    };
    let (reboot, stage) = match stage_and_update(hwnd, &target_dir) {
        Ok(done) => done,
        Err(e) => return install_error(hwnd, e),
    };


    post_progress(hwnd, 95, "正在登记卸载信息并创建快捷方式...");
    let exe_path = target_dir.join("SISR Studio.exe");
    let uninst_exe = target_dir.join("Uninstall.exe");
    let registered = uninst_exe.is_file() && register_uninstall(&target_dir, &exe_path, &uninst_exe);
    let desktop = !create_desktop || special_dir(CSIDL_DESKTOPDIRECTORY).is_some_and(|desk| {
        create_shortcut(&desk.join("SISR Studio.lnk"), &exe_path, &target_dir)
    });
    let menu = special_dir(CSIDL_COMMON_PROGRAMS).is_some_and(|programs| {
        let start_dir = programs.join("SISR Studio");
        if fs::create_dir_all(&start_dir).is_err() {
            return false;
        }
        let app = create_shortcut(&start_dir.join("SISR Studio.lnk"), &exe_path, &target_dir);
        let remove = create_shortcut(&start_dir.join("卸载 SISR Studio.lnk"), &uninst_exe, &target_dir);
        app && remove
    });
    let steam_status = steam::register(hwnd, &stage.0, &exe_path, add_steam);
    let flags = (!registered as isize) | ((!desktop || !menu) as isize) << 1
        | ((steam::result(steam_status, reboot).1 as isize) << 2);
    post_progress(hwnd, 100, if flags == 0 { "安装完成！" } else { "程序已安装，部分登记未完成" });
    if let Ok(mut st) = state().lock() {
        st.target_dir = target_dir.to_string_lossy().into_owned();
        st.steam_status = steam_status;
    }
    unsafe { PostMessageW(hwnd as HWND, WM_APP_DONE, reboot as usize, flags) };
}

unsafe fn create_ctrl(
    parent: HWND, ex: u32, cls: &str, text: &str, style: u32,
    x: i32, y: i32, w: i32, h: i32, id: usize, font: HFONT,
) -> HWND {
    let hwnd = unsafe {
        CreateWindowExW(
            ex, wide(cls).as_ptr(), wide(text).as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            x, y, w, h, parent, id as HMENU, GetModuleHandleW(null()), null_mut(),
        )
    };
    if !font.is_null() {
        unsafe { SendMessageW(hwnd, WM_SETFONT, font as WPARAM, 1) };
    }
    hwnd
}

fn browse_folder(owner: HWND) -> Option<String> {
    let title = wide("选择 SISR Studio 安装目录");
    let mut disp = [0u16; 260];
    let mut bi = BROWSEINFOW {
        hwnd_owner: owner,
        pidl_root: null(),
        psz_display_name: disp.as_mut_ptr(),
        lpsz_title: title.as_ptr(),
        ul_flags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
        lpfn: null(),
        lparam: 0,
        i_image: 0,
    };
    unsafe {
        let pidl = SHBrowseForFolderW(&mut bi);
        if pidl.is_null() {
            return None;
        }
        let mut path = [0u16; 260];
        let ok = SHGetPathFromIDListW(pidl, path.as_mut_ptr());
        CoTaskMemFree(pidl);
        if ok == 0 {
            return None;
        }
        let len = path.iter().position(|&c| c == 0).unwrap_or(0);
        Some(OsString::from_wide(&path[..len]).to_string_lossy().into_owned())
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            let font_face = wide("Microsoft YaHei UI");
            let font_regular = unsafe {
                CreateFontW(-14, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, font_face.as_ptr())
            };
            let font_bold = unsafe {
                CreateFontW(-19, 0, 0, 0, FW_BOLD, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, font_face.as_ptr())
            };
            let default_dir = special_dir(CSIDL_PROGRAM_FILES)
                .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"))
                .join("SISR Studio")
                .to_string_lossy()
                .into_owned();
            unsafe {
                create_ctrl(hwnd, 0, "STATIC", "SISR Studio 安装", 0, 20, 16, 480, 26, ID_LBL_TITLE, font_bold);
                let sub = create_ctrl(
                    hwnd, 0, "STATIC", "选择安装位置。使用全局手柄输出时，请从 Steam 库启动。",
                    0, 20, 48, 480, 20, ID_LBL_SUBTITLE, font_regular,
                );
                create_ctrl(hwnd, 0, "STATIC", "安装目录", 0, 20, 82, 74, 22, ID_LBL_DIR, font_regular);
                create_ctrl(
                    hwnd, WS_EX_CLIENTEDGE, "EDIT", &default_dir,
                    WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL,
                    96, 78, 314, 26, ID_EDIT_DIR, font_regular,
                );
                create_ctrl(
                    hwnd, 0, "BUTTON", "浏览...", BS_PUSHBUTTON | WS_TABSTOP,
                    418, 77, 82, 28, ID_BTN_BROWSE, font_regular,
                );
                let chk = create_ctrl(
                    hwnd, 0, "BUTTON", "创建桌面快捷方式",
                    BS_AUTOCHECKBOX | WS_TABSTOP, 20, 118, 200, 22, ID_CHK_DESKTOP, font_regular,
                );
                SendMessageW(chk, BM_SETCHECK, BST_CHECKED, 0);
                let steam_check = create_ctrl(
                    hwnd, 0, "BUTTON", "添加到 Steam 库（非 Steam 游戏）",
                    BS_AUTOCHECKBOX | WS_TABSTOP, 222, 118, 280, 22, ID_CHK_STEAM, font_regular,
                );
                SendMessageW(steam_check, BM_SETCHECK, steam::default_check(), 0);
                let prog = create_ctrl(
                    hwnd, 0, "msctls_progress32", "", 0, 20, 152, 480, 20, ID_PROGRESS, null_mut(),
                );
                SendMessageW(prog, PBM_SETRANGE, 0, (100isize) << 16);
                create_ctrl(hwnd, 0, "STATIC", "准备就绪", 0, 20, 184, 360, 22, ID_LBL_STATUS, font_regular);
                create_ctrl(
                    hwnd, 0, "BUTTON", "开始安装", BS_DEFPUSHBUTTON | WS_TABSTOP,
                    398, 182, 102, 34, ID_BTN_INSTALL, font_regular,
                );
                let icon = LoadIconW(GetModuleHandleW(null()), 1 as *const u16);
                if !icon.is_null() {
                    SendMessageW(hwnd, WM_SETICON, 0, icon as LPARAM);
                    SendMessageW(hwnd, WM_SETICON, 1, icon as LPARAM);
                }
                if let Ok(mut st) = state().lock() {
                    st.lbl_subtitle = sub;
                }
            }
            0
        }
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            let ctrl = lparam as HWND;
            unsafe {
                SetBkMode(hdc, TRANSPARENT);
                let is_sub = state().lock().map(|s| s.lbl_subtitle == ctrl).unwrap_or(false);
                if is_sub {
                    SetTextColor(hdc, 0x00696969);
                }
                GetSysColorBrush(COLOR_WINDOW as i32) as LRESULT
            }
        }
        WM_COMMAND => {
            let id = wparam & 0xFFFF;
            let complete = state().lock().ok().and_then(|st| st.completion.clone());
            if let Some((details, icon)) = complete {
                unsafe {
                    if id == ID_BTN_INSTALL {
                        DestroyWindow(hwnd);
                    } else if id == ID_BTN_BROWSE {
                        MessageBoxW(hwnd, wide(&details).as_ptr(), wide("安装详情").as_ptr(), MB_OK | icon);
                    }
                }
                return 0;
            }
            if id == ID_BTN_BROWSE {
                if let Some(dir) = browse_folder(hwnd) {
                    unsafe { SetWindowTextW(GetDlgItem(hwnd, ID_EDIT_DIR as i32), wide(&dir).as_ptr()) };
                }
            } else if id == ID_BTN_INSTALL {
                if request_cancel(hwnd) {
                    return 0;
                }
                let mut buf = [0u16; 520];
                let n = unsafe { GetWindowTextW(GetDlgItem(hwnd, ID_EDIT_DIR as i32), buf.as_mut_ptr(), buf.len() as i32) };
                let dir_str = OsString::from_wide(&buf[..n.max(0) as usize])
                    .to_string_lossy()
                    .trim()
                    .to_string();
                if dir_str.is_empty() || n >= buf.len() as i32 - 1 {
                    unsafe {
                        MessageBoxW(hwnd, wide("请选择有效的安装目录。").as_ptr(), wide("提示").as_ptr(), MB_OK | MB_ICONWARNING);
                    }
                    return 0;
                }
                let create_desktop = unsafe { SendMessageW(GetDlgItem(hwnd, ID_CHK_DESKTOP as i32), BM_GETCHECK, 0, 0) } != 0;
                let add_steam = unsafe { SendMessageW(GetDlgItem(hwnd, ID_CHK_STEAM as i32), BM_GETCHECK, 0, 0) } != 0;
                unsafe {
                    EnableWindow(GetDlgItem(hwnd, ID_BTN_INSTALL as i32), 0);
                    EnableWindow(GetDlgItem(hwnd, ID_BTN_BROWSE as i32), 0);
                    EnableWindow(GetDlgItem(hwnd, ID_EDIT_DIR as i32), 0);
                    EnableWindow(GetDlgItem(hwnd, ID_CHK_DESKTOP as i32), 0);
                    EnableWindow(GetDlgItem(hwnd, ID_CHK_STEAM as i32), 0);
                }
                if let Ok(mut st) = state().lock() {
                    st.busy = true;
                }
                let hwnd_raw = hwnd as usize;
                let target_dir = PathBuf::from(dir_str);
                std::thread::spawn(move || do_install(hwnd_raw, target_dir, create_desktop, add_steam));
            }
            0
        }
        WM_APP_PROGRESS => {
            let (text, pct, busy, wait) = {
                let st = state().lock().unwrap();
                (st.status_text.clone(), st.progress, st.busy, st.wait)
            };
            unsafe {
                let button = GetDlgItem(hwnd, ID_BTN_INSTALL as i32);
                if busy {
                    let label = match wait {
                        studio_exit::Wait::Active => "取消等待",
                        studio_exit::Wait::Cancelling => "正在取消",
                        studio_exit::Wait::Idle => "安装中",
                    };
                    SetWindowTextW(button, wide(label).as_ptr());
                    EnableWindow(button, (wait == studio_exit::Wait::Active) as i32);
                }
                let label = if wait == studio_exit::Wait::Cancelling {
                    "正在取消安装并清理临时文件..."
                } else { &text };
                SetWindowTextW(GetDlgItem(hwnd, ID_LBL_STATUS as i32), wide(label).as_ptr());
                SendMessageW(GetDlgItem(hwnd, ID_PROGRESS as i32), PBM_SETPOS, pct as WPARAM, 0);
            }
            0
        }
        WM_APP_DONE => {
            let (target, outcome) = {
                let st = state().lock().unwrap();
                (st.target_dir.clone(), st.steam_status)
            };
            let (next, _) = steam::result(outcome, wparam != 0);
            let mut msg_txt = format!("安装目录\n{target}\n\n{next}");
            if lparam & 1 != 0 {
                msg_txt.push_str("\nWindows 卸载登记未完成。可在安装目录中运行 Uninstall.exe。");
            }
            if lparam & 2 != 0 {
                msg_txt.push_str("\n部分快捷方式未创建，程序文件仍在安装目录中。");
            }
            let icon = if lparam == 0 { MB_ICONINFORMATION } else { MB_ICONWARNING };
            let (title, step, details) = steam::next_step(outcome, wparam != 0);
            let status = if outcome == Some(status::Status::RecoveryRequired) {
                "上次 Steam 登记中断，请先查看安装详情并保留原始文件。"
            } else { next.lines().next().unwrap_or_default() };
            let summary = if lparam & 3 != 0 {
                format!("{status}\r\n部分系统登记未完成，请查看详情。")
            } else { status.to_owned() };
            {
                let mut st = state().lock().unwrap();
                st.busy = false;
                st.wait = studio_exit::Wait::Idle;
                st.completion = Some((msg_txt, icon));
            }
            // Reuse the controls so the outcome remains readable. Do not
            // start a second installation, run Studio as admin or force a reboot.
            unsafe {
                let item = |id| GetDlgItem(hwnd, id as i32);
                for id in [ID_CHK_DESKTOP, ID_CHK_STEAM, ID_PROGRESS] {
                    ShowWindow(item(id), 0);
                }
                SetWindowTextW(item(ID_LBL_TITLE), wide(title).as_ptr());
                MoveWindow(item(ID_LBL_SUBTITLE), 20, 46, 480, 46, 1);
                SetWindowTextW(item(ID_LBL_SUBTITLE), wide(&summary).as_ptr());
                MoveWindow(item(ID_LBL_DIR), 20, 99, 74, 24, 1);
                MoveWindow(item(ID_EDIT_DIR), 96, 96, 404, 26, 1);
                MoveWindow(item(ID_LBL_STATUS), 20, 131, 480, 46, 1);
                SetWindowTextW(item(ID_LBL_STATUS), wide(step).as_ptr());
                MoveWindow(item(ID_BTN_BROWSE), 20, 182, 135, 34, 1);
                SetWindowTextW(item(ID_BTN_BROWSE), wide(details).as_ptr());
                EnableWindow(item(ID_BTN_BROWSE), 1);
                SetWindowTextW(item(ID_BTN_INSTALL), wide("稍后处理").as_ptr());
                EnableWindow(item(ID_BTN_INSTALL), 1);
                SetFocus(item(ID_BTN_INSTALL));
            }
            0
        }
        WM_APP_ERROR => {
            let (err, text) = {
                let mut st = state().lock().unwrap();
                st.busy = false;
                (std::mem::take(&mut st.error_text), st.status_text.clone())
            };
            unsafe {
                SetWindowTextW(GetDlgItem(hwnd, ID_LBL_STATUS as i32), wide(&text).as_ptr());
                SendMessageW(GetDlgItem(hwnd, ID_PROGRESS as i32), PBM_SETPOS, 0, 0);
                let cancelled = err == studio_exit::CANCELLED;
                let label = if cancelled { "开始安装" } else { "重试安装" };
                SetWindowTextW(GetDlgItem(hwnd, ID_BTN_INSTALL as i32), wide(label).as_ptr());
                if !cancelled {
                    MessageBoxW(hwnd, wide(&err).as_ptr(), wide("安装未完成").as_ptr(),
                        MB_OK | MB_ICONERROR | studio_exit::FOREGROUND);
                }
                EnableWindow(GetDlgItem(hwnd, ID_BTN_INSTALL as i32), 1);
                EnableWindow(GetDlgItem(hwnd, ID_BTN_BROWSE as i32), 1);
                EnableWindow(GetDlgItem(hwnd, ID_EDIT_DIR as i32), 1);
                EnableWindow(GetDlgItem(hwnd, ID_CHK_DESKTOP as i32), 1);
                EnableWindow(GetDlgItem(hwnd, ID_CHK_STEAM as i32), 1);
            }
            0
        }
        WM_CLOSE => {
            if !request_cancel(hwnd) {
                unsafe { DestroyWindow(hwnd) };
            }
            0
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn setup_window() -> HWND {
    unsafe {
        CoInitializeEx(null_mut(), 0x2); // COINIT_APARTMENTTHREADED for SHBrowseForFolderW
        let icc = INITCOMMONCONTROLSEX {
            dw_size: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dw_icc: ICC_PROGRESS_CLASS,
        };
        InitCommonControlsEx(&icc);

        let hinst = GetModuleHandleW(null());
        let cls = wide("SISRStudioSetupWnd");
        let wc = WNDCLASSEXW {
            cb_size: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfn_wnd_proc: Some(wnd_proc),
            cb_cls_extra: 0,
            cb_wnd_extra: 0,
            h_instance: hinst,
            h_icon: LoadIconW(hinst, 1 as *const u16),
            h_cursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbr_background: GetSysColorBrush(COLOR_WINDOW as i32),
            lpsz_menu_name: null(),
            lpsz_class_name: cls.as_ptr(),
            h_icon_sm: LoadIconW(hinst, 1 as *const u16),
        };
        RegisterClassExW(&wc);

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut rc = RECT { left: 0, top: 0, right: 520, bottom: 236 };
        AdjustWindowRectEx(&mut rc, style, 0, 0);
        let ww = rc.right - rc.left;
        let wh = rc.bottom - rc.top;
        let x = (GetSystemMetrics(SM_CXSCREEN) - ww) / 2;
        let y = (GetSystemMetrics(SM_CYSCREEN) - wh) / 2;

        CreateWindowExW(
            0, cls.as_ptr(), wide("SISR Studio 安装程序").as_ptr(), style,
            x, y, ww, wh, null_mut(), null_mut(), hinst, null_mut(),
        )
    }
}

fn main() {
    let hwnd = setup_window();
    if hwnd.is_null() { return; }
    unsafe {
        ShowWindow(hwnd, 1);
        UpdateWindow(hwnd);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(test)]
mod installer_tests {
    use super::*;

    #[test]
    fn real_install_window_has_two_independent_checked_options() {
        // Construct the native Win32 controls without showing a window or
        // pressing Install. No payload extraction, Steam access or elevation.
        let window=setup_window();
        assert!(!window.is_null());
        unsafe {
            let desktop=GetDlgItem(window,ID_CHK_DESKTOP as i32);
            let steam=GetDlgItem(window,ID_CHK_STEAM as i32);
            assert!(!desktop.is_null() && !steam.is_null() && desktop!=steam);
            let checked=|id|SendMessageW(id,BM_GETCHECK,0,0)==BST_CHECKED as isize;
            assert!(checked(steam) && checked(desktop));
            let mut buf=[0u16;100];
            let n=GetWindowTextW(steam,buf.as_mut_ptr(),buf.len() as i32);
            assert_eq!(String::from_utf16_lossy(&buf[..n as usize]),"添加到 Steam 库（非 Steam 游戏）");
            SendMessageW(steam,BM_SETCHECK,0,0);
            assert!(!checked(steam) && checked(desktop));
            SendMessageW(steam,BM_SETCHECK,BST_CHECKED,0);
            SendMessageW(desktop,BM_SETCHECK,0,0);
            assert!(checked(steam) && !checked(desktop));
            {
                let mut st = state().lock().unwrap();
                st.busy = true;
                st.wait = studio_exit::Wait::Active;
            }
            post_progress(window as usize, 25, "等待退出");
            SendMessageW(window, WM_APP_PROGRESS, 0, 0);
            let button = GetDlgItem(window, ID_BTN_INSTALL as i32);
            let n = GetWindowTextW(button, buf.as_mut_ptr(), buf.len() as i32);
            assert_eq!(String::from_utf16_lossy(&buf[..n as usize]), "取消等待");
            SendMessageW(window, WM_COMMAND, ID_BTN_INSTALL, 0);
            assert_eq!(state().lock().unwrap().wait, studio_exit::Wait::Cancelling);
            SendMessageW(window, WM_CLOSE, 0, 0);
            assert!(state().lock().unwrap().busy);
            install_error(window as usize, studio_exit::CANCELLED.into());
            SendMessageW(window, WM_APP_ERROR, 0, 0);
            let n = GetWindowTextW(button, buf.as_mut_ptr(), buf.len() as i32);
            assert_eq!(String::from_utf16_lossy(&buf[..n as usize]), "开始安装");
            assert_eq!(SendMessageW(GetDlgItem(window, ID_PROGRESS as i32), 0x0408, 0, 0), 0);
            assert!(!state().lock().unwrap().busy);
            assert!(checked(steam) && !checked(desktop));
            state().lock().unwrap().steam_status = Some(status::Status::Failed);
            SendMessageW(window, WM_APP_DONE, 0, 4);
            let n = GetWindowTextW(button, buf.as_mut_ptr(), buf.len() as i32);
            assert_eq!(String::from_utf16_lossy(&buf[..n as usize]), "稍后处理");
            let n = GetWindowTextW(GetDlgItem(window, ID_BTN_BROWSE as i32), buf.as_mut_ptr(), buf.len() as i32);
            assert_eq!(String::from_utf16_lossy(&buf[..n as usize]), "查看添加步骤");
            assert!(state().lock().unwrap().completion.is_some());
            SendMessageW(window, WM_COMMAND, ID_BTN_INSTALL, 0);
            state().lock().unwrap().completion = None;
        }
    }
    use std::os::windows::fs::OpenOptionsExt;

    struct Fixture {
        root: PathBuf,
        target: PathBuf,
        stage: PathBuf,
    }

    #[test]
    fn setup_directories_do_not_collide_on_the_same_clock_tick() {
        let names = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..8).map(|_| scope.spawn(|| {
                (0..128).map(|_| unique_name_at(7)).collect::<Vec<_>>()
            })).collect();
            workers.into_iter().flat_map(|worker| worker.join().unwrap())
                .collect::<std::collections::HashSet<_>>()
        });
        assert_eq!(names.len(), 8 * 128);
        assert!(names.iter().all(|n| n.starts_with(".SISR-Setup-")));
    }

    impl Fixture {
        fn new(update: bool) -> Self {
            let root = std::env::temp_dir().join(unique_name());
            fs::create_dir(&root).unwrap();
            let target = root.join("旧版本 with spaces");
            let stage = root.join("staged");
            for file in payload::FILES {
                let new = stage.join(file);
                fs::create_dir_all(new.parent().unwrap()).unwrap();
                fs::write(new, b"new").unwrap();
                if update {
                    let old = target.join(file);
                    fs::create_dir_all(old.parent().unwrap()).unwrap();
                    fs::write(old, b"old").unwrap();
                }
            }
            let fixture = Self { root, target, stage };
            if update {
                for file in Self::PERSONAL {
                    let path = fixture.target.join(file);
                    fs::create_dir_all(path.parent().unwrap()).unwrap();
                    fs::write(path, file).unwrap();
                }
            }
            fixture
        }

        const PERSONAL: [&'static str; 6] = ["Data/settings.json", "Data/gih_known_devices.json",
            "Data/gih_state.json", "Backups/key.vdf", "templates/personal.vdf", "other.txt"];

        fn unchanged(&self) {
            for file in Self::PERSONAL {
                assert_eq!(fs::read_to_string(self.target.join(file)).unwrap(), file);
            }
        }
        fn installed(&self, value: &[u8]) {
            for file in payload::FILES {
                assert_eq!(fs::read(self.target.join(file)).unwrap(), value, "{file}");
            }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            assert_eq!(self.root.parent(), Some(std::env::temp_dir().as_path()));
            assert!(self.root.file_name().unwrap().to_string_lossy().starts_with(".SISR-Setup-"));
            fs::remove_dir_all(&self.root).unwrap();
        }
    }

    #[test]
    fn detect_only_explicit_local_install_directories() {
        for invalid in [r"C:\", "relative", r"C:\parent\..\other", r"\\server\share\folder", "X:relative"] {
            assert!(check_path(Path::new(invalid)).is_err(), "{invalid}");
        }
        let f = Fixture::new(false);
        assert!(!check_destination(&f.target).unwrap());
        fs::create_dir_all(f.target.join("Data")).unwrap();
        fs::write(f.target.join("Data/settings.json"), b"old").unwrap();
        assert!(!check_destination(&f.target).unwrap());
        fs::write(f.target.join("someone-else.txt"), b"user").unwrap();
        assert!(check_destination(&f.target).is_err());
    }

    #[test]
    fn both_installs_preserve_data_and_only_publish_after_driver_success() {
        for update in [false, true] {
            let f = Fixture::new(update);
            assert_eq!(check_destination(&f.target).unwrap(), update);
            assert!(publish(&f.target, &f.stage, || {
                assert!(!f.target.join(APP).exists());
                Ok(true)
            }).unwrap());
            f.installed(b"new");
            assert!(f.target.join("Data").is_dir());
            if update { f.unchanged(); }
        }
    }

    #[test]
    fn a_failed_recovery_uses_the_trusted_stage_and_leaves_old_files() {
        let f = Fixture::new(true);
        let result = recover_existing(&f.target, &f.stage, |helper| {
            assert_eq!(helper, f.stage.join("GIH.Switch.exe"));
            for name in ["Data/gih_known_devices.json","Data/gih_state.json"] {
                assert_eq!(fs::read_to_string(f.stage.join(name)).unwrap(), name);
            }
            assert!(!f.stage.join("Data/settings.json").exists());
            3
        });
        assert!(result.is_err());
        f.installed(b"old");
        f.unchanged();
    }

    #[test]
    fn failed_driver_update_rolls_back_the_program_but_never_the_data() {
        let f = Fixture::new(true);
        let result = publish(&f.target, &f.stage, || driver_exit("HidHide", 1603, true));
        assert!(result.unwrap_err().contains("1603"));
        f.installed(b"old");
        f.unchanged();
        assert!(!fs::read_dir(&f.target).unwrap().any(|item|
            item.unwrap().file_name().to_string_lossy().starts_with(".SISR-Setup-")));
    }

    #[test]
    fn failure_while_moving_in_use_files_restores_all_prior_files() {
        let f = Fixture::new(true);
        let _lock = fs::OpenOptions::new().read(true).share_mode(1)
            .open(f.target.join("Uninstall.exe")).unwrap();
        let result = publish(&f.target, &f.stage, || panic!("driver action cannot start"));
        assert!(result.is_err());
        f.installed(b"old");
        f.unchanged();
    }

    #[test]
    fn unrecognized_replacement_is_not_destroyed_by_rollback() {
        let f = Fixture::new(true);
        let result = publish(&f.target, &f.stage, || {
            fs::write(f.target.join("templates/gamepad.vdf"), b"concurrent edit").unwrap();
            Err("cancel".into())
        });
        assert!(result.unwrap_err().contains("回退未全部完成"));
        assert_eq!(fs::read(f.target.join("templates/gamepad.vdf")).unwrap(), b"concurrent edit");
        let backup = fs::read_dir(&f.target).unwrap().flatten()
            .map(|item| item.path().join("old/templates/gamepad.vdf")).find(|p| p.is_file()).unwrap();
        assert_eq!(fs::read(backup).unwrap(), b"old");
        f.unchanged();
    }

    #[test]
    fn reinstall_preserves_only_recognized_diagnostics_and_pending_uninstaller() {
        let f = Fixture::new(false);
        fs::create_dir_all(f.target.join("Data")).unwrap();
        let keep = ["Data/settings.json", "engine.log", "winusb-errors.log", "winusb-errors.log.1",
            "cycle.log", "native-panic.log", "SISR-Uninstall-42-1798303020590030500.tmp"];
        for name in keep {
            fs::write(f.target.join(name), name).unwrap();
        }
        assert_eq!(check_destination(&f.target), Ok(false));
        for name in ["unknown.log", "engine.log.bak", "SISR-Uninstall-abc-1.tmp",
            "SISR-Uninstall-1-2-3.tmp", "SISR-Uninstall-1-2.tmp.bak"]
        {
            let path = f.target.join(name);
            fs::write(&path, "user").unwrap();
            assert!(check_destination(&f.target).is_err(), "{name}");
            fs::remove_file(path).unwrap();
        }
        publish(&f.target, &f.stage, || Ok(false)).unwrap();
        f.installed(b"new");
        for name in keep {
            assert_eq!(fs::read_to_string(f.target.join(name)).unwrap(), name);
        }
    }

    #[test]
    fn missing_file_during_successful_driver_step_prevents_publish_and_restores_originals() {
        for update in [true, false] {
            let f = Fixture::new(update);
            let result = publish(&f.target, &f.stage, || {
                fs::remove_file(f.target.join("Engine/sisrcore.dll")).unwrap();
                Ok(true)
            });
            let error = result.unwrap_err();
            assert!(error.contains("sisrcore.dll") && !error.contains("未全部完成"), "{error}");
            if update {
                f.installed(b"old");
                f.unchanged();
            } else {
                assert!(payload::FILES.iter().all(|name| !f.target.join(name).exists()));
                assert_eq!(check_destination(&f.target), Ok(false));
            }
            assert!(!fs::read_dir(&f.target).unwrap().flatten().any(|entry|
                entry.file_name().to_string_lossy().starts_with(".SISR-Setup-")));
        }
    }

    #[test]
    fn successful_driver_step_cannot_commit_a_same_length_replacement() {
        let f = Fixture::new(true);
        let name = "templates/gamepad.vdf";
        let result = publish(&f.target, &f.stage, || {
            fs::write(f.target.join(name), b"alt").unwrap();
            Ok(false)
        });
        let error = result.unwrap_err();
        assert!(error.contains("gamepad.vdf") && error.contains("回退未全部完成"), "{error}");
        assert_eq!(fs::read(f.target.join(name)).unwrap(), b"alt");
        let backup = fs::read_dir(&f.target).unwrap().flatten()
            .map(|item| item.path().join("old").join(name)).find(|p| p.is_file()).unwrap();
        assert_eq!(fs::read(backup).unwrap(), b"old");
        f.unchanged();
    }

    #[test]
    fn changed_staged_executable_is_neither_launched_nor_deleted() {
        let f = Fixture::new(true);
        let mut replacement = PathBuf::new();
        let result = publish(&f.target, &f.stage, || {
            replacement = fs::read_dir(&f.target).unwrap().flatten()
                .map(|e| e.path().join("new").join(APP)).find(|p| p.is_file()).unwrap();
            fs::write(&replacement, b"alt").unwrap();
            Ok(false)
        });
        assert!(result.unwrap_err().contains(APP));
        assert_eq!(fs::read(replacement).unwrap(), b"alt");
        f.installed(b"old");
        f.unchanged();
    }

    #[test]
    fn verified_copy_checks_last_partial_block_and_holds_the_file_until_commit() {
        let f = Fixture::new(true);
        let original = f.stage.join(APP);
        let copy = f.target.join(APP);
        let mut bytes = vec![b'X'; 65537];
        fs::write(&original, &bytes).unwrap();
        fs::write(&copy, &bytes).unwrap();
        let held = verified_copy(&original, &copy, false).unwrap();
        assert!(fs::OpenOptions::new().write(true).open(&copy).is_err());
        assert!(fs::remove_file(&copy).is_err());
        drop(held);
        *bytes.last_mut().unwrap() = b'Y';
        fs::write(&copy, &bytes).unwrap();
        assert!(verified_copy(&original, &copy, false).is_err());
    }

    #[test]
    fn incomplete_payload_cannot_enter_the_update_phase() {
        let f = Fixture::new(true);
        fs::remove_file(f.stage.join("Engine/sisrcore.dll")).unwrap();
        assert!(publish(&f.target, &f.stage, || panic!("must not install")).is_err());
        f.installed(b"old");
        f.unchanged();
    }

    #[test]
    fn driver_success_and_reboot_are_distinct() {
        assert_eq!(driver_exit("MSI", 0, true), Ok(false));
        assert_eq!(driver_exit("MSI", 3010, true), Ok(true));
        for code in [-1, 1, 2, 3, 4, 1603] {
            assert!(driver_exit("MSI", code, true).is_err());
            assert!(driver_exit("USBip", code, false).is_err());
        }
        assert!(driver_exit("USBip", 3010, false).is_err());
    }
}

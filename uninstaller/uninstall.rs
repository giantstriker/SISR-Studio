#![windows_subsystem = "windows"]
//! Native Win32 Rust uninstaller for SISR Studio (~0.3 MB, zero .NET runtime).
//! Restores physical gamepad drivers via GIH.Switch.exe --restore, optionally
//! uninstalls HidHide & USB/IP drivers, removes shortcuts & registry entries,
//! and self-deletes the application directory.

use std::ffi::{OsStr, OsString, c_void};
use std::fs;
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

const WS_OVERLAPPED: u32 = 0x0000_0000;
const WS_CAPTION: u32 = 0x00C0_0000;
const WS_SYSMENU: u32 = 0x0008_0000;
const WS_MINIMIZEBOX: u32 = 0x0002_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_CHILD: u32 = 0x4000_0000;
const WS_TABSTOP: u32 = 0x0001_0000;
const BS_AUTOCHECKBOX: u32 = 0x0003;
const BS_DEFPUSHBUTTON: u32 = 0x0001;
const SS_PATHELLIPSIS: u32 = 0x4000;
const WM_CREATE: u32 = 0x0001;
const WM_DESTROY: u32 = 0x0002;
const WM_CLOSE: u32 = 0x0010;
const WM_SETFONT: u32 = 0x0030;
const WM_SETICON: u32 = 0x0080;
const WM_COMMAND: u32 = 0x0111;
const WM_CTLCOLORSTATIC: u32 = 0x0138;
const WM_APP: u32 = 0x8000;
const WM_APP_PROGRESS: u32 = WM_APP + 1;
const WM_APP_FAILED: u32 = WM_APP + 3;
const WM_APP_DONE: u32 = WM_APP + 2;
const BM_GETCHECK: u32 = 0x00F0;
const PBM_SETRANGE: u32 = 0x0401;
const PBM_SETPOS: u32 = 0x0402;
const MB_OK: u32 = 0x0000_0000;
const MB_YESNO: u32 = 0x0000_0004;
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
const PROCESS_TERMINATE: u32 = 0x0001;
const PROCESS_SYNCHRONIZE: u32 = 0x0010_0000;
const HKEY_LOCAL_MACHINE: HKEY = 0x8000_0002usize as HKEY;
const KEY_READ: u32 = 0x20019;
const KEY_WRITE: u32 = 0x20006;
const CSIDL_DESKTOPDIRECTORY: i32 = 0x0010;
const CSIDL_COMMON_PROGRAMS: i32 = 0x0017;
const CSIDL_COMMON_APPDATA: i32 = 0x0023;
const CSIDL_APPDATA: i32 = 0x001A;
const CSIDL_LOCAL_APPDATA: i32 = 0x001C;
const ICC_PROGRESS_CLASS: u32 = 0x0000_0020;

const ID_CHK_DRIVERS: usize = 101;
const ID_BTN_UNINSTALL: usize = 102;
const ID_LBL_STATUS: usize = 103;
const ID_PROGRESS: usize = 104;
const ID_LBL_PATH: usize = 105;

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
    fn RegisterClassExW(wc: *const WNDCLASSEXW) -> u16;
    fn CreateWindowExW(
        ex: u32, cls: *const u16, title: *const u16, style: u32,
        x: i32, y: i32, w: i32, h: i32,
        parent: HWND, menu: HMENU, inst: HINSTANCE, param: *mut c_void,
    ) -> HWND;
    fn ShowWindow(hwnd: HWND, cmd: i32) -> i32;
    fn UpdateWindow(hwnd: HWND) -> i32;
    fn GetMessageW(msg: *mut MSG, hwnd: HWND, min: u32, max: u32) -> i32;
    fn TranslateMessage(msg: *const MSG) -> i32;
    fn DispatchMessageW(msg: *const MSG) -> LRESULT;
    fn DefWindowProcW(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT;
    fn PostQuitMessage(code: i32);
    fn PostMessageW(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> i32;
    fn SendMessageW(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT;
    fn SetWindowTextW(hwnd: HWND, text: *const u16) -> i32;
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
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> HANDLE;
    fn Process32FirstW(snap: HANDLE, entry: *mut PROCESSENTRY32W) -> i32;
    fn Process32NextW(snap: HANDLE, entry: *mut PROCESSENTRY32W) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> HANDLE;
    fn TerminateProcess(proc: HANDLE, code: u32) -> i32;
    fn WaitForSingleObject(handle: HANDLE, ms: u32) -> u32;
    fn CloseHandle(handle: HANDLE) -> i32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegOpenKeyExW(hkey: HKEY, sub: *const u16, opt: u32, sam: u32, out: *mut HKEY) -> i32;
    fn RegEnumKeyExW(
        hkey: HKEY, idx: u32, name: *mut u16, len: *mut u32,
        res: *mut u32, cls: *mut u16, cls_len: *mut u32, ft: *mut c_void,
    ) -> i32;
    fn RegQueryValueExW(
        hkey: HKEY, name: *const u16, res: *mut u32, typ: *mut u32,
        data: *mut u8, len: *mut u32,
    ) -> i32;
    fn RegDeleteTreeW(hkey: HKEY, sub: *const u16) -> i32;
    fn RegCloseKey(hkey: HKEY) -> i32;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHGetFolderPathW(hwnd: HWND, csidl: i32, token: HANDLE, flags: u32, path: *mut u16) -> i32;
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

struct AppState {
    app_dir: PathBuf,
    status_text: String,
    progress: i32,
    busy: bool,
    removed_drivers: bool,
    font_regular: HFONT,
    font_bold: HFONT,
    lbl_path: HWND,
}

unsafe impl Send for AppState {}

fn state() -> &'static Mutex<AppState> {
    static STATE: OnceLock<Mutex<AppState>> = OnceLock::new();
    STATE.get_or_init(|| {
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
        let dir = exe.parent().unwrap_or_else(|| Path::new(".")).to_path_buf();
        Mutex::new(AppState {
            app_dir: dir,
            status_text: "准备就绪".into(),
            progress: 0,
            busy: false,
            removed_drivers: false,
            font_regular: null_mut(),
            font_bold: null_mut(),
            lbl_path: null_mut(),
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

fn kill_processes_by_name(names: &[&str]) {
    let my_pid = std::process::id();
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap.is_null() || snap as isize == -1 {
        return;
    }
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dw_size = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    if unsafe { Process32FirstW(snap, &mut entry) } != 0 {
        loop {
            if entry.th32_process_id != my_pid {
                let len = entry.sz_exe_file.iter().position(|&c| c == 0).unwrap_or(0);
                let exe = OsString::from_wide(&entry.sz_exe_file[..len])
                    .to_string_lossy()
                    .to_ascii_lowercase();
                if names.iter().any(|n| exe == *n) {
                    let h = unsafe {
                        OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, entry.th32_process_id)
                    };
                    if !h.is_null() {
                        unsafe {
                            TerminateProcess(h, 0);
                            WaitForSingleObject(h, 2500);
                            CloseHandle(h);
                        }
                    }
                }
            }
            if unsafe { Process32NextW(snap, &mut entry) } == 0 {
                break;
            }
        }
    }
    unsafe { CloseHandle(snap) };
}

fn run_hidden(exe: &Path, args: &[&str]) -> Result<(), String> {
    let code = Command::new(exe).args(args).creation_flags(CREATE_NO_WINDOW)
        .status().map_err(|e| e.to_string())?.code();
    check_exit(code, exe == Path::new("msiexec.exe"))
}
fn check_exit(code: Option<i32>, msi: bool) -> Result<(), String> {
    match code {
        Some(0) => Ok(()),
        Some(3010) if msi => Ok(()),
        Some(n) => Err(format!("退出码 {n}")),
        None => Err("进程异常结束".into()),
    }
}
fn fail(hwnd: usize, reason: &str) {
    post_progress(hwnd, 0, reason);
    unsafe { PostMessageW(hwnd as HWND, WM_APP_FAILED, 0, 0) };
}
#[path = "../installer/usbip.rs"]
mod usbip;
use usbip::usbip_uninstaller;

#[test]
fn restore_must_succeed() {
    assert!(check_exit(Some(0), false).is_ok());
    for code in [1, 2, 3, 4, 3010] { assert!(check_exit(Some(code), false).is_err()); }
    assert!(check_exit(None, false).is_err());
    assert!(check_exit(Some(3010), true).is_ok());
}
fn find_hidhide_product_codes() -> Vec<String> {
    let mut out = Vec::new();
    for root in [
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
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
                let mut buf = vec![0u8; 512];
                let mut len = buf.len() as u32;
                let mut typ = 0u32;
                if unsafe {
                    RegQueryValueExW(
                        hsub, wide("DisplayName").as_ptr(), null_mut(), &mut typ,
                        buf.as_mut_ptr(), &mut len,
                    )
                } == 0 && len >= 2
                {
                    let words: Vec<u16> = buf[..len as usize]
                        .chunks_exact(2)
                        .map(|c| u16::from_le_bytes([c[0], c[1]]))
                        .take_while(|&w| w != 0)
                        .collect();
                    let disp = OsString::from_wide(&words).to_string_lossy().to_ascii_lowercase();
                    if disp.contains("hidhide") {
                        out.push(sub_name);
                    }
                }
                unsafe { RegCloseKey(hsub) };
            }
        }
        unsafe { RegCloseKey(hroot) };
    }
    out
}

fn do_uninstall(hwnd: usize, app_dir: PathBuf, remove_drivers: bool) {
    let switcher = app_dir.join("GIH.Switch.exe");
    if !switcher.is_file() {
        return fail(hwnd, "缺少 GIH.Switch.exe，无法恢复手柄。请修复安装后重试。");
    }
    post_progress(hwnd, 15, "正在关闭 SISR Studio 及相关进程...");
    kill_processes_by_name(&[
        "sisr studio.exe",
        "sisr-studio.exe",
        "gih.mapped.exe",
        // --restore signals the existing switcher and waits for its lease.
    ]);

    post_progress(hwnd, 35, "正在恢复实体手柄原生驱动...");
    if let Err(e) = run_hidden(&switcher, &["--restore"]) {
        return fail(hwnd, &format!("手柄恢复失败（{e}）。已保留程序和恢复资料，请检查设备后重试。"));
    }
    if remove_drivers {
        let usbip = match usbip_uninstaller() {
            Ok(path) => path,
            Err(e) => return fail(hwnd, &e),
        };
        post_progress(hwnd, 55, "正在卸载 HidHide 与 USB/IP 驱动...");
        for code in find_hidhide_product_codes() {
            if let Err(e) = run_hidden(Path::new("msiexec.exe"), &["/x", &code, "/qn", "/norestart"]) {
                return fail(hwnd, &format!("HidHide 卸载失败（{e}），请检查驱动后重试。"));
            }
        }
        if let Some(exe) = usbip
            && let Err(e) = run_hidden(&exe, &["/VERYSILENT", "/NORESTART"]) {
            return fail(hwnd, &format!("USBip 卸载失败（{e}），请检查驱动后重试。"));
        }
        for csidl in [CSIDL_COMMON_APPDATA, CSIDL_APPDATA, CSIDL_LOCAL_APPDATA] {
            if let Some(base) = special_dir(csidl) {
                let d = base.join("Nefarius Software Solutions e.U.").join("HidHide");
                let _ = fs::remove_dir_all(d);
            }
        }
    }

    post_progress(hwnd, 80, "正在清理快捷方式、注册表与残留日志...");
    if let Some(desk) = special_dir(CSIDL_DESKTOPDIRECTORY) {
        let _ = fs::remove_file(desk.join("SISR Studio.lnk"));
    }
    if let Some(programs) = special_dir(CSIDL_COMMON_PROGRAMS) {
        let _ = fs::remove_dir_all(programs.join("SISR Studio"));
    }
    if let Some(local) = special_dir(CSIDL_LOCAL_APPDATA) {
        let _ = fs::remove_dir_all(local.join("GIH"));
    }
    let mut hkey: HKEY = null_mut();
    if unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall").as_ptr(),
            0,
            KEY_WRITE,
            &mut hkey,
        )
    } == 0
    {
        unsafe {
            RegDeleteTreeW(hkey, wide("SISRStudio").as_ptr());
            RegCloseKey(hkey);
        }
    }

    post_progress(hwnd, 95, "正在移除安装目录...");
    unsafe { PostMessageW(hwnd as HWND, WM_APP_DONE, remove_drivers as usize, 0) };
}

unsafe fn create_ctrl(
    parent: HWND, cls: &str, text: &str, style: u32,
    x: i32, y: i32, w: i32, h: i32, id: usize, font: HFONT,
) -> HWND {
    let hwnd = unsafe {
        CreateWindowExW(
            0, wide(cls).as_ptr(), wide(text).as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            x, y, w, h, parent, id as HMENU, GetModuleHandleW(null()), null_mut(),
        )
    };
    if !font.is_null() {
        unsafe { SendMessageW(hwnd, WM_SETFONT, font as WPARAM, 1) };
    }
    hwnd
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
            let app_dir = state().lock().unwrap().app_dir.display().to_string();
            unsafe {
                create_ctrl(hwnd, "STATIC", "卸载 SISR Studio", 0, 20, 16, 440, 26, 0, font_bold);
                let lbl_path = create_ctrl(
                    hwnd, "STATIC", &format!("目标目录：{app_dir}"), SS_PATHELLIPSIS,
                    20, 48, 440, 20, ID_LBL_PATH, font_regular,
                );
                create_ctrl(
                    hwnd, "STATIC",
                    "将自动恢复实体手柄原生驱动、关闭相关进程，并彻底删除快捷方式与本目录所有文件。",
                    0, 20, 74, 440, 38, 0, font_regular,
                );
                create_ctrl(
                    hwnd, "BUTTON", "同时卸载 HidHide 与 USB/IP 系统驱动并清理驱动配置数据",
                    BS_AUTOCHECKBOX | WS_TABSTOP, 20, 118, 440, 22, ID_CHK_DRIVERS, font_regular,
                );
                let prog = create_ctrl(
                    hwnd, "msctls_progress32", "", 0, 20, 150, 440, 18, ID_PROGRESS, null_mut(),
                );
                SendMessageW(prog, PBM_SETRANGE, 0, (100isize) << 16);
                create_ctrl(hwnd, "STATIC", "准备就绪", 0, 20, 180, 320, 22, ID_LBL_STATUS, font_regular);
                create_ctrl(
                    hwnd, "BUTTON", "确认卸载", BS_DEFPUSHBUTTON | WS_TABSTOP,
                    356, 176, 104, 32, ID_BTN_UNINSTALL, font_regular,
                );
                let icon = LoadIconW(GetModuleHandleW(null()), 1 as *const u16);
                if !icon.is_null() {
                    SendMessageW(hwnd, WM_SETICON, 0, icon as LPARAM);
                    SendMessageW(hwnd, WM_SETICON, 1, icon as LPARAM);
                }
                if let Ok(mut st) = state().lock() {
                    st.font_regular = font_regular;
                    st.font_bold = font_bold;
                    st.lbl_path = lbl_path;
                }
            }
            0
        }
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            let ctrl = lparam as HWND;
            unsafe {
                SetBkMode(hdc, TRANSPARENT);
                let is_path = state().lock().map(|s| s.lbl_path == ctrl).unwrap_or(false);
                if is_path {
                    SetTextColor(hdc, 0x00696969); // DimGray
                }
                GetSysColorBrush(COLOR_WINDOW as i32) as LRESULT
            }
        }
        WM_COMMAND => {
            if (wparam & 0xFFFF) == ID_BTN_UNINSTALL {
                let (busy, app_dir) = {
                    let st = state().lock().unwrap();
                    (st.busy, st.app_dir.clone())
                };
                if busy {
                    return 0;
                }
                let prompt = format!("确定要彻底卸载并删除目录吗？\n{}", app_dir.display());
                let ans = unsafe {
                    MessageBoxW(
                        hwnd,
                        wide(&prompt).as_ptr(),
                        wide("确认卸载 SISR Studio").as_ptr(),
                        MB_YESNO | MB_ICONWARNING,
                    )
                };
                if ans != IDYES {
                    return 0;
                }
                let chk = unsafe { GetDlgItem(hwnd, ID_CHK_DRIVERS as i32) };
                let remove_drivers = unsafe { SendMessageW(chk, BM_GETCHECK, 0, 0) } != 0;
                unsafe {
                    EnableWindow(GetDlgItem(hwnd, ID_BTN_UNINSTALL as i32), 0);
                    EnableWindow(chk, 0);
                }
                if let Ok(mut st) = state().lock() {
                    st.busy = true;
                    st.removed_drivers = remove_drivers;
                }
                let hwnd_raw = hwnd as usize;
                std::thread::spawn(move || do_uninstall(hwnd_raw, app_dir, remove_drivers));
            }
            0
        }
        WM_APP_PROGRESS => {
            let (text, pct) = {
                let st = state().lock().unwrap();
                (st.status_text.clone(), st.progress)
            };
            unsafe {
                SetWindowTextW(GetDlgItem(hwnd, ID_LBL_STATUS as i32), wide(&text).as_ptr());
                SendMessageW(GetDlgItem(hwnd, ID_PROGRESS as i32), PBM_SETPOS, pct as WPARAM, 0);
            }
            0
        }
        WM_APP_FAILED => {
            let reason = {
                let mut st = state().lock().unwrap();
                st.busy = false;
                st.status_text.clone()
            };
            unsafe {
                EnableWindow(GetDlgItem(hwnd, ID_BTN_UNINSTALL as i32), 1);
                EnableWindow(GetDlgItem(hwnd, ID_CHK_DRIVERS as i32), 1);
                MessageBoxW(hwnd, wide(&reason).as_ptr(), wide("卸载已停止").as_ptr(), MB_OK | MB_ICONWARNING);
            }
            0
        }
        WM_APP_DONE => {
            let remove_drivers = wparam != 0;
            let app_dir = state().lock().unwrap().app_dir.clone();
            let msg_txt = if remove_drivers {
                "SISR Studio 及相关驱动已卸载完成。若卸载了内核驱动，建议重启一次电脑以彻底释放驱动文件。"
            } else {
                "SISR Studio 已彻底卸载完成。"
            };
            unsafe {
                SendMessageW(GetDlgItem(hwnd, ID_PROGRESS as i32), PBM_SETPOS, 100, 0);
                MessageBoxW(
                    hwnd,
                    wide(msg_txt).as_ptr(),
                    wide("卸载完成").as_ptr(),
                    MB_OK | MB_ICONINFORMATION,
                );
            }
            let safe_dir = app_dir.display().to_string().replace('"', "");
            let _ = Command::new("cmd.exe")
                .args(["/c", &format!("timeout /t 2 /nobreak >nul & rd /s /q \"{safe_dir}\"")])
                .current_dir(std::env::temp_dir())
                .creation_flags(CREATE_NO_WINDOW)
                .spawn();
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_CLOSE => {
            let busy = state().lock().map(|s| s.busy).unwrap_or(false);
            if !busy {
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

fn main() {
    unsafe {
        let icc = INITCOMMONCONTROLSEX {
            dw_size: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dw_icc: ICC_PROGRESS_CLASS,
        };
        InitCommonControlsEx(&icc);

        let hinst = GetModuleHandleW(null());
        let cls = wide("SISRStudioUninstallWnd");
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
        let mut rc = RECT { left: 0, top: 0, right: 480, bottom: 228 };
        AdjustWindowRectEx(&mut rc, style, 0, 0);
        let ww = rc.right - rc.left;
        let wh = rc.bottom - rc.top;
        let x = (GetSystemMetrics(SM_CXSCREEN) - ww) / 2;
        let y = (GetSystemMetrics(SM_CYSCREEN) - wh) / 2;

        let hwnd = CreateWindowExW(
            0, cls.as_ptr(), wide("卸载 SISR Studio").as_ptr(), style,
            x, y, ww, wh, null_mut(), null_mut(), hinst, null_mut(),
        );
        ShowWindow(hwnd, 1);
        UpdateWindow(hwnd);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

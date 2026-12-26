#![windows_subsystem = "windows"]
//! Native Win32 Rust installer for SISR Studio (~1 MB shell + appended payload.zip).
//! Zero .NET runtime, ComCtl32 v6 visual styles, full parity with the previous installer:
//! directory selection, running-process prompt, ZIP extraction, settings.json preservation,
//! HidHide & USB/IP overwrite/skip prompts, shortcuts & Add/Remove Programs registration.

use std::ffi::{OsStr, OsString, c_void};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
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
const PROCESS_TERMINATE: u32 = 0x0001;
const PROCESS_SYNCHRONIZE: u32 = 0x0010_0000;
const HKEY_LOCAL_MACHINE: HKEY = 0x8000_0002usize as HKEY;
const KEY_READ: u32 = 0x20019;
const KEY_WRITE: u32 = 0x20006;
const REG_SZ: u32 = 1;
const REG_DWORD: u32 = 4;
const CSIDL_DESKTOPDIRECTORY: i32 = 0x0010;
const CSIDL_COMMON_DESKTOPDIRECTORY: i32 = 0x0019;
const CSIDL_COMMON_PROGRAMS: i32 = 0x0017;
const CSIDL_COMMON_APPDATA: i32 = 0x0023;
const CSIDL_APPDATA: i32 = 0x001A;
const CSIDL_LOCAL_APPDATA: i32 = 0x001C;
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
    fn TerminateProcess(proc: HANDLE, code: u32) -> i32;
    fn WaitForSingleObject(handle: HANDLE, ms: u32) -> u32;
    fn CloseHandle(handle: HANDLE) -> i32;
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
    target_dir: String,
    error_text: String,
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
            target_dir: String::new(),
            error_text: String::new(),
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

fn find_processes(name_lower: &str) -> Vec<u32> {
    let my_pid = std::process::id();
    let mut pids = Vec::new();
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap.is_null() || snap as isize == -1 {
        return pids;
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
                if exe == name_lower {
                    pids.push(entry.th32_process_id);
                }
            }
            if unsafe { Process32NextW(snap, &mut entry) } == 0 {
                break;
            }
        }
    }
    unsafe { CloseHandle(snap) };
    pids
}

fn terminate_pids(pids: &[u32]) {
    for &pid in pids {
        let h = unsafe { OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, pid) };
        if !h.is_null() {
            unsafe {
                TerminateProcess(h, 0);
                WaitForSingleObject(h, 3000);
                CloseHandle(h);
            }
        }
    }
}

fn run_hidden(exe: &Path, args: &[&str]) -> i32 {
    Command::new(exe)
        .args(args)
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

fn clean_hidhide_data() {
    for csidl in [CSIDL_COMMON_APPDATA, CSIDL_APPDATA, CSIDL_LOCAL_APPDATA] {
        if let Some(base) = special_dir(csidl) {
            let _ = fs::remove_dir_all(base.join("Nefarius Software Solutions e.U.").join("HidHide"));
        }
    }
}

/// Remove top-level JSON string keys `GihShieldEnabled` and `ShieldMode` from `settings.json`
/// while preserving every other preference (MsGyroCurve, LiveSync, Rumble, Backups, etc.).
fn strip_shield_keys_from_settings(settings_path: &Path) {
    let Ok(raw) = fs::read_to_string(settings_path) else {
        return;
    };
    let s = raw.trim();
    if !(s.starts_with('{') && s.ends_with('}')) {
        return;
    }
    let bytes = s.as_bytes();
    let n = bytes.len();
    let mut i = 1; // right after '{'
    let mut pairs: Vec<&str> = Vec::new();

    let skip_ws = |idx: &mut usize| {
        while *idx < n && bytes[*idx].is_ascii_whitespace() {
            *idx += 1;
        }
    };
    let skip_str = |idx: &mut usize| -> Option<(usize, usize)> {
        if *idx >= n || bytes[*idx] != b'"' {
            return None;
        }
        let start = *idx;
        *idx += 1;
        while *idx < n {
            match bytes[*idx] {
                b'\\' => *idx += 2,
                b'"' => {
                    *idx += 1;
                    return Some((start, *idx));
                }
                _ => *idx += 1,
            }
        }
        None
    };

    while i < n - 1 {
        skip_ws(&mut i);
        if i >= n - 1 || bytes[i] == b'}' {
            break;
        }
        let pair_start = i;
        let Some((ks, ke)) = skip_str(&mut i) else {
            return;
        };
        let key_name = &s[ks + 1..ke - 1];
        skip_ws(&mut i);
        if i >= n - 1 || bytes[i] != b':' {
            return;
        }
        i += 1;
        skip_ws(&mut i);
        // Skip arbitrary JSON value (string / nested object / nested array / primitive)
        let mut depth = 0i32;
        while i < n - 1 {
            match bytes[i] {
                b'"' => {
                    if skip_str(&mut i).is_none() {
                        return;
                    }
                }
                b'{' | b'[' => {
                    depth += 1;
                    i += 1;
                }
                b'}' | b']' => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                    i += 1;
                }
                b',' if depth == 0 => break,
                _ => i += 1,
            }
        }
        let pair_end = i;
        if key_name != "GihShieldEnabled" && key_name != "ShieldMode" {
            pairs.push(s[pair_start..pair_end].trim());
        }
        if i < n - 1 && bytes[i] == b',' {
            i += 1;
        }
    }
    let out = format!("{{{}}}", pairs.join(","));
    let _ = fs::write(settings_path, out);
}

fn extract_payload(target_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(target_dir).map_err(|e| format!("无法创建安装目录：{e}"))?;
    let exe = std::env::current_exe().map_err(|e| format!("无法定位安装包：{e}"))?;
    let mut f = File::open(&exe).map_err(|e| format!("无法读取安装包：{e}"))?;
    let total_len = f.metadata().map_err(|e| e.to_string())?.len();
    if total_len < 32 {
        return Err("安装包内缺少程序载荷。".into());
    }
    f.seek(SeekFrom::End(-16)).map_err(|e| e.to_string())?;
    let mut footer = [0u8; 16];
    f.read_exact(&mut footer).map_err(|e| e.to_string())?;
    if &footer[..8] != PAYLOAD_MAGIC {
        return Err("安装包载荷校验失败（未找到内置压缩包标记）。".into());
    }
    let offset = u64::from_le_bytes(footer[8..16].try_into().unwrap());
    let payload_end = total_len - 16;
    if offset >= payload_end {
        return Err("安装包载荷偏移量无效。".into());
    }
    let mut remaining = payload_end - offset;
    let tmp_zip = std::env::temp_dir().join(format!("sisr-setup-payload-{}.zip", std::process::id()));
    {
        f.seek(SeekFrom::Start(offset)).map_err(|e| e.to_string())?;
        let mut out = File::create(&tmp_zip).map_err(|e| format!("无法写入临时压缩包：{e}"))?;
        let mut buf = vec![0u8; 256 * 1024];
        while remaining > 0 {
            let chunk = remaining.min(buf.len() as u64) as usize;
            let n = f.read(&mut buf[..chunk]).map_err(|e| format!("读取载荷失败：{e}"))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n]).map_err(|e| format!("写入临时文件失败：{e}"))?;
            remaining -= n as u64;
        }
    }

    // Extract via Windows built-in tar.exe (libarchive, supports UTF-8 zip natively); fallback to PowerShell.
    let tar_exe = system_dir().join("tar.exe");
    let zip_str = tmp_zip.to_string_lossy().into_owned();
    let dst_str = target_dir.to_string_lossy().into_owned();
    let mut ok = tar_exe.is_file() && run_hidden(&tar_exe, &["-xf", &zip_str, "-C", &dst_str]) == 0;
    if !ok {
        let ps_cmd = format!(
            "Add-Type -AssemblyName System.IO.Compression.FileSystem; $z=[IO.Compression.ZipFile]::OpenRead('{}'); foreach($e in $z.Entries){{$p=Join-Path '{}' $e.FullName; if([string]::IsNullOrEmpty($e.Name)){{New-Item -ItemType Directory -Force -Path $p|Out-Null}}else{{New-Item -ItemType Directory -Force -Path (Split-Path $p)|Out-Null; [IO.Compression.ZipFileExtensions]::ExtractToFile($e,$p,$true)}}}}; $z.Dispose()",
            zip_str.replace('\'', "''"),
            dst_str.replace('\'', "''")
        );
        ok = run_hidden(Path::new("powershell.exe"), &["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps_cmd]) == 0;
    }
    let _ = fs::remove_file(&tmp_zip);
    if !ok {
        return Err("解压安装包文件失败，请检查目标目录写入权限或关闭占用程序。".into());
    }

    let data_dir = target_dir.join("Data");
    let _ = fs::create_dir_all(&data_dir);
    for stale in ["gih_known_devices.json", "gih_state.json"] {
        let _ = fs::remove_file(data_dir.join(stale));
    }
    strip_shield_keys_from_settings(&data_dir.join("settings.json"));
    Ok(())
}

fn set_reg_sz(hkey: HKEY, name: &str, value: &str) {
    let wv = wide(value);
    unsafe {
        RegSetValueExW(
            hkey,
            wide(name).as_ptr(),
            0,
            REG_SZ,
            wv.as_ptr() as *const u8,
            (wv.len() * 2) as u32,
        );
    }
}

fn set_reg_dword(hkey: HKEY, name: &str, value: u32) {
    unsafe {
        RegSetValueExW(
            hkey,
            wide(name).as_ptr(),
            0,
            REG_DWORD,
            &value as *const u32 as *const u8,
            4,
        );
    }
}

fn register_uninstall(install_dir: &Path, exe_path: &Path, uninst_exe: &Path) {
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
    if rc == 0 {
        set_reg_sz(hkey, "DisplayName", "SISR Studio (GIH)");
        set_reg_sz(hkey, "DisplayVersion", "1.0.0");
        set_reg_sz(hkey, "Publisher", "SISR Studio");
        set_reg_sz(hkey, "InstallLocation", &install_dir.to_string_lossy());
        set_reg_sz(hkey, "DisplayIcon", &exe_path.to_string_lossy());
        set_reg_sz(hkey, "UninstallString", &format!("\"{}\"", uninst_exe.display()));
        set_reg_dword(hkey, "NoModify", 1);
        set_reg_dword(hkey, "NoRepair", 1);
        unsafe { RegCloseKey(hkey) };
    }
}

fn create_shortcut(lnk_path: &Path, target_exe: &Path, work_dir: &Path) {
    let esc = |p: &Path| p.to_string_lossy().replace('\'', "''");
    let ps = format!(
        "$s=(New-Object -COM WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.WorkingDirectory='{}';$s.IconLocation='{},0';$s.Save()",
        esc(lnk_path), esc(target_exe), esc(work_dir), esc(target_exe)
    );
    let _ = run_hidden(Path::new("powershell.exe"), &["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps]);
}

mod usbip;

fn install_error(hwnd: usize, message: String) {
    if let Ok(mut st) = state().lock() { st.error_text = message; }
    unsafe { PostMessageW(hwnd as HWND, WM_APP_ERROR, 0, 0) };
}

fn do_install(hwnd: usize, target_dir: PathBuf, create_desktop: bool, close_running: bool) {
    if close_running {
        post_progress(hwnd, 5, "正在关闭正在运行的 SISR Studio...");
        let pids = find_processes("sisr studio.exe");
        terminate_pids(&pids);
        std::thread::sleep(std::time::Duration::from_millis(500));
    }

    post_progress(hwnd, 15, "正在解压程序文件到安装目录...");
    if let Err(err) = extract_payload(&target_dir) {
        if let Ok(mut st) = state().lock() {
            st.error_text = err;
        }
        unsafe { PostMessageW(hwnd as HWND, WM_APP_ERROR, 0, 0) };
        return;
    }

    // HidHide driver check & install
    post_progress(hwnd, 55, "正在检查 HidHide 驱动状态...");
    let existing_codes = find_hidhide_product_codes();
    let hidhide_sys = system_dir().join("drivers").join("HidHide.sys").is_file();
    let hidhide_exe = target_dir.join("Drivers").join("HidHide-1.5.230-x64.exe");
    if hidhide_exe.is_file() {
        if !existing_codes.is_empty() || hidhide_sys {
            let ans = unsafe {
                MessageBoxW(
                    hwnd as HWND,
                    wide("检测到系统已安装 HidHide。\n\n点击「是」将删除原有 HidHide 配置数据并重新安装内置版本（1.5.230）；\n点击「否」跳过 HidHide 安装。").as_ptr(),
                    wide("检测到已有 HidHide").as_ptr(),
                    MB_YESNO | MB_ICONWARNING,
                )
            };
            if ans == IDYES {
                post_progress(hwnd, 65, "正在卸载旧版 HidHide 并清理配置数据...");
                for code in existing_codes {
                    run_hidden(Path::new("msiexec.exe"), &["/x", &code, "/qn", "/norestart"]);
                }
                clean_hidhide_data();
                post_progress(hwnd, 78, "正在重新安装内置 HidHide 驱动...");
                run_hidden(&hidhide_exe, &["/exenoui", "/qn", "/norestart"]);
            }
        } else {
            post_progress(hwnd, 75, "正在安装内置 HidHide 驱动...");
            run_hidden(&hidhide_exe, &["/exenoui", "/qn", "/norestart"]);
        }
    }

    // USB/IP driver check & overwrite/skip prompt
    let usbip_exe = target_dir.join("Drivers").join("USBip-0.9.8.1-x64.exe");
    let sys_drivers = system_dir().join("drivers");
    let usbip_uninst = usbip::usbip_uninstaller();
    let usbip_exists = sys_drivers.join("mausbip.sys").is_file()
        || sys_drivers.join("usbip2_ude.sys").is_file()
        || !matches!(&usbip_uninst, Ok(None))
        || hklm_key_exists(r"SYSTEM\CurrentControlSet\Services\usbip2_ude")
        || hklm_key_exists(r"SYSTEM\CurrentControlSet\Services\mausbip");
    if usbip_exe.is_file() {
        let mut do_usbip = true;
        let mut uninstall_first = false;
        if usbip_exists {
            let ans = unsafe {
                MessageBoxW(
                    hwnd as HWND,
                    wide("检测到系统已安装 USB/IP 虚拟总线驱动。\n\n点击「是」将卸载旧版并重新安装内置版本（0.9.8.1）；\n点击「否」跳过安装，直接沿用当前驱动。").as_ptr(),
                    wide("检测到已有 USB/IP").as_ptr(),
                    MB_YESNO | MB_ICONQUESTION,
                )
            };
            do_usbip = ans == IDYES;
            uninstall_first = do_usbip;
        }
        if do_usbip {
            if uninstall_first {
                let old = match usbip_uninst {
                    Ok(Some(path)) => path,
                    Ok(None) => return install_error(hwnd, "未找到匹配的 USBip 卸载程序，请保留现有驱动或通过 Windows 设置卸载。".into()),
                    Err(e) => return install_error(hwnd, e),
                };
                post_progress(hwnd, 84, "正在卸载旧版 USB/IP 驱动...");
                let code = run_hidden(&old, &["/VERYSILENT", "/NORESTART"]);
                if code != 0 {
                    return install_error(hwnd, format!("旧版 USBip 卸载失败（退出码 {code}），已停止重装。"));
                }
            }
            post_progress(hwnd, 88, "正在安装内置 USB/IP 虚拟总线驱动...");
            let code = run_hidden(&usbip_exe, &["/VERYSILENT", "/NORESTART"]);
            if code != 0 {
                return install_error(hwnd, format!("USBip 安装失败（退出码 {code}）。"));
            }
        }
    }

    // Clean extra desktop shortcuts created by driver installers
    if let Some(pub_desk) = special_dir(CSIDL_COMMON_DESKTOPDIRECTORY) {
        for extra in ["HidHide Configuration Client.lnk", "USBip.lnk"] {
            let _ = fs::remove_file(pub_desk.join(extra));
        }
    }

    post_progress(hwnd, 95, "正在创建快捷方式...");
    let exe_path = target_dir.join("SISR Studio.exe");
    if create_desktop
        && let Some(desk) = special_dir(CSIDL_DESKTOPDIRECTORY)
    {
        create_shortcut(&desk.join("SISR Studio.lnk"), &exe_path, &target_dir);
    }
    if let Some(programs) = special_dir(CSIDL_COMMON_PROGRAMS) {
        let start_dir = programs.join("SISR Studio");
        let _ = fs::create_dir_all(&start_dir);
        create_shortcut(&start_dir.join("SISR Studio.lnk"), &exe_path, &target_dir);
        let uninst_exe = target_dir.join("Uninstall.exe");
        if uninst_exe.is_file() {
            create_shortcut(&start_dir.join("卸载 SISR Studio.lnk"), &uninst_exe, &target_dir);
            register_uninstall(&target_dir, &exe_path, &uninst_exe);
        }
    }

    post_progress(hwnd, 100, "安装完成！");
    if let Ok(mut st) = state().lock() {
        st.target_dir = target_dir.to_string_lossy().into_owned();
    }
    unsafe { PostMessageW(hwnd as HWND, WM_APP_DONE, 0, 0) };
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
                create_ctrl(hwnd, 0, "STATIC", "SISR Studio (GIH 屏蔽与映射套件)", 0, 20, 16, 480, 26, 0, font_bold);
                let sub = create_ctrl(
                    hwnd, 0, "STATIC", "所有程序文件、驱动安装包与配置数据均保存在您选择的安装目录下。",
                    0, 20, 48, 480, 20, ID_LBL_SUBTITLE, font_regular,
                );
                create_ctrl(hwnd, 0, "STATIC", "安装目录：", 0, 20, 82, 74, 22, 0, font_regular);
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
            if id == ID_BTN_BROWSE {
                if let Some(dir) = browse_folder(hwnd) {
                    unsafe { SetWindowTextW(GetDlgItem(hwnd, ID_EDIT_DIR as i32), wide(&dir).as_ptr()) };
                }
            } else if id == ID_BTN_INSTALL {
                if state().lock().map(|s| s.busy).unwrap_or(false) {
                    return 0;
                }
                let mut buf = [0u16; 520];
                let n = unsafe { GetWindowTextW(GetDlgItem(hwnd, ID_EDIT_DIR as i32), buf.as_mut_ptr(), buf.len() as i32) };
                let dir_str = OsString::from_wide(&buf[..n.max(0) as usize])
                    .to_string_lossy()
                    .trim()
                    .to_string();
                if dir_str.is_empty() {
                    unsafe {
                        MessageBoxW(hwnd, wide("请选择有效的安装目录。").as_ptr(), wide("提示").as_ptr(), MB_OK | MB_ICONWARNING);
                    }
                    return 0;
                }
                let running = !find_processes("sisr studio.exe").is_empty();
                if running {
                    let ans = unsafe {
                        MessageBoxW(
                            hwnd,
                            wide("检测到 SISR Studio 正在运行。\n\n点击「是」将自动关闭正在运行的 SISR Studio 并继续安装；\n点击「否」取消安装。").as_ptr(),
                            wide("检测到程序正在运行").as_ptr(),
                            MB_YESNO | MB_ICONWARNING,
                        )
                    };
                    if ans != IDYES {
                        return 0;
                    }
                }
                let create_desktop = unsafe { SendMessageW(GetDlgItem(hwnd, ID_CHK_DESKTOP as i32), BM_GETCHECK, 0, 0) } != 0;
                unsafe {
                    EnableWindow(GetDlgItem(hwnd, ID_BTN_INSTALL as i32), 0);
                    EnableWindow(GetDlgItem(hwnd, ID_BTN_BROWSE as i32), 0);
                    EnableWindow(GetDlgItem(hwnd, ID_EDIT_DIR as i32), 0);
                    EnableWindow(GetDlgItem(hwnd, ID_CHK_DESKTOP as i32), 0);
                }
                if let Ok(mut st) = state().lock() {
                    st.busy = true;
                }
                let hwnd_raw = hwnd as usize;
                let target_dir = PathBuf::from(dir_str);
                std::thread::spawn(move || do_install(hwnd_raw, target_dir, create_desktop, running));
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
        WM_APP_DONE => {
            let target = state().lock().unwrap().target_dir.clone();
            let msg_txt = format!("SISR Studio 已成功安装到：\n{target}\n\n请自行重启 Steam 后再启动 SISR Studio。");
            unsafe {
                MessageBoxW(hwnd, wide(&msg_txt).as_ptr(), wide("安装完成").as_ptr(), MB_OK | MB_ICONINFORMATION);
                DestroyWindow(hwnd);
            }
            0
        }
        WM_APP_ERROR => {
            let err = state().lock().unwrap().error_text.clone();
            if let Ok(mut st) = state().lock() {
                st.busy = false;
            }
            let msg_txt = format!("安装过程中发生错误：\n{err}");
            unsafe {
                MessageBoxW(hwnd, wide(&msg_txt).as_ptr(), wide("安装失败").as_ptr(), MB_OK | MB_ICONERROR);
                EnableWindow(GetDlgItem(hwnd, ID_BTN_INSTALL as i32), 1);
                EnableWindow(GetDlgItem(hwnd, ID_BTN_BROWSE as i32), 1);
                EnableWindow(GetDlgItem(hwnd, ID_EDIT_DIR as i32), 1);
                EnableWindow(GetDlgItem(hwnd, ID_CHK_DESKTOP as i32), 1);
            }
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

        let hwnd = CreateWindowExW(
            0, cls.as_ptr(), wide("SISR Studio 安装程序").as_ptr(), style,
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

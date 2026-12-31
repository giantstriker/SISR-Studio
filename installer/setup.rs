#![windows_subsystem = "windows"]
//! Native Rust setup. The worker updates files and drivers. The only window
//! belongs to the installer; adding the installed executable to Steam is manual.

use std::ffi::{OsStr, OsString, c_void};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};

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

const WM_CLOSE: u32 = 0x0010;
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
#[derive(Clone, Copy, Default)]
struct RECT {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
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
    fn GetWindowTextW(hwnd: HWND, buf: *mut u16, max: i32) -> i32;
    fn PostMessageW(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> i32;
    fn RegisterClassExW(wc: *const WNDCLASSEXW) -> u16;
    fn CreateWindowExW(
        ex: u32, cls: *const u16, title: *const u16, style: u32,
        x: i32, y: i32, w: i32, h: i32,
        parent: HWND, menu: HMENU, inst: HINSTANCE, param: *mut c_void,
    ) -> HWND;
    fn DefWindowProcW(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT;
    fn DestroyWindow(hwnd: HWND) -> i32;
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

fn check_path_syntax(path: &Path) -> Result<(), String> {
    use std::path::{Component, Prefix};
    let mut parts = path.components();
    if !matches!(parts.next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)))
        || !matches!(parts.next(), Some(Component::RootDir)) || path.file_name().is_none()
        || parts.any(|c| !matches!(c, Component::Normal(name) if name.to_str().is_some_and(|s|
            !s.ends_with([' ', '.']) && !s.contains([':', '*', '?', '"', '<', '>', '|']))))
    {
        return Err("请选择本机磁盘上的独立安装目录，不能使用盘符根目录或相对路径。".into());
    }
    Ok(())
}

fn check_path(path: &Path) -> Result<(), String> {
    check_path_syntax(path)?;
    for part in path.ancestors() {
        existing(part, true)?;
    }
    Ok(())
}

// The uninstaller deliberately keeps these diagnostics. A pending removal
// of its renamed image must not prevent reinstalling before the next reboot.
fn retained_runtime_file(name: &OsStr) -> bool {
    if ["engine.log", "winusb-errors.log", "winusb-errors.log.1", "cycle.log", "native-panic.log",
        "check.txt", "motion-check.txt", "rumble-check.txt", "stick-check.txt", "switch-check.txt",
        "mapped-live.txt", "mapped-loopback.txt", "probe.txt", "qa-hints.log", "qa-ui-strings.json",
        "qa-ui-metrics.json"]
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

fn recover_existing(target: &Path, stage: &Path, restore: impl FnOnce(&Path) -> Result<i32, String>) -> Result<(), String> {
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
    let code = restore(&stage.join("GIH.Switch.exe"))?;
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
        // Driver installation can take some time. Recheck
        // every file before committing and keep the verified files open.
        let mut verified = Vec::with_capacity(installed.len());
        for &name in &installed {
            verified.push(verified_copy(&stage.join(name), &target.join(name), false)?);
        }
        let _app = verified_copy(&stage.join(APP), &staged.join(APP), true)?;
        if !updating {
            // Old uninstallers retained settings. A normal in-place upgrade
            // must still honor the user's deliberate shielding preference.
            check_path(&target.join("Data"))?;
            shield_reset::reset(target).map_err(|e| format!("无法重置自动屏蔽：{e}"))?;
        }
        move_new(&staged.join(APP), &target.join(APP))?;
        Ok::<bool, String>(reboot)
    })();
    if let Err(reason) = &outcome {
        let mut complete = true;
        for name in installed.into_iter().rev() {
            // A file claimed by another writer during installation must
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

    // Pin the verified archive against replacement until both extractors finish.
    use std::os::windows::fs::OpenOptionsExt;
    let archive = File::options().read(true).share_mode(1).open(&zip)
        .map_err(|e| format!("读取安装包失败：{e}"))?;
    checksum::verify(&archive, option_env!("SISR_SETUP_ZIP_SHA256"))?;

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

fn existing_install_dir() -> Option<PathBuf> {
    let mut key: HKEY = null_mut();
    let sub = wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\SISRStudio");
    if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, sub.as_ptr(), 0, KEY_READ, &mut key) } != 0 {
        return None;
    }
    let path = usbip::reg_string(key, "InstallLocation");
    unsafe { RegCloseKey(key) };
    let dir = PathBuf::from(path?);
    (check_destination(&dir).ok()? && existing(&dir.join("Uninstall.exe"), false).ok()?).then_some(dir)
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
    let version = version();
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

mod checksum;
mod driver_status;
mod driver_support;
mod drivers;
mod flow;
mod payload;
mod shield_reset;
mod session;
mod studio_exit;
mod ui;
mod usbip;

use flow::{Drivers, Installed, Plan, Reporter, Step};

mod version;

fn version() -> &'static str {
    // Setup is compiled directly with rustc. Use the same package as Cargo.
    include_str!("../Cargo.toml")
        .split_once("[package]")
        .and_then(|(_, package)| {
            package.lines().map(str::trim)
                .take_while(|line| !line.starts_with('['))
                .filter_map(|line| line.split_once('='))
                .find(|(key, _)| key.trim() == "version")
                .and_then(|(_, raw)| raw.trim().strip_prefix('"')?.split_once('"'))
                .map(|(value, _)| value)
        })
        .expect("Missing Cargo package version")
}

fn driver_exit(label: &str, code: i32, msi: bool) -> Result<bool, String> {
    match code {
        0 => Ok(false),
        3010 | 1641 if msi => Ok(true),
        n => Err(format!("{label}失败（退出码 {n}）。请在 Windows 中检查驱动，程序文件会尝试回退。")),
    }
}


fn stage_and_update(report: &Reporter, plan: &Plan) -> Result<bool, String> {
    let target = &plan.dir;
    let updating = check_destination(target)?;
    if driver_status::usbip() == driver_status::State::Restart {
        return Err("USB/IP 正等待 Windows 完成驱动卸载。请重启电脑后重新运行安装包。".into());
    }
    let stage = Stage::create()?;
    extract_payload(&stage.0)?;
    report.step(Step::Inspect);
    let close_running = studio_exit::close(report, target)?;
    studio_exit::ensure_idle(target)?;
    if check_destination(target)? != updating {
        return Err("安装目录已变化，请重新检查后重试。".into());
    }
    let mut driver_plan = drivers::Preparation::default();
    if updating || close_running || drivers::has_journal()? || existing(&target.join("Data/gih_state.json"),false)? {
        studio_exit::wait_helpers(report, target)?;
        studio_exit::ensure_idle(target)?;
        driver_plan.recover(report, target, &stage.0)?;
    }
    studio_exit::ensure_idle(target)?;
    studio_exit::ensure_helpers_idle(target)?;
    report.step(Step::Files);
    publish(target, &stage.0, || driver_plan.install(report, &stage.0, target, plan.drivers))
}

fn do_install(report: &Reporter, plan: &Plan) -> Result<Installed, String> {
    let _guard = payload::installation_guard()?;
    let reboot = stage_and_update(report, plan)?;
    report.step(Step::Finish);
    let target_dir = &plan.dir;
    let exe_path = target_dir.join(APP);
    let uninst_exe = target_dir.join("Uninstall.exe");
    let registered = uninst_exe.is_file() && register_uninstall(target_dir, &exe_path, &uninst_exe);
    let desktop = !plan.desktop || special_dir(CSIDL_DESKTOPDIRECTORY).is_some_and(|desk| {
        create_shortcut(&desk.join("SISR Studio.lnk"), &exe_path, target_dir)
    });
    let menu = special_dir(CSIDL_COMMON_PROGRAMS).is_some_and(|programs| {
        let start_dir = programs.join("SISR Studio");
        if fs::create_dir_all(&start_dir).is_err() {
            return false;
        }
        let app = create_shortcut(&start_dir.join("SISR Studio.lnk"), &exe_path, target_dir);
        let remove = create_shortcut(&start_dir.join("卸载 SISR Studio.lnk"), &uninst_exe, target_dir);
        app && remove
    });
    // Do not launch Studio from elevated setup or access any Steam account.
    Ok(Installed { reboot, registration_missing: !registered, shortcuts_missing: !desktop || !menu })
}

fn main() {
    ui::run();
}

#[cfg(test)]
mod installer_tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    struct Fixture {
        root: PathBuf,
        target: PathBuf,
        stage: PathBuf,
    }

    // Opt-in, read-only. Use a clean extracted copy, after the installer
    // exits and before starting a new shielded session. Never execute a file
    // from either the registered location or the supplied reference folder.
    #[test]
    #[ignore = "Set SISR_QA_INSTALLED_STAGE to the verified portable directory and disable shielding first"]
    fn verify_installed_after_restore() {
        let stage = PathBuf::from(std::env::var_os("SISR_QA_INSTALLED_STAGE").expect("portable directory"));
        check_path(&stage).unwrap();
        check_payload(&stage).unwrap();
        let installed = existing_install_dir().expect("registered Studio installation");
        assert!(!stage.canonicalize().unwrap().as_os_str()
            .eq_ignore_ascii_case(installed.canonicalize().unwrap().as_os_str()));
        for name in payload::FILES {
            verified_copy(&stage.join(name), &installed.join(name), false).unwrap();
        }
        let mut key = null_mut();
        let entry = wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\SISRStudio");
        assert_eq!(unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, entry.as_ptr(), 0, KEY_READ, &mut key) }, 0);
        let command = usbip::reg_string(key, "UninstallString");
        let registered_version = usbip::reg_string(key, "DisplayVersion");
        unsafe { RegCloseKey(key) };
        assert_eq!(command, Some(format!("\"{}\"", installed.join("Uninstall.exe").display())));
        assert_eq!(registered_version.as_deref(), Some(version()));
        assert!(!drivers::has_journal().unwrap(), "HidHide recovery or active session");
        assert_eq!(driver_status::hidhide(), driver_status::State::Ready);
        assert_eq!(driver_status::usbip(), driver_status::State::Ready);
        println!("Matched {} installed files, uninstall entry, version, recovery state and both drivers", payload::FILES.len());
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
    fn only_reinstall_disarms_old_shield_preferences() {
        for update in [false, true] {
            let f = Fixture::new(update);
            let data = f.target.join("Data");
            fs::create_dir_all(&data).unwrap();
            let prefs = data.join("settings.json");
            let stamp = data.join("shield-reset.id");
            fs::write(&stamp, "old").unwrap();
            let old = r#"{"ShieldMode":"hidhide","ShieldInstall":"old","Other":45}"#;
            fs::write(&prefs, old).unwrap();
            assert!(publish(&f.target, &f.stage, || Err("driver failure".into())).is_err());
            assert_eq!(fs::read_to_string(&prefs).unwrap(), old);
            assert_eq!(fs::read_to_string(&stamp).unwrap(), "old");
            publish(&f.target, &f.stage, || Ok(false)).unwrap();
            let saved: serde_json::Value = serde_json::from_slice(&fs::read(prefs).unwrap()).unwrap();
            assert_eq!(saved["ShieldMode"], if update { "hidhide" } else { "none" });
            assert_eq!(saved["Other"], 45);
            assert_eq!(fs::read_to_string(stamp).unwrap() == "old", update);
        }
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
            Ok(3)
        });
        assert!(result.is_err());
        f.installed(b"old");
        f.unchanged();
    }

    #[test]
    fn repeated_upgrade_and_retry_preserve_layouts_and_clean_temp_files() {
        let f = Fixture::new(true);
        for i in 0..10 {
            let original = if i == 0 { &b"old"[..] } else { &b"new"[..] };
            let failed = publish(&f.target, &f.stage, || Err("driver unavailable".into()));
            assert!(failed.is_err());
            f.installed(original);
            f.unchanged();
            assert_eq!(publish(&f.target, &f.stage, || Ok(false)),Ok(false));
            f.installed(b"new");
            f.unchanged();
            assert!(!fs::read_dir(&f.target).unwrap().any(|item|
                item.unwrap().file_name().to_string_lossy().starts_with(".SISR-Setup-")));
        }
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
            "cycle.log", "native-panic.log", "SISR-Uninstall-42-1798303020590030500.tmp",
            "mapped-loopback.txt", "switch-check.txt", "probe.txt", "qa-ui-metrics.json"];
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

//! Optional 120-second physical keyboard/mouse blocker when VIIPER KBM emulation is enabled.
//! Combines HidHide kernel-level HID cloaking of physical Keyboard/Mouse devices (excluding
//! virtual VIIPER/USBIP KBM) with LL hook fallback, hard-capped at 120 seconds with guaranteed
//! automatic restoration on expiry or stop().
use std::{
    fs::{File, OpenOptions},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::IO::DeviceIoControl,
    UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, HHOOK, KBDLLHOOKSTRUCT, MSLLHOOKSTRUCT, MSG,
        PM_REMOVE, PeekMessageW, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx,
        WH_KEYBOARD_LL, WH_MOUSE_LL,
    },
};

const LLKHF_INJECTED: u32 = 0x0000_0010;
const LLMHF_INJECTED: u32 = 0x0000_0001;

const HIDHIDE_DEVICE_TYPE: u32 = 32769;
const fn hh_ctl(op: u32) -> u32 {
    (HIDHIDE_DEVICE_TYPE << 16) | (1u32 << 14) | (op << 2)
}
const OP_GET_BLACKLIST: u32 = 2050;
const OP_SET_BLACKLIST: u32 = 2051;
const OP_GET_ACTIVE: u32 = 2052;
const OP_SET_ACTIVE: u32 = 2053;

static ACTIVE: AtomicBool = AtomicBool::new(false);
static REMAINING_SECS: AtomicU64 = AtomicU64::new(0);

unsafe extern "system" fn kb_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && ACTIVE.load(Ordering::Relaxed) {
        let info = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        if (info.flags & LLKHF_INJECTED) == 0 {
            return 1;
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && ACTIVE.load(Ordering::Relaxed) {
        let info = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
        if (info.flags & LLMHF_INJECTED) == 0 {
            return 1;
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

struct HidHideKbmGuard {
    prev_active: bool,
    prev_blacklist: Vec<u8>,
}

impl HidHideKbmGuard {
    fn open_driver() -> Option<File> {
        OpenOptions::new()
            .read(true)
            .share_mode(3)
            .open(r"\\.\HidHide")
            .ok()
    }

    fn apply() -> Option<Self> {
        let kbm_ids = enumerate_physical_kbm_hids();
        if kbm_ids.is_empty() {
            return None;
        }
        let f = Self::open_driver()?;
        let h = f.as_raw_handle();
        let mut prev_active = 0u8;
        let mut got = 0u32;
        unsafe {
            let _ = DeviceIoControl(
                h,
                hh_ctl(OP_GET_ACTIVE),
                std::ptr::null(),
                0,
                (&raw mut prev_active).cast(),
                1,
                &mut got,
                std::ptr::null_mut(),
            );
            let mut needed = 0u32;
            let _ = DeviceIoControl(
                h,
                hh_ctl(OP_GET_BLACKLIST),
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                0,
                &mut needed,
                std::ptr::null_mut(),
            );
            let mut prev_blacklist = vec![0u8; needed as usize];
            if needed > 0 {
                let _ = DeviceIoControl(
                    h,
                    hh_ctl(OP_GET_BLACKLIST),
                    std::ptr::null(),
                    0,
                    prev_blacklist.as_mut_ptr().cast(),
                    needed,
                    &mut got,
                    std::ptr::null_mut(),
                );
            }

            let mut merged = decode_multi_sz(&prev_blacklist);
            for id in kbm_ids {
                if !merged.iter().any(|x| x.eq_ignore_ascii_case(&id)) {
                    merged.push(id);
                }
            }
            let buf = encode_multi_sz(&merged);
            let _ = DeviceIoControl(
                h,
                hh_ctl(OP_SET_BLACKLIST),
                buf.as_ptr().cast(),
                buf.len() as u32,
                std::ptr::null_mut(),
                0,
                &mut got,
                std::ptr::null_mut(),
            );
            let one = 1u8;
            let _ = DeviceIoControl(
                h,
                hh_ctl(OP_SET_ACTIVE),
                (&raw const one).cast(),
                1,
                std::ptr::null_mut(),
                0,
                &mut got,
                std::ptr::null_mut(),
            );
            Some(Self {
                prev_active: prev_active != 0,
                prev_blacklist,
            })
        }
    }
}

impl Drop for HidHideKbmGuard {
    fn drop(&mut self) {
        if let Some(f) = Self::open_driver() {
            let h = f.as_raw_handle();
            let mut got = 0u32;
            unsafe {
                let _ = DeviceIoControl(
                    h,
                    hh_ctl(OP_SET_BLACKLIST),
                    self.prev_blacklist.as_ptr().cast(),
                    self.prev_blacklist.len() as u32,
                    std::ptr::null_mut(),
                    0,
                    &mut got,
                    std::ptr::null_mut(),
                );
                let flag = u8::from(self.prev_active);
                let _ = DeviceIoControl(
                    h,
                    hh_ctl(OP_SET_ACTIVE),
                    (&raw const flag).cast(),
                    1,
                    std::ptr::null_mut(),
                    0,
                    &mut got,
                    std::ptr::null_mut(),
                );
            }
        }
    }
}

fn decode_multi_sz(bytes: &[u8]) -> Vec<String> {
    let u16s: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    u16s.split(|&w| w == 0)
        .filter(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

fn encode_multi_sz(items: &[String]) -> Vec<u8> {
    let mut out = Vec::new();
    for s in items {
        for u in s.encode_utf16() {
            out.extend_from_slice(&u.to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn enumerate_physical_kbm_hids() -> Vec<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            "Get-PnpDevice -PresentOnly -Class Keyboard,Mouse -ErrorAction SilentlyContinue | Where-Object { $_.InstanceId -match '^HID\\\\VID_' -and $_.InstanceId -notmatch 'VIIPER|USBIP' } | Select-Object -ExpandProperty InstanceId",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    match out {
        Ok(o) => String::from_utf8_lossy(&o.stdout)
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect(),
        Err(_) => Vec::new(),
    }
}

pub fn remaining_secs() -> u64 {
    if ACTIVE.load(Ordering::Relaxed) {
        REMAINING_SECS.load(Ordering::Relaxed)
    } else {
        0
    }
}

pub fn stop() {
    ACTIVE.store(false, Ordering::SeqCst);
    REMAINING_SECS.store(0, Ordering::SeqCst);
}

pub fn start_120s() {
    if ACTIVE.swap(true, Ordering::SeqCst) {
        return;
    }
    REMAINING_SECS.store(120, Ordering::SeqCst);
    thread::spawn(|| {
        let _hh_guard = HidHideKbmGuard::apply();
        let deadline = Instant::now() + Duration::from_secs(120);
        let kb: HHOOK = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_proc), std::ptr::null_mut(), 0) };
        let ms: HHOOK = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), std::ptr::null_mut(), 0) };
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        while ACTIVE.load(Ordering::SeqCst) {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            REMAINING_SECS.store(
                deadline.duration_since(now).as_secs().saturating_add(1).min(120),
                Ordering::Relaxed,
            );
            while unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
                unsafe {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            thread::sleep(Duration::from_millis(10));
        }
        ACTIVE.store(false, Ordering::SeqCst);
        REMAINING_SECS.store(0, Ordering::SeqCst);
        unsafe {
            if !kb.is_null() {
                UnhookWindowsHookEx(kb);
            }
            if !ms.is_null() {
                UnhookWindowsHookEx(ms);
            }
        }
        // _hh_guard drops here and automatically restores previous HidHide rules.
    });
}

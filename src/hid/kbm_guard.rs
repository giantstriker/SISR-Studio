//! Optional 120-second physical keyboard/mouse blocker when VIIPER KBM emulation is enabled.
//! Combines HidHide kernel-level HID cloaking of physical Keyboard/Mouse devices (excluding
//! virtual VIIPER/USBIP KBM) with LL hook fallback, a 120-second limit. Restoration is verified on
//! expiry and stop, with a retry if the driver is unavailable.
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
        CallNextHookEx, DispatchMessageW, HHOOK, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, PM_REMOVE,
        PeekMessageW, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL,
        WH_MOUSE_LL,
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

mod recovery;
use recovery::{Driver, Lease, Rules, Window};
use std::sync::{Mutex, MutexGuard};

static WINDOW: Mutex<Window> = Mutex::new(Window::new());
static RECOVERY_PENDING: AtomicBool = AtomicBool::new(false);

fn window() -> MutexGuard<'static, Window> {
    WINDOW.lock().unwrap_or_else(|err| err.into_inner())
}

fn open_driver() -> Option<File> {
    OpenOptions::new()
        .read(true)
        .share_mode(3)
        .open(r"\\.\HidHide")
        .ok()
}

fn control(file: &File, op: u32, src: &[u8], dst: &mut [u8]) -> Option<u32> {
    let mut got = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            hh_ctl(op),
            if src.is_empty() {
                std::ptr::null()
            } else {
                src.as_ptr().cast()
            },
            src.len().try_into().ok()?,
            if dst.is_empty() {
                std::ptr::null_mut()
            } else {
                dst.as_mut_ptr().cast()
            },
            dst.len().try_into().ok()?,
            &mut got,
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(got)
}

impl Driver for File {
    fn read(&self) -> Option<Rules> {
        let mut flag = [0];
        if control(self, OP_GET_ACTIVE, &[], &mut flag)? != 1 || flag[0] > 1 {
            return None;
        }
        let len = control(self, OP_GET_BLACKLIST, &[], &mut [])?;
        if len > 16 * 1024 * 1024 || len % 2 != 0 {
            return None;
        }
        let mut buf = vec![0; len as usize];
        if len != 0 && control(self, OP_GET_BLACKLIST, &[], &mut buf)? != len {
            return None;
        }
        Some(Rules {
            active: flag[0] == 1,
            devices: recovery::decode(&buf)?,
        })
    }

    fn list(&self, items: &[String]) -> bool {
        let encoded = if items.is_empty() {
            Vec::new()
        } else {
            encode_multi_sz(items)
        };
        control(self, OP_SET_BLACKLIST, &encoded, &mut []).is_some()
    }

    fn active(&self, enabled: bool) -> bool {
        control(self, OP_SET_ACTIVE, &[u8::from(enabled)], &mut []).is_some()
    }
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

pub fn recovery_pending() -> bool {
    RECOVERY_PENDING.load(Ordering::Acquire)
}

pub fn stop() -> Result<(), String> {
    // Do not wait for device enumeration. A worker that returns after this
    // point must check its generation before it can change any rules.
    finish(None)
}

fn finish(expected: Option<u64>) -> Result<(), String> {
    let mut state = window();
    if !state.cancel(expected) {
        return Ok(());
    }
    ACTIVE.store(false, Ordering::SeqCst);
    REMAINING_SECS.store(0, Ordering::SeqCst);
    let restored = state.restore(|lease| open_driver().is_some_and(|f| lease.restore(&f)));
    RECOVERY_PENDING.store(!restored, Ordering::Release);
    if restored {
        Ok(())
    } else {
        Err("键鼠的临时 HidHide 规则恢复未确认，请关闭临时屏蔽或重试退出。".into())
    }
}

struct OnExit(u64);
impl Drop for OnExit {
    fn drop(&mut self) {
        let _ = finish(Some(self.0));
    }
}

pub fn start_120s() -> Result<(), String> {
    // A low-level hook cannot tell real USB devices from non-injected
    // virtual USB controllers. Never take input away without a working path.
    if !crate::engine::USB_KBM_CAPABLE {
        return Err("当前引擎未提供可独立接管的虚拟键鼠，未屏蔽实体键鼠".into());
    }
    if recovery_pending() {
        stop()?;
    }
    let token = {
        let mut state = window();
        if ACTIVE.load(Ordering::SeqCst) {
            return Ok(());
        }
        let id = state
            .start(Instant::now())
            .ok_or("上次键鼠屏蔽尚未恢复，请先重试取消")?;
        ACTIVE.store(true, Ordering::SeqCst);
        REMAINING_SECS.store(120, Ordering::SeqCst);
        id
    };
    let worker = thread::Builder::new()
        .name("keyboard-session".into())
        .spawn(move || {
            let _cleanup = OnExit(token);
            let ids = enumerate_physical_kbm_hids();
            {
                let mut state = window();
                if state.remaining(token, Instant::now()).is_none() {
                    return;
                }
                if !ids.is_empty()
                    && let Some(file) = open_driver()
                    && !Lease::begin(&file, ids, &mut state.lease)
                {
                    return;
                }
                if state.remaining(token, Instant::now()).is_none() {
                    return;
                }
            }
            let kb: HHOOK = unsafe {
                SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_proc), std::ptr::null_mut(), 0)
            };
            let ms: HHOOK = unsafe {
                SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), std::ptr::null_mut(), 0)
            };
            let mut msg: MSG = unsafe { std::mem::zeroed() };
            while ACTIVE.load(Ordering::SeqCst) {
                {
                    let state = window();
                    let Some(left) = state.remaining(token, Instant::now()) else {
                        break;
                    };
                    REMAINING_SECS
                        .store(left.as_secs().saturating_add(1).min(120), Ordering::Relaxed);
                }
                while unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) } != 0
                {
                    unsafe {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
                thread::sleep(Duration::from_millis(10));
            }
            unsafe {
                if !kb.is_null() {
                    UnhookWindowsHookEx(kb);
                }
                if !ms.is_null() {
                    UnhookWindowsHookEx(ms);
                }
            }
        });
    if let Err(error) = worker {
        finish(Some(token))?;
        return Err(format!("无法启动临时键鼠设置 · {error}"));
    }
    Ok(())
}

//! Only the title-bar X uses the tray preference. WM_CLOSE remains a real
//! shutdown request for installers, explicit Exit and Steam restart.
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::ComponentHandle;
use std::{
    ptr::null_mut,
    sync::atomic::{AtomicBool, Ordering},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    UI::{Shell::*, WindowsAndMessaging::*},
};

const ID: usize = 0x5354;
const EVENT: u32 = WM_APP + 0x451;
static ENABLED: AtomicBool = AtomicBool::new(false);
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}
pub fn set(value: bool) {
    ENABLED.store(value, Ordering::Relaxed);
}

fn icon(hwnd: HWND, add: bool) -> bool {
    let mut data = NOTIFYICONDATAW::default();
    data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = ID as u32;
    unsafe {
        if !add {
            return Shell_NotifyIconW(NIM_DELETE, &data) != 0;
        }
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = EVENT;
        data.hIcon = SendMessageW(hwnd, WM_GETICON, ICON_SMALL as usize, 0) as _;
        if data.hIcon.is_null() {
            data.hIcon = GetClassLongPtrW(hwnd, GCLP_HICON) as _;
        }
        if data.hIcon.is_null() {
            data.hIcon = LoadIconW(null_mut(), IDI_APPLICATION);
        }
        for (dest, src) in data.szTip.iter_mut().zip("SISR Studio".encode_utf16()) {
            *dest = src;
        }
        Shell_NotifyIconW(NIM_ADD, &data) != 0
    }
}

pub fn hide(u: &crate::Studio) -> bool {
    let handle = u.window().window_handle();
    let Some(RawWindowHandle::Win32(raw)) = handle.window_handle().ok().map(|h| h.as_raw()) else {
        return false;
    };
    let hwnd = raw.hwnd.get() as HWND;
    unsafe {
        let restart = RegisterWindowMessageW(
            "TaskbarCreated\0"
                .encode_utf16()
                .collect::<Vec<_>>()
                .as_ptr(),
        );
        if restart == 0 || SetWindowSubclass(hwnd, Some(messages), ID, restart as usize) == 0 {
            return false;
        }
        if !icon(hwnd, true) {
            RemoveWindowSubclass(hwnd, Some(messages), ID);
            return false;
        }
        // Keep Slint's event loop and all controller leases alive.
        ShowWindow(hwnd, SW_HIDE);
    }
    true
}

unsafe extern "system" fn messages(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    restart: usize,
) -> LRESULT {
    unsafe {
        if msg == WM_NCDESTROY || (msg == WM_SHOWWINDOW && wp != 0) {
            icon(hwnd, false);
            RemoveWindowSubclass(hwnd, Some(messages), ID);
        } else if msg == restart as u32 {
            if !icon(hwnd, true) {
                ShowWindow(hwnd, SW_SHOW);
            }
            return 0;
        } else if msg == EVENT && wp == ID {
            let exit = match lp as u32 {
                WM_LBUTTONUP => false,
                WM_RBUTTONUP => {
                    let menu = CreatePopupMenu();
                    if menu.is_null() {
                        return 0;
                    }
                    AppendMenuW(
                        menu,
                        MF_STRING,
                        1,
                        crate::i18n::wide("打开 Studio").as_ptr(),
                    );
                    AppendMenuW(menu, MF_STRING, 2, crate::i18n::wide("退出").as_ptr());
                    let mut p = POINT::default();
                    GetCursorPos(&mut p);
                    SetForegroundWindow(hwnd);
                    let choice = TrackPopupMenu(
                        menu,
                        TPM_RETURNCMD | TPM_RIGHTBUTTON,
                        p.x,
                        p.y,
                        0,
                        hwnd,
                        null_mut(),
                    );
                    DestroyMenu(menu);
                    PostMessageW(hwnd, WM_NULL, 0, 0);
                    if choice == 0 {
                        return 0;
                    }
                    choice == 2
                }
                _ => return 0,
            };
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
            if exit {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
            return 0;
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}

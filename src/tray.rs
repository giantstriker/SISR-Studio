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

// Draw a white underlay from the alpha mask at 4x the typical tray size.
// Keep the executable and the taskbar icon unchanged.
fn outlined_png() -> Option<Vec<u8>> {
    const N: usize = 64;
    let ico = include_bytes!("../assets/app.ico");
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let entry = ico
        .get(6..6 + count * 16)?
        .chunks_exact(16)
        .find(|e| e[0] == N as u8 && e[1] == N as u8)?;
    let start = u32::from_le_bytes(entry[12..16].try_into().ok()?) as usize;
    let len = u32::from_le_bytes(entry[8..12].try_into().ok()?) as usize;
    let mut decoder = png::Decoder::new(std::io::Cursor::new(ico.get(start..start + len)?))
        .read_info()
        .ok()?;
    let mut src = vec![0; N * N * 4];
    let info = decoder.next_frame(&mut src).ok()?;
    if info.color_type != png::ColorType::Rgba || info.buffer_size() != src.len() {
        return None;
    }
    let mut pixels = src.clone();
    for y in 0..N {
        for x in 0..N {
            let i = 4 * (y * N + x);
            let a = src[i + 3] as u32;
            if a == 255 {
                continue;
            }
            let mut mask = 0;
            for v in y.saturating_sub(3)..=(y + 3).min(N - 1) {
                for u in x.saturating_sub(3)..=(x + 3).min(N - 1) {
                    if u.abs_diff(x).pow(2) + v.abs_diff(y).pow(2) <= 10 {
                        mask = mask.max(src[4 * (v * N + u) + 3] as u32);
                    }
                }
            }
            let white = (mask * (255 - a) + 127) / 255;
            if white == 0 {
                continue;
            }
            for c in i..i + 3 {
                pixels[c] = ((src[c] as u32 * a + 255 * white) / (a + white)) as u8;
            }
            pixels[i + 3] = (a + white) as u8;
        }
    }
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, N as u32, N as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .ok()?
        .write_image_data(&pixels)
        .ok()?;
    Some(bytes)
}

#[test]
fn tray_outline_retains_color_and_transparency() {
    let mut reader = png::Decoder::new(std::io::Cursor::new(outlined_png().unwrap()))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; 64 * 64 * 4];
    reader.next_frame(&mut pixels).unwrap();
    assert!(pixels.chunks_exact(4).any(|p| p == [255, 255, 255, 255]));
    assert!(pixels.chunks_exact(4).any(|p| p[3] == 0));
    assert!(pixels.chunks_exact(4).any(|p| p[3] == 255 && p[0] != p[2]));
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
        let owned = outlined_png().map_or(null_mut(), |bytes| {
            CreateIconFromResourceEx(bytes.as_ptr(), bytes.len() as u32, 1, 0x30000, 0, 0, 0)
        });
        data.hIcon = owned;
        if data.hIcon.is_null() {
            data.hIcon = SendMessageW(hwnd, WM_GETICON, ICON_SMALL as usize, 0) as _;
        }
        if data.hIcon.is_null() {
            data.hIcon = GetClassLongPtrW(hwnd, GCLP_HICON) as _;
        }
        if data.hIcon.is_null() {
            data.hIcon = LoadIconW(null_mut(), IDI_APPLICATION);
        }
        for (dest, src) in data.szTip.iter_mut().zip("SISR Studio".encode_utf16()) {
            *dest = src;
        }
        let added = Shell_NotifyIconW(NIM_ADD, &data) != 0;
        if !owned.is_null() {
            DestroyIcon(owned);
        }
        added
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

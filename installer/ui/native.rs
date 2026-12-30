use super::*;

#[link(name = "user32")]
unsafe extern "system" {
    pub(super) fn ShowScrollBar(hwnd: HWND, bar: i32, show: i32) -> i32;
    pub(super) fn ShowWindow(hwnd: HWND, cmd: i32) -> i32;
    pub(super) fn MoveWindow(hwnd: HWND, x: i32, y: i32, width: i32, height: i32, repaint: i32) -> i32;
    pub(super) fn SetFocus(hwnd: HWND) -> HWND;
    pub(super) fn UpdateWindow(hwnd: HWND) -> i32;
    pub(super) fn GetMessageW(msg: *mut MSG, hwnd: HWND, min: u32, max: u32) -> i32;
    pub(super) fn TranslateMessage(msg: *const MSG) -> i32;
    pub(super) fn DispatchMessageW(msg: *const MSG) -> LRESULT;
    pub(super) fn PostQuitMessage(code: i32);
    pub(super) fn SendMessageW(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT;
    pub(super) fn SetWindowTextW(hwnd: HWND, text: *const u16) -> i32;
    pub(super) fn EnableWindow(hwnd: HWND, enable: i32) -> i32;
    pub(super) fn GetDlgItem(hwnd: HWND, id: i32) -> HWND;
    pub(super) fn LoadCursorW(inst: HINSTANCE, name: *const u16) -> HCURSOR;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    pub(super) fn CreateFontW(
        h: i32,
        w: i32,
        esc: i32,
        ori: i32,
        weight: i32,
        italic: u32,
        under: u32,
        strike: u32,
        charset: u32,
        out_prec: u32,
        clip_prec: u32,
        quality: u32,
        pitch: u32,
        face: *const u16,
    ) -> HFONT;
    pub(super) fn SetBkMode(hdc: HDC, mode: i32) -> i32;
    pub(super) fn SetTextColor(hdc: HDC, color: u32) -> u32;
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub(super) struct Point {
    pub x: i32,
    pub y: i32,
}
#[repr(C)]
pub(super) struct Paint {
    dc: HDC,
    erase: i32,
    rect: RECT,
    restore: i32,
    inc_update: i32,
    reserved: [u8; 32],
}
#[repr(C)]
pub(super) struct Draw {
    pub kind: u32,
    pub id: u32,
    pub item: u32,
    pub action: u32,
    pub state: u32,
    pub window: HWND,
    pub dc: HDC,
    pub rect: RECT,
    pub data: usize,
}
#[repr(C)]
pub(super) struct Track {
    pub size: u32,
    pub flags: u32,
    pub hwnd: HWND,
    pub time: u32,
}
#[repr(C)]
pub(super) struct Monitor {
    pub size: u32,
    pub bounds: RECT,
    pub work: RECT,
    pub flags: u32,
}
pub(super) type Subclass = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM, usize, usize) -> LRESULT;
#[link(name = "comctl32")]
unsafe extern "system" {
    pub(super) fn SetWindowSubclass(h: HWND, callback: Subclass, id: usize, data: usize) -> i32;
    pub(super) fn DefSubclassProc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT;
}
#[link(name = "user32")]
unsafe extern "system" {
    pub(super) fn GetDpiForSystem() -> u32;
    pub(super) fn MonitorFromPoint(p: Point, flags: u32) -> HANDLE;
    pub(super) fn GetMonitorInfoW(h: HANDLE, m: *mut Monitor) -> i32;
    pub(super) fn BeginPaint(hwnd: HWND, ps: *mut Paint) -> HDC;
    pub(super) fn EndPaint(hwnd: HWND, ps: *const Paint) -> i32;
    pub(super) fn GetClientRect(hwnd: HWND, rect: *mut RECT) -> i32;
    pub(super) fn FillRect(dc: HDC, rect: *const RECT, brush: HBRUSH) -> i32;
    pub(super) fn DrawTextW(dc: HDC, text: *const u16, len: i32, rect: *mut RECT, format: u32) -> i32;
    pub(super) fn InvalidateRect(hwnd: HWND, rect: *const RECT, erase: i32) -> i32;
    pub(super) fn GetFocus() -> HWND;
    pub(super) fn GetKeyState(key: i32) -> i16;
    pub(super) fn GetDlgCtrlID(hwnd: HWND) -> i32;
    pub(super) fn ScreenToClient(h: HWND, p: *mut Point) -> i32;
    pub(super) fn LoadImageW(
        h: HINSTANCE,
        name: *const u16,
        kind: u32,
        w: i32,
        height: i32,
        flags: u32,
    ) -> HANDLE;
    pub(super) fn DrawIconEx(
        dc: HDC,
        x: i32,
        y: i32,
        i: HICON,
        w: i32,
        h: i32,
        frame: u32,
        b: HBRUSH,
        flags: u32,
    ) -> i32;
    pub(super) fn TrackMouseEvent(t: *mut Track) -> i32;
    pub(super) fn SetCursor(c: HCURSOR) -> HCURSOR;
    pub(super) fn OpenClipboard(hwnd: HWND) -> i32;
    pub(super) fn CloseClipboard() -> i32;
    pub(super) fn EmptyClipboard() -> i32;
    pub(super) fn SetClipboardData(format: u32, memory: HANDLE) -> HANDLE;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    pub(super) fn GetStockObject(id: i32) -> HANDLE;
    pub(super) fn SetDCBrushColor(dc: HDC, color: u32) -> u32;
    pub(super) fn SetBkColor(dc: HDC, color: u32) -> u32;
    pub(super) fn CreatePen(style: i32, w: i32, color: u32) -> HANDLE;
    pub(super) fn SelectObject(dc: HDC, obj: HANDLE) -> HANDLE;
    pub(super) fn DeleteObject(obj: HANDLE) -> i32;
    pub(super) fn MoveToEx(dc: HDC, x: i32, y: i32, old: *mut Point) -> i32;
    pub(super) fn LineTo(dc: HDC, x: i32, y: i32) -> i32;
    pub(super) fn PolyBezier(dc: HDC, points: *const Point, n: u32) -> i32;
    pub(super) fn RoundRect(dc: HDC, x: i32, y: i32, r: i32, b: i32, r1: i32, r2: i32) -> i32;
    pub(super) fn Ellipse(dc: HDC, x: i32, y: i32, r: i32, b: i32) -> i32;
    pub(super) fn CreateCompatibleDC(dc: HDC) -> HDC;
    pub(super) fn DeleteDC(dc: HDC) -> i32;
    pub(super) fn CreateCompatibleBitmap(dc: HDC, w: i32, h: i32) -> HANDLE;
    pub(super) fn SetStretchBltMode(hdc: HDC, mode: i32) -> i32;
    pub(super) fn SetBrushOrgEx(hdc: HDC, x: i32, y: i32, old: *mut Point) -> i32;
    pub(super) fn StretchBlt(
        dst: HDC,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        src: HDC,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
        rop: u32,
    ) -> i32;
    pub(super) fn BitBlt(
        dc: HDC,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        src: HDC,
        sx: i32,
        sy: i32,
        rop: u32,
    ) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    pub(super) fn GetLogicalDrives() -> u32;
    pub(super) fn GetDriveTypeW(root: *const u16) -> u32;
    pub(super) fn SetErrorMode(mode: u32) -> u32;
    fn GlobalAlloc(flags: u32, bytes: usize) -> HANDLE;
    fn GlobalLock(block: HANDLE) -> *mut c_void;
    fn GlobalUnlock(block: HANDLE) -> i32;
    fn GlobalFree(block: HANDLE) -> HANDLE;
}

pub(super) fn item(window: HWND, id: i32) -> HWND {
    unsafe { GetDlgItem(window, id) }
}

pub(super) fn set_text(h: HWND, text: &str) {
    unsafe {
        SetWindowTextW(h, wide(text).as_ptr());
    }
}

pub(super) fn text(h: HWND) -> String {
    let mut buf = [0u16; 1024];
    let n = unsafe { GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub(super) fn invalidate(h: HWND) {
    if !h.is_null() {
        unsafe {
            InvalidateRect(h, null(), 0);
        }
    }
}

// Only called from an explicit copy action. On failure the read-only
// field stays selectable, even while another process owns the clipboard.
pub(super) fn copy(hwnd: HWND, value: &str) -> bool {
    if hwnd.is_null() || value.is_empty() || value.contains('\0') {
        return false;
    }
    let words = wide(value);
    unsafe {
        let block = GlobalAlloc(2, words.len() * 2);
        if block.is_null() {
            return false;
        }
        let buffer = GlobalLock(block).cast::<u16>();
        if buffer.is_null() {
            GlobalFree(block);
            return false;
        }
        std::ptr::copy_nonoverlapping(words.as_ptr(), buffer, words.len());
        GlobalUnlock(block);
        if OpenClipboard(hwnd) == 0 {
            GlobalFree(block);
            return false;
        }
        let ok = EmptyClipboard() != 0 && !SetClipboardData(13, block).is_null();
        CloseClipboard();
        if !ok {
            GlobalFree(block);
        }
        ok
    }
}

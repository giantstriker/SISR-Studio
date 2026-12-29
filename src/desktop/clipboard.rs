//! Explicit copy actions only. Never inspect or poll the user's clipboard.
use windows_sys::Win32::{
    Foundation::GlobalFree,
    System::{
        DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
    },
};

pub(super) fn copy(text: &str) -> Result<(), String> {
    if text.is_empty() || text.contains('\0') {
        return Err("暂无可复制的内容".into());
    }
    let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
    const CF_UNICODETEXT: u32 = 13;
    let err = "未能复制，请稍后重试";
    // SAFETY: Allocate a movable block of exactly the UTF-16 buffer size.
    // Only a successful SetClipboardData transfers ownership to Windows.
    unsafe {
        let hwnd = super::GetActiveWindow();
        if hwnd.is_null() {
            return Err(err.into());
        }
        let block = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(units.as_slice()));
        if block.is_null() {
            return Err(err.into());
        }
        let dst = GlobalLock(block).cast::<u16>();
        if dst.is_null() {
            GlobalFree(block);
            return Err(err.into());
        }
        std::ptr::copy_nonoverlapping(units.as_ptr(), dst, units.len());
        GlobalUnlock(block);
        if OpenClipboard(hwnd) == 0 {
            GlobalFree(block);
            return Err(err.into());
        }
        let ok = EmptyClipboard() != 0 && !SetClipboardData(CF_UNICODETEXT, block).is_null();
        CloseClipboard();
        if !ok {
            GlobalFree(block);
            return Err(err.into());
        }
    }
    Ok(())
}

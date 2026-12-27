//! UI-thread-only click-through reference. No input hooks or profile writes.
use super::region_pixels;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, SIZE},
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::*,
};

#[derive(Default)]
pub(super) struct Guide {
    pub enabled: bool,
    pub values: Option<[i32; 5]>,
    window: Option<Window>,
    last: Option<([i32; 5], i32, i32)>,
}

struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}
impl Guide {
    pub fn refresh(&mut self, u: &super::Studio) {
        use slint::ComponentHandle;
        if !self.enabled || u.window().is_minimized() || !u.window().is_visible() {
            self.hide();
        } else if let Some(values) = self.values
            && let Err(msg) = self.update(values)
        {
            self.hide();
            self.enabled = false;
            super::notify(u, -1, msg);
        }
    }
    pub fn hide(&mut self) {
        self.window = None;
        self.last = None;
    }
    pub fn update(&mut self, values: [i32; 5]) -> Result<(), String> {
        let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        if self.last == Some((values, w, h)) {
            return Ok(());
        }
        if w < 2 || h < 2 || i64::from(w) * i64::from(h) > 40_000_000 {
            return Err("当前屏幕尺寸不支持校正预览".into());
        }
        let [x, y, scale, sx, sy] = values;
        let pixels = region_pixels::render(w as usize, h as usize, x, y, scale, sx, sy);
        let window = match &self.window {
            Some(win) => win,
            None => self.window.insert(Window::create()?),
        };
        window.paint(w, h, &pixels)?;
        unsafe {
            ShowWindow(window.0, SW_SHOWNOACTIVATE);
        }
        self.last = Some((values, w, h));
        Ok(())
    }
}
impl Window {
    fn create() -> Result<Self, String> {
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOOLWINDOW
                    | WS_EX_LAYERED
                    | WS_EX_TOPMOST,
                windows_sys::w!("STATIC"),
                crate::i18n::wide("SISR Studio · 鼠标区域校正").as_ptr(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        };
        if hwnd.is_null() {
            return Err("无法创建校正预览窗口".into());
        }
        Ok(Self(hwnd))
    }
    fn paint(&self, w: i32, h: i32, pixels: &[u32]) -> Result<(), String> {
        assert_eq!(pixels.len(), w as usize * h as usize);
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        let mut data = null_mut();
        let origin = POINT { x: 0, y: 0 };
        let size = SIZE { cx: w, cy: h };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // The bitmap remains selected only during presentation. Windows copies the pixels.
        let ok = unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return Err("无法创建校正画布".into());
            }
            let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut data, null_mut(), 0);
            let mut success = false;
            if !bmp.is_null() {
                if !data.is_null() {
                    std::ptr::copy_nonoverlapping(
                        pixels.as_ptr(),
                        data.cast::<u32>(),
                        pixels.len(),
                    );
                    let old = SelectObject(dc, bmp);
                    if !old.is_null() {
                        success = UpdateLayeredWindow(
                            self.0,
                            null_mut(),
                            &origin,
                            &size,
                            dc,
                            &origin,
                            0,
                            &blend,
                            ULW_ALPHA,
                        ) != 0;
                        SelectObject(dc, old);
                    }
                }
                DeleteObject(bmp);
            }
            DeleteDC(dc);
            success
        };
        if ok {
            Ok(())
        } else {
            Err("无法显示鼠标区域校正线".into())
        }
    }
}
#[test]
fn hidden_layer_renders_without_focus() {
    unsafe {
        let focus = super::GetActiveWindow();
        let win = Window::create().unwrap();
        let styles = GetWindowLongW(win.0, GWL_EXSTYLE) as u32;
        for mask in [
            WS_EX_NOACTIVATE,
            WS_EX_TRANSPARENT,
            WS_EX_TOOLWINDOW,
            WS_EX_LAYERED,
        ] {
            assert_ne!(styles & mask, 0);
        }
        let pixels = region_pixels::render(320, 180, 45, 70, 55, 150, 50);
        win.paint(320, 180, &pixels).unwrap();
        assert_eq!(super::GetActiveWindow(), focus);
        let handle = win.0;
        drop(win);
        assert_eq!(IsWindow(handle), 0);
    }
}

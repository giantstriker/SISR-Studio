use super::{Menu, Shape};
use std::{f32::consts::TAU, ptr::null_mut};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

#[derive(Default)]
pub(super) struct Popup {
    hwnd: HWND,
    bitmap: HBITMAP,
}
impl Drop for Popup {
    fn drop(&mut self) {
        unsafe {
            if !self.hwnd.is_null() {
                DestroyWindow(self.hwnd);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
        }
    }
}
const BG: u32 = 0x271b11;
const CELL: u32 = 0x50321f;
const BLUE: u32 = 0xbf7207;
const WHITE: u32 = 0xfffaf1;
const CYAN: u32 = 0xffd57a;
fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
fn fill(dc: HDC, r: RECT, color: u32) {
    unsafe {
        SetDCBrushColor(dc, color);
        FillRect(dc, &r, GetStockObject(DC_BRUSH));
    }
}
fn label(dc: HDC, mut r: RECT, s: &str, color: u32) {
    unsafe {
        let mut t: Vec<_> = s.encode_utf16().collect();
        SetTextColor(dc, color);
        DrawTextW(
            dc,
            t.as_mut_ptr(),
            t.len() as i32,
            &mut r,
            DT_SINGLELINE | DT_CENTER | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
    }
}
fn paint(dc: HDC, m: &Menu, slot: usize, w: i32, h: i32) {
    let g = m.geometry;
    fill(dc, rect(0, 0, w, h), 0);
    unsafe {
        SetBkMode(dc, TRANSPARENT as i32);
        SelectObject(dc, GetStockObject(NULL_PEN));
        SelectObject(dc, GetStockObject(DC_BRUSH));
    }
    let font = unsafe {
        CreateFontW(
            -18,
            0,
            0,
            0,
            600,
            0,
            0,
            0,
            1,
            0,
            0,
            4,
            0,
            windows_sys::w!("Microsoft YaHei UI"),
        )
    };
    let old = unsafe { SelectObject(dc, font) };
    let cols = g.cols();
    let rows = g.n.div_ceil(cols);
    let caption = if g.shape == Shape::Bar && !m.source.ends_with("trackpad") {
        format!("↓ 收起   ← → 选择   ↑ 执行    ·    {}", m.labels[slot])
    } else {
        format!("{}    /    {}", m.title, m.labels[slot])
    };
    fill(dc, rect(0, 0, w, 36), BG);
    label(dc, rect(10, 0, w - 20, 36), &caption, CYAN);
    for (i, text) in m.labels.iter().enumerate() {
        let color = if slot == i { BLUE } else { CELL };
        let r = if g.shape == Shape::Ring {
            let cx = w / 2;
            let cy = 40 + cx;
            let a = TAU * i as f32 / g.n as f32;
            let point = |theta: f32, r: f32| POINT {
                x: cx + (r * theta.sin()).round() as i32,
                y: cy - (r * theta.cos()).round() as i32,
            };
            unsafe {
                SetDCBrushColor(dc, color);
            }
            if i == g.n {
                unsafe {
                    Ellipse(dc, cx - 42, cy - 42, cx + 42, cy + 42);
                }
                rect(cx - 38, cy - 15, 76, 30)
            } else {
                let arc = |j: i32| a + (j as f32 / 64. - 0.5) * (TAU / g.n as f32 - 0.022);
                let pts: Vec<_> = (0..=64)
                    .map(|j| point(arc(j), cx as f32 - 1.))
                    .chain((0..=64).rev().map(|j| point(arc(j), 46.)))
                    .collect();
                unsafe {
                    Polygon(dc, pts.as_ptr(), pts.len() as i32);
                }
                let p = point(a, cx as f32 * 0.69);
                let size = (790 / g.n as i32).min(99);
                rect(p.x - size / 2, p.y - 14, size, 28)
            }
        } else {
            let row = i / cols;
            let col = i % cols;
            let count = cols.min(g.n - row * cols);
            let left = (col * w as usize / count) as i32;
            let right = ((col + 1) * w as usize / count) as i32;
            let top = 40 + row as i32 * (h - 40) / rows as i32;
            let r = rect(
                left + 1,
                top + 1,
                right - left - 2,
                (h - 40) / rows as i32 - 2,
            );
            fill(dc, r, color);
            r
        };
        let name = if text == "—" {
            format!("{} · —", i + 1)
        } else {
            text.clone()
        };
        label(dc, r, &name, WHITE);
    }
    unsafe {
        SelectObject(dc, old);
        DeleteObject(font);
    }
}
impl Popup {
    pub(super) fn hide(&self) {
        if !self.hwnd.is_null() {
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }
    pub(super) fn show(&mut self, m: &Menu, slot: usize) -> bool {
        // A top-level, non-activating STATIC owns no keyboard focus. Give it a
        // complete bitmap only when the selected cell changes.
        unsafe {
            let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return false;
            }
            let r = info.rcWork;
            let (w, h) = match m.geometry.shape {
                Shape::Ring => (384, 424),
                Shape::Grid => (360, 340),
                Shape::Bar => (
                    (m.geometry.n as i32 * 90).clamp(320, (r.right - r.left - 24).clamp(320, 1100)),
                    112,
                ),
            };
            if self.hwnd.is_null() {
                self.hwnd = CreateWindowExW(
                    WS_EX_TOPMOST
                        | WS_EX_NOACTIVATE
                        | WS_EX_TOOLWINDOW
                        | WS_EX_TRANSPARENT
                        | WS_EX_LAYERED,
                    windows_sys::w!("STATIC"),
                    windows_sys::w!("SISR Menu HUD"),
                    WS_POPUP | 0xe,
                    0,
                    0,
                    w,
                    h,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                );
                if self.hwnd.is_null() {
                    return false;
                }
            }
            let screen = GetDC(null_mut());
            if screen.is_null() {
                return false;
            }
            let dc = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, w, h);
            ReleaseDC(null_mut(), screen);
            if dc.is_null() || bitmap.is_null() {
                DeleteDC(dc);
                DeleteObject(bitmap);
                return false;
            }
            let old = SelectObject(dc, bitmap);
            paint(dc, m, slot, w, h);
            SelectObject(dc, old);
            DeleteDC(dc);
            SendMessageW(
                self.hwnd,
                STM_SETIMAGE,
                IMAGE_BITMAP as usize,
                bitmap as isize,
            );
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            self.bitmap = bitmap;
            SetLayeredWindowAttributes(self.hwnd, 0, m.opacity, LWA_COLORKEY | LWA_ALPHA);
            let x = r.left + (r.right - r.left - w) / 2;
            let y = if m.geometry.shape == Shape::Bar {
                r.bottom - h - 72
            } else {
                r.top + (r.bottom - r.top - h) / 2
            };
            SetWindowTextW(
                self.hwnd,
                format!(
                    "SISR Menu HUD · {} · {} · {}\0",
                    m.title,
                    slot + 1,
                    m.labels[slot]
                )
                .encode_utf16()
                .collect::<Vec<_>>()
                .as_ptr(),
            );
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            ) != 0
        }
    }
}

//! The default Studio palette, in RGB. Layout uses 96-DPI coordinates.
use super::{native::*, *};

pub(super) const BG: u32 = 0x0e141b;
pub(super) const BAR: u32 = 0x171a21;
pub(super) const ROW: u32 = 0x232832;
pub(super) const SURF: u32 = 0x1e232b;
pub(super) const EDGE: u32 = 0x2a2f38;
pub(super) const BLUE: u32 = 0x1a9fff;
pub(super) const CYAN: u32 = 0x66c0f4;
pub(super) const INK: u32 = 0xe5e9ef;
pub(super) const DIM: u32 = 0x9ca9b6;
pub(super) const KEY: u32 = 0x3d4450;
pub(super) const MUTED: u32 = 0x75818e;
pub(super) const INPUT: u32 = 0x12151b;
pub(super) const WHITE: u32 = 0xffffff;
pub(super) const GREEN: u32 = 0xa4d865;
pub(super) const AMBER: u32 = 0xffc260;
pub(super) const RED: u32 = 0xff998b;

pub(super) fn rgb(color: u32) -> u32 {
    (color & 0xff) << 16 | color & 0xff00 | (color >> 16) & 0xff
}
pub(super) fn px(n: i32, dpi: i32) -> i32 {
    (n * dpi + 48) / 96
}
pub(super) fn rect(x: i32, y: i32, w: i32, h: i32, dpi: i32) -> RECT {
    RECT {
        left: px(x, dpi),
        top: px(y, dpi),
        right: px(x + w, dpi),
        bottom: px(y + h, dpi),
    }
}

pub(super) fn font(size: i32, bold: bool, dpi: i32) -> HFONT {
    unsafe {
        CreateFontW(
            -px(size, dpi),
            0,
            0,
            0,
            if bold { 700 } else { 400 },
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            wide("Microsoft YaHei UI").as_ptr(),
        )
    }
}

pub(super) fn brush(dc: HDC, c: u32) -> HBRUSH {
    unsafe {
        SetDCBrushColor(dc, rgb(c));
        GetStockObject(18)
    }
}

// Each repaint is composed offscreen once; setup has no animation or timer.
pub(super) fn buffered(dest: HDC, width: i32, height: i32, dpi: i32, paint: impl FnOnce(&Canvas)) {
    if width <= 0 || height <= 0 || dest.is_null() {
        return;
    }
    unsafe {
        let mem = CreateCompatibleDC(dest);
        let buf = CreateCompatibleBitmap(dest, width, height);
        if mem.is_null() || buf.is_null() {
            if !mem.is_null() {
                DeleteDC(mem);
            }
            if !buf.is_null() {
                DeleteObject(buf);
            }
            paint(&Canvas { dc: dest, dpi });
            return;
        }
        let old = SelectObject(mem, buf);
        paint(&Canvas { dc: mem, dpi });
        BitBlt(dest, 0, 0, width, height, mem, 0, 0, 0x00cc0020);
        SelectObject(mem, old);
        DeleteObject(buf);
        DeleteDC(mem);
    }
}

pub(super) struct Canvas {
    pub dc: HDC,
    pub dpi: i32,
}
impl Canvas {
    fn p(&self, n: i32) -> i32 {
        px(n, self.dpi)
    }
    fn draw_rect(&self, x: i32, y: i32, w: i32, h: i32) -> RECT {
        rect(x, y, w, h, self.dpi)
    }
    pub fn fill(&self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        unsafe {
            FillRect(self.dc, &self.draw_rect(x, y, w, h), brush(self.dc, c));
        }
    }
    pub fn rounded(&self, x: i32, y: i32, w: i32, h: i32, radius: i32, c: u32) {
        let a = self.draw_rect(x, y, w, h);
        let d = self.p(radius * 2);
        unsafe {
            let pen = SelectObject(self.dc, GetStockObject(8));
            let old = SelectObject(self.dc, brush(self.dc, c));
            RoundRect(self.dc, a.left, a.top, a.right + 1, a.bottom + 1, d, d);
            SelectObject(self.dc, old);
            SelectObject(self.dc, pen);
        }
    }
    pub fn panel(&self, x: i32, y: i32, w: i32, h: i32, c: u32, line: u32) {
        self.rounded(x, y, w, h, 4, line);
        self.rounded(x + 1, y + 1, w - 2, h - 2, 3, c);
    }
    pub fn dot(&self, x: i32, y: i32, r: i32, c: u32) {
        let a = self.draw_rect(x - r, y - r, r * 2, r * 2);
        unsafe {
            let pen = SelectObject(self.dc, GetStockObject(8));
            let old = SelectObject(self.dc, brush(self.dc, c));
            Ellipse(self.dc, a.left, a.top, a.right + 1, a.bottom + 1);
            SelectObject(self.dc, old);
            SelectObject(self.dc, pen);
        }
    }
    pub fn line(&self, points: &[(i32, i32)], weight: i32, c: u32) {
        let Some((x, y)) = points.first() else { return };
        unsafe {
            let pen = CreatePen(0, self.p(weight).max(1), rgb(c));
            let old = SelectObject(self.dc, pen);
            MoveToEx(self.dc, self.p(*x), self.p(*y), null_mut());
            for (x, y) in points.iter().skip(1) {
                LineTo(self.dc, self.p(*x), self.p(*y));
            }
            SelectObject(self.dc, old);
            DeleteObject(pen);
        }
    }
    pub fn tick(&self, x: i32, y: i32, c: u32) {
        self.line(&[(x - 5, y), (x - 1, y + 4), (x + 6, y - 4)], 2, c);
    }
    // Vertical CTA fill matches the primary buttons on Studio's toolbar.
    pub fn gradient(&self, x: i32, y: i32, w: i32, h: i32, top: u32, bottom: u32) {
        let a = self.draw_rect(x, y, w, h);
        let height = (a.bottom - a.top).max(1);
        for dy in 0..height {
            let col = |n: u32| {
                (((top >> n) & 255) * (height - dy) as u32 + ((bottom >> n) & 255) * dy as u32)
                    / height as u32
            };
            let color = (col(16) << 16) | (col(8) << 8) | col(0);
            let inset = if dy.min(height - 1 - dy) < self.p(1) {
                self.p(2)
            } else if dy.min(height - 1 - dy) < self.p(2) {
                self.p(1)
            } else {
                0
            };
            let line = RECT {
                left: a.left + inset,
                right: a.right - inset,
                top: a.top + dy,
                bottom: a.top + dy + 1,
            };
            unsafe {
                FillRect(self.dc, &line, brush(self.dc, color));
            }
        }
    }

    pub fn text(&self, x: i32, y: i32, w: i32, h: i32, s: &str, size: i32, c: u32, bold: bool, align: u32) {
        let mut area = self.draw_rect(x, y, w, h);
        let chars = wide(s);
        let ty = font(size, bold, self.dpi);
        let flags = 0x800 | 0x20 | 0x04 | 0x8000 | align; // no prefix, single line, vcenter, end ellipsis
        unsafe {
            let old = SelectObject(self.dc, ty);
            SetTextColor(self.dc, rgb(c));
            SetBkMode(self.dc, 1);
            DrawTextW(
                self.dc,
                chars.as_ptr(),
                (chars.len() - 1) as i32,
                &mut area,
                flags,
            );
            SelectObject(self.dc, old);
            DeleteObject(ty);
        }
    }
    pub fn label(&self, x: i32, y: i32, w: i32, h: i32, s: &str, c: u32) {
        self.text(x, y, w, h, s, 13, c, false, 0);
    }
    pub fn emblem(&self) {
        let size = self.p(26);
        unsafe {
            let icon = LoadImageW(GetModuleHandleW(null()), 2 as *const u16, 1, size, size, 0x8000);
            if !icon.is_null() {
                DrawIconEx(self.dc, self.p(15), self.p(9), icon, size, size, 0, null_mut(), 3);
            }
        }
    }

    // Supersample small ornaments only. Text and the main window stay at
    // native resolution, including at fractional per-monitor scaling.
    pub fn smooth(&self, x: i32, y: i32, w: i32, h: i32, bg: u32, paint: impl FnOnce(&Canvas)) {
        let r = self.draw_rect(x, y, w, h);
        let big = self.dpi * 4;
        let bw = px(w, big);
        let bh = px(h, big);
        unsafe {
            let dc = CreateCompatibleDC(self.dc);
            let map = CreateCompatibleBitmap(self.dc, bw, bh);
            if !dc.is_null() && !map.is_null() {
                let old = SelectObject(dc, map);
                let larger = Canvas { dc, dpi: big };
                larger.fill(0, 0, w, h, bg);
                paint(&larger);
                let mode = SetStretchBltMode(self.dc, 4);
                let mut origin = Point::default();
                SetBrushOrgEx(self.dc, 0, 0, &mut origin);
                StretchBlt(
                    self.dc,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    dc,
                    0,
                    0,
                    bw,
                    bh,
                    0x00cc0020,
                );
                SetStretchBltMode(self.dc, mode);
                SetBrushOrgEx(self.dc, origin.x, origin.y, null_mut());
                SelectObject(dc, old);
            }
            if !map.is_null() {
                DeleteObject(map);
            }
            if !dc.is_null() {
                DeleteDC(dc);
            }
        }
    }
    // A small wireframe controller echoes the mapping canvas.
    pub fn controller(&self, x: i32, y: i32) {
        let points = [
            (27, 8),
            (10, 9),
            (4, 29),
            (3, 46),
            (2, 67),
            (14, 70),
            (23, 55),
            (30, 43),
            (31, 42),
            (42, 42),
            (48, 42),
            (56, 42),
            (62, 42),
            (73, 42),
            (74, 43),
            (81, 55),
            (90, 70),
            (102, 67),
            (101, 46),
            (100, 29),
            (94, 9),
            (77, 8),
            (70, 7),
            (64, 11),
            (60, 11),
            (56, 11),
            (48, 11),
            (44, 11),
            (40, 11),
            (34, 7),
            (27, 8),
        ]
        .map(|(a, b)| Point {
            x: self.p(x + a),
            y: self.p(y + b),
        });
        let edge = 0x497189;
        unsafe {
            let pen = CreatePen(0, self.p(1), rgb(edge));
            let old = SelectObject(self.dc, pen);
            PolyBezier(self.dc, points.as_ptr(), points.len() as u32);
            SelectObject(self.dc, old);
            DeleteObject(pen);
        }
        for a in [16, 68] {
            self.rounded(x + a, y + 2, 20, 3, 1, edge);
        }
        for (a, b) in [(26, 22), (64, 34)] {
            self.dot(x + a, y + b, 8, edge);
            self.dot(x + a, y + b, 7, BG);
            self.dot(x + a, y + b, 4, 0x31526c);
        }
        self.dot(x + 52, y + 23, 3, CYAN);
        for (a, b) in [(81, 17), (87, 23), (75, 23), (81, 29)] {
            self.dot(x + a, y + b, 2, if b == 29 { CYAN } else { edge });
        }
        self.rounded(x + 33, y + 33, 10, 3, 1, edge);
        self.rounded(x + 37, y + 29, 3, 11, 1, edge);
    }
}

use super::{Menu, Shape};
use std::{f32::consts::TAU, ptr::null_mut};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

#[derive(Default)]
pub(super) struct Popup {
    hwnd: HWND,
}
impl Drop for Popup {
    fn drop(&mut self) {
        unsafe {
            if !self.hwnd.is_null() {
                DestroyWindow(self.hwnd);
            }
        }
    }
}
fn rgb(c: u32) -> u32 {
    c.swap_bytes() >> 8
}
fn round(dc: HDC, r: RECT, radius: i32, color: u32) {
    unsafe {
        SetDCBrushColor(dc, color);
        RoundRect(dc, r.left, r.top, r.right, r.bottom, radius * 2, radius * 2);
    }
}
fn bitmap_info(w: i32, h: i32) -> BITMAPINFO {
    let mut b = BITMAPINFO::default();
    b.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    b.bmiHeader.biWidth = w;
    b.bmiHeader.biHeight = -h;
    b.bmiHeader.biPlanes = 1;
    b.bmiHeader.biBitCount = 32;
    b
}
// Fit an upright label and artwork inside the actual wedge. Rectangles
// on diagonals have less usable height than the four cardinal positions.
fn sector_box(angle: f32, n: usize, cx: i32, cy: i32) -> RECT {
    let (dx, dy) = (angle.sin(), -angle.cos());
    let half = (TAU / (2. * n as f32) - 0.011).min(TAU / 4.);
    let (sn, cs) = half.sin_cos();
    let mut best = 0;
    let mut out = rect(cx, cy, 0, 0);
    for radius in (104..=164).step_by(2) {
        let x = (dx * radius as f32).round() as i32;
        let y = (dy * radius as f32).round() as i32;
        for size in ((best + 2)..=120).step_by(2) {
            let hw = size / 2 + 5;
            let hh = hw + if n >= 12 { 0 } else { 12 };
            let far = (x.abs() + hw).pow(2) + (y.abs() + hh).pow(2);
            let near = (x.abs() - hw).max(0).pow(2) + (y.abs() - hh).max(0).pow(2);
            if far > (cx - 4).pow(2) || near < 49 * 49 {
                break;
            }
            if ![-hw, hw].into_iter().all(|u| {
                [-hh, hh].into_iter().all(|v| {
                    let (a, b) = ((x + u) as f32, (y + v) as f32);
                    (a * dx + b * dy) * sn - (a * dy - b * dx).abs() * cs >= 2.
                })
            }) {
                break;
            }
            best = size;
            out = rect(cx + x - hw, cy + y - hh, hw * 2, hh * 2);
        }
    }
    out
}
fn fit(w: i32, h: i32, bw: i32, bh: i32) -> (i32, i32) {
    let scale = (bw as f32 / w as f32).min(bh as f32 / h as f32);
    (
        ((w as f32 * scale).round() as i32).clamp(1, bw),
        ((h as f32 * scale).round() as i32).clamp(1, bh),
    )
}
fn icon(dc: HDC, art: &super::Art, area: RECT, bg: u32) {
    let Some(pic) = &art.image else { return };
    let stride = pic.width() as usize;
    let (mut left, mut right, mut top, mut bottom) = (stride, 0, pic.height() as usize, 0);
    for (i, px) in pic.as_slice().iter().enumerate() {
        if px.a != 0 {
            left = left.min(i % stride);
            right = right.max(i % stride + 1);
            top = top.min(i / stride);
            bottom = bottom.max(i / stride + 1);
        }
    }
    if left >= right || top >= bottom {
        return;
    }
    let (w, h) = ((right - left) as i32, (bottom - top) as i32);
    let (dw, dh) = fit(w, h, area.right - area.left, area.bottom - area.top);
    let x = (area.left + area.right - dw) / 2;
    let y = (area.top + area.bottom - dh) / 2;
    // Composite PNG alpha over the actual cell, including its selected state.
    let back = rgb(bg);
    let front = art.colors.map(|c| c[1]);
    let mut pixels = Vec::with_capacity(pic.as_slice().len());
    for px in pic
        .as_slice()
        .chunks_exact(stride)
        .take(bottom)
        .skip(top)
        .flat_map(|row| &row[left..right])
    {
        let a = px.a as u32;
        let fg = front.unwrap_or(u32::from_be_bytes([0, px.r, px.g, px.b]));
        let channel =
            |n: u32| (((fg >> n & 255) * a + (back >> n & 255) * (255 - a) + 127) / 255) << n;
        pixels.push(channel(16) | channel(8) | channel(0));
    }

    unsafe {
        SetStretchBltMode(dc, HALFTONE);
        SetBrushOrgEx(dc, 0, 0, null_mut());
        StretchDIBits(
            dc,
            x,
            y,
            dw,
            dh,
            0,
            0,
            w,
            h,
            pixels.as_ptr().cast(),
            &bitmap_info(w, h),
            DIB_RGB_COLORS,
            SRCCOPY,
        );
    }
}
const WHITE: u32 = 0xfffaf1;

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
fn paint(dc: HDC, m: &Menu, slot: usize, w: i32, h: i32, theme: i32) {
    let [base, cell, active, accent] = match theme {
        1 => [0x1a3149, 0x2a405f, 0x126799, 0x89e4ff],
        2 => [0x16171b, 0x292a2e, 0x814414, 0xffb460],
        _ => [0x101c29, 0x22374b, 0x096da9, 0x70d6ff],
    }
    .map(rgb);
    let g = m.geometry;
    fill(dc, rect(0, 0, w, h), 0x010002);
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
    let cols = g.cols().max(1);
    let rows = g.n.div_ceil(cols);
    let selected = m.labels.get(slot).map(String::as_str).unwrap_or("请选择");
    let caption = if slot == super::WAIT && g.shape == Shape::Bar && !m.source.ends_with("trackpad")
    {
        format!("{}  ·  ↓ 打开", m.title)
    } else if g.shape == Shape::Bar && !m.source.ends_with("trackpad") {
        format!("↓ 收起   ← → 选择   ↑ 执行    ·    {}", selected)
    } else {
        format!("{}    /    {}", m.title, selected)
    };
    round(dc, rect(0, 0, w, 36), 14, base);
    if g.shape != Shape::Ring {
        round(dc, rect(0, 40, w, h - 40), 16, base);
    }
    label(dc, rect(10, 0, w - 20, 36), &caption, accent);
    for (i, text) in m.labels.iter().enumerate() {
        let color = if slot == i { active } else { cell };
        let art = &m.art[i];
        let has_icon = art.image.is_some();
        let r = if g.shape == Shape::Ring {
            let cx = w / 2;
            let cy = 40 + cx;
            let a = TAU * i as f32 / g.n.max(1) as f32;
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
                rect(cx - 28, cy - 34, 56, 68)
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
                if has_icon {
                    sector_box(a, g.n, cx, cy)
                } else {
                    rect(p.x - size / 2, p.y - 30, size, 60)
                }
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
            let r = rect(
                r.left + 2,
                r.top + 2,
                r.right - r.left - 4,
                r.bottom - r.top - 4,
            );
            if slot == i {
                round(dc, r, 12, accent);
            }
            round(
                dc,
                rect(
                    r.left + 2,
                    r.top + 2,
                    r.right - r.left - 4,
                    r.bottom - r.top - 4,
                ),
                10,
                color,
            );
            r
        };
        let name = if text == "—" {
            format!("{} · —", i + 1)
        } else {
            text.clone()
        };
        let mut text_rect = r;
        let bw = r.right - r.left - 10;
        // Dense rings show the selected name in the caption instead of squeezing it under the art.
        if has_icon && g.shape == Shape::Ring && g.n >= 12 && i < g.n && bw >= 12 {
            icon(dc, art, rect(r.left + 5, r.top + 5, bw, bw), color);
            continue;
        }
        let bh = r.bottom - r.top - 34;
        if has_icon && bw >= 12 && bh >= 12 {
            let top = r.top + 5;
            icon(dc, art, rect(r.left + 5, top, bw, bh), color);
            text_rect.top = top + bh + 4;
            text_rect.bottom = text_rect.top + 22;
        }
        label(
            dc,
            text_rect,
            &name,
            if slot == i { WHITE } else { rgb(0xd3e3f3) },
        );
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
    pub(super) fn show(&mut self, m: &Menu, slot: usize, theme: i32) -> bool {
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
            let (lw, lh) = match m.geometry.shape {
                Shape::Ring if m.geometry.n == 0 => (240, 280),
                Shape::Ring => (384, 424),
                Shape::Grid => (360, 340),
                Shape::Bar => (
                    (m.geometry.n as i32 * 90).clamp(320, (r.right - r.left - 24).clamp(320, 1100)),
                    112,
                ),
            };
            let factor = (m.scale as f32 / 100.)
                .max(0.4)
                .min((r.right - r.left - 16) as f32 / lw as f32)
                .min((r.bottom - r.top - 16) as f32 / lh as f32);
            let (w, h) = (
                (lw as f32 * factor).round() as i32,
                (lh as f32 * factor).round() as i32,
            );
            if w < 1 || h < 1 {
                return false;
            }
            if self.hwnd.is_null() {
                self.hwnd = CreateWindowExW(
                    WS_EX_TOPMOST
                        | WS_EX_NOACTIVATE
                        | WS_EX_TOOLWINDOW
                        | WS_EX_TRANSPARENT
                        | WS_EX_LAYERED,
                    windows_sys::w!("STATIC"),
                    windows_sys::w!("SISR Menu HUD"),
                    WS_POPUP,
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
            // Render at double resolution and average coverage into premultiplied BGRA.
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return false;
            }
            let mut data = null_mut();
            let bitmap = CreateDIBSection(
                dc,
                &bitmap_info(w * 2, h * 2),
                DIB_RGB_COLORS,
                &mut data,
                null_mut(),
                0,
            );
            if bitmap.is_null() || data.is_null() {
                DeleteObject(bitmap);
                DeleteDC(dc);
                return false;
            }
            let old = SelectObject(dc, bitmap);
            if old.is_null() {
                DeleteObject(bitmap);
                DeleteDC(dc);
                return false;
            }
            SetMapMode(dc, MM_ANISOTROPIC);
            SetWindowExtEx(dc, lw, lh, null_mut());
            SetViewportExtEx(dc, w * 2, h * 2, null_mut());
            paint(dc, m, slot, lw, lh, theme);
            SetMapMode(dc, MM_TEXT);
            GdiFlush();
            let pixels = std::slice::from_raw_parts_mut(data.cast::<u32>(), (4 * w * h) as usize);
            downsample(pixels, w as usize, h as usize);
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: m.opacity,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let success = UpdateLayeredWindow(
                self.hwnd,
                null_mut(),
                null_mut(),
                &SIZE { cx: w, cy: h },
                dc,
                &POINT { x: 0, y: 0 },
                0,
                &blend,
                ULW_ALPHA,
            );
            SelectObject(dc, old);
            DeleteObject(bitmap);
            DeleteDC(dc);
            if success == 0 {
                return false;
            }
            let x = r.left + (r.right - r.left - w) / 2;
            let y = if m.geometry.shape == Shape::Bar {
                (r.bottom - h - 72).max(r.top)
            } else {
                r.top + (r.bottom - r.top - h) / 2
            };
            SetWindowTextW(
                self.hwnd,
                format!(
                    "SISR Menu HUD · {} · {} · {}\0",
                    m.title,
                    slot.wrapping_add(1),
                    m.labels.get(slot).map(String::as_str).unwrap_or("请选择")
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

// Store the half-size result in the upper left of the same DIB, preserving stride.
fn downsample(p: &mut [u32], w: usize, h: usize) {
    let stride = w * 2;
    for y in 0..h {
        for x in 0..w {
            let i = 2 * (y * stride + x);
            let mut rb = 0;
            let mut green = 0;
            let mut alpha = 0;
            for c in [p[i], p[i + 1], p[i + stride], p[i + stride + 1]] {
                if c & 0xffffff != 0x020001 {
                    rb += c & 0xff00ff;
                    green += c & 0xff00;
                    alpha += 255u32;
                }
            }
            p[y * stride + x] =
                ((alpha / 4) << 24) | ((rb / 4) & 0xff00ff) | ((green / 4) & 0xff00);
        }
    }
}

#[test]
fn coverage_blends_edges_without_dark_fringe() {
    let mut data = [0x020001, 0xffffff, 0x020001, 0xffffff];
    downsample(&mut data, 1, 1);
    assert_eq!(data[0], 0x7f7f7f7f);
}
#[test]
fn steam_art_offscreen() {
    let Ok(root) = std::env::var("SISR_QA_ICON_STEAM") else {
        return;
    };
    let Some(folder) = std::env::var_os("SISR_QA_HUD_OUT") else {
        return;
    };
    let pic =
        crate::desktop::layout_editor::icons::pixels(&root, "ghost_010_wpn_0410.png").unwrap();
    for (shape, theme, w, h, scale) in [
        (Shape::Ring, 0, 384, 424, 100),
        (Shape::Ring, 3, 384, 424, 55),
        (Shape::Grid, 1, 360, 340, 100),
        (Shape::Bar, 2, 360, 112, 100),
    ] {
        let mut m = super::tests::menu(shape, "joystick", false);
        m.title = "快捷指令".into();
        m.geometry.center = shape == Shape::Ring;
        m.labels = ["武器", "装备", "地图", "背包", "123"]
            .into_iter()
            .take(if m.geometry.center { 5 } else { 4 })
            .map(str::to_owned)
            .collect();
        m.art = (0..m.labels.len())
            .map(|i| super::Art {
                image: if i == 0 || i == 4 {
                    Some(pic.clone())
                } else {
                    None
                },
                colors: super::colors("#232323 #00AD3D"),
            })
            .collect();
        let (lw, lh) = (w, h);
        let (w, h) = (w * scale / 100, h * scale / 100);
        let mut buf = Vec::new();
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            assert!(!dc.is_null());
            let mut data = null_mut();
            let bitmap = CreateDIBSection(
                dc,
                &bitmap_info(w * 2, h * 2),
                DIB_RGB_COLORS,
                &mut data,
                null_mut(),
                0,
            );
            assert!(!bitmap.is_null() && !data.is_null());
            let old = SelectObject(dc, bitmap);
            SetMapMode(dc, MM_ANISOTROPIC);
            SetWindowExtEx(dc, lw, lh, null_mut());
            SetViewportExtEx(dc, w * 2, h * 2, null_mut());
            paint(dc, &m, 0, lw, lh, theme);
            GdiFlush();
            let px = std::slice::from_raw_parts_mut(data.cast::<u32>(), (4 * w * h) as usize);
            downsample(px, w as usize, h as usize);
            for row in px.chunks_exact(w as usize * 2).take(h as usize) {
                for v in &row[..w as usize] {
                    let [a, r, g, b] = v.to_be_bytes();
                    buf.extend([r, g, b, a]);
                }
            }
            SelectObject(dc, old);
            DeleteObject(bitmap);
            DeleteDC(dc);
        }
        assert!(
            buf.chunks_exact(4)
                .any(|p| p[1] > 130 && p[0] < 15 && p[2] < 90)
        );
        assert!(
            !buf.chunks_exact(4).any(|p| p == [35, 35, 35, 255]),
            "Steam icon background leaked into HUD"
        );
        let file =
            std::fs::File::create(std::path::Path::new(&folder).join(format!("hud-{theme}.png")))
                .unwrap();
        let mut enc = png::Encoder::new(file, w as u32, h as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&buf).unwrap();
    }
}

#[test]
fn proportional_art_in_wedges() {
    assert_eq!(fit(240, 80, 90, 90), (90, 30));
    assert_eq!(fit(80, 240, 90, 90), (30, 90));
    for n in 1..=20 {
        for i in 0..n {
            let r = sector_box(TAU * i as f32 / n as f32, n, 192, 232);
            assert!(
                r.bottom - r.top - (if n >= 12 { 10 } else { 34 }) >= if n == 4 { 84 } else { 12 },
                "{n}/{i}"
            );
        }
    }
}

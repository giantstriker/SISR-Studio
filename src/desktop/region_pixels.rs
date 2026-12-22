//! Top-down 32-bit DIB. Little-endian ARGB words give Win32 premultiplied BGRA bytes.
const FILL: u32 = 0x5828_4958;
const OUTLINE: u32 = 0xff91_dcff;
const GREEN: u32 = 0xff16_d56d;
const WHITE: u32 = 0xffff_ffff;

fn over(src: u32, dst: u32) -> u32 {
    let inv = 255 - (src >> 24);
    let part = |shift: u32| ((((dst >> shift) & 255) * inv + 127) / 255) << shift;
    src + (part(24) | part(16) | part(8) | part(0))
}

// Scan-convert the two contours once per row. Only pixels on the diagonals
// need alpha compositing; the rest of the interior consists of solid runs.
fn oval(
    pixels: &mut [u32],
    w: usize,
    (cx, cy): (i64, i64),
    (rx, ry): (f64, f64),
    edge: u32,
    inside: u32,
) {
    let h = (pixels.len() / w) as i64;
    if rx == 0. && ry == 0. {
        return;
    }
    let (rx, ry) = (rx.max(0.5), ry.max(0.5));
    let first = (cy - ry.floor() as i64).max(0);
    let last = (cy + ry.floor() as i64).min(h - 1);
    for y in first..=last {
        let dy = (y - cy).abs() as f64;
        let row = &mut pixels[y as usize * w..][..w];
        let span = |a: f64, b: f64| {
            let dx = (a * (1. - (dy / b).powi(2)).max(0.).sqrt()).floor() as i64;
            (cx - dx).max(0) as usize..(cx + dx + 1).min(w as i64) as usize
        };
        let outer = span(rx, ry);
        if rx > 2. && ry > 2. && dy <= ry - 2. {
            let inner = span(rx - 2., ry - 2.);
            row[outer.start..inner.start].fill(edge);
            row[inner.end..outer.end].fill(edge);
            row[inner].fill(inside);
        } else {
            row[outer].fill(edge);
        }
    }
}

fn diagonals(pixels: &mut [u32], w: usize, h: usize) {
    // Step along the longer dimension so even a portrait display has no gaps.
    let (major, minor) = (w.max(h), w.min(h));
    let slope = (minor - 1) as f64 / (major - 1).max(1) as f64;
    let norm = 1. / (1. + slope * slope).sqrt();
    for i in 0..major {
        let center = i as f64 * slope;
        let nearest = center.round() as usize;
        for j in nearest.saturating_sub(2)..=(nearest + 2).min(minor - 1) {
            let coverage = (1.5 - (j as f64 - center).abs() * norm).clamp(0., 1.);
            let a = (coverage * 255.).round() as u32;
            if a == 0 {
                continue;
            }
            let red = (a << 24) | (a << 16) | ((a * 48 / 255) << 8) | (a * 55 / 255);
            for k in [j, minor - 1 - j] {
                let dst = &mut pixels[if w >= h { k * w + i } else { i * w + k }];
                *dst = match *dst {
                    OUTLINE => OUTLINE,
                    FILL => over(FILL, red),
                    value => over(red, value),
                };
            }
        }
    }
}

pub(super) fn render(
    w: usize,
    h: usize,
    x: i32,
    y: i32,
    scale: i32,
    sx: i32,
    sy: i32,
) -> Vec<u32> {
    let Some(len) = w.checked_mul(h).filter(|&n| n != 0 && n <= isize::MAX as usize / 4) else {
        return vec![];
    };
    let mut pixels = vec![0; len];
    let position = |n: usize, percent: i32| {
        ((n - 1) as f64 * percent.clamp(0, 100) as f64 / 100.).round() as i64
    };
    let center = (position(w, x), position(h, y));
    let radius = w.min(h) as f64 * scale.clamp(0, 100) as f64 / 200.;
    let axis = |n: i32| radius * n.clamp(0, 200) as f64 / 100.;
    oval(&mut pixels, w, center, (axis(sx), axis(sy)), OUTLINE, FILL);
    diagonals(&mut pixels, w, h);
    oval(&mut pixels, w, center, (6., 6.), WHITE, GREEN);
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_down_percentages_short_side_and_premultiplication() {
        let data = render(301, 201, 25, 75, 40, 150, 50);
        let at = |x: usize, y: usize| data[y * 301 + x];
        assert_eq!(at(75, 150), GREEN);
        assert_eq!(at(81, 150), WHITE);
        assert_eq!(at(75, 138), FILL);
        assert_eq!(at(135, 150), OUTLINE);
        assert_eq!(at(75, 170), OUTLINE);
        assert_eq!(at(140, 150), 0);
        assert_eq!(at(75, 179), 0);
        for p in data {
            assert!([0u32, 8, 16].into_iter().all(|s| ((p >> s) & 255) <= (p >> 24)));
        }
    }

    #[test]
    fn clipped_and_collapsed_axes_remain_visible() {
        assert!(render(0, 100, 0, 0, 0, 0, 0).is_empty());
        assert_eq!(render(1, 1, 50, 50, 100, 200, 200), [GREEN]);
        let line = render(101, 201, 0, 100, 100, 0, 200);
        assert_eq!(line[200 * 101], GREEN);
        assert_eq!(line[150 * 101], OUTLINE);
        assert_eq!(line[150 * 101 + 10], 0);
        let flat = render(201, 101, 100, 0, 100, 200, 0);
        assert_eq!(flat[150], OUTLINE);
        assert_eq!(flat[200], GREEN);
        assert_eq!(flat[150 + 10 * 201], 0);
    }

    #[test]
    fn corner_to_corner_guides_leave_the_background_transparent() {
        for (w, h) in [(89, 45), (45, 89)] {
            let pixels = render(w, h, 50, 50, 0, 100, 100);
            for index in [0, w - 1, w * (h - 1), w * h - 1] {
                assert_eq!(pixels[index], 0xffff_3037);
            }
            assert_eq!(pixels[w / 2], 0);
        }
    }
}

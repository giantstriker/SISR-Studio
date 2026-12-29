//! Static #10354f77 to transparent radial over the editor's #0e141b base.
//! Cache by aspect ratio, not window resolution. The software renderer
//! otherwise blends 1-3 million gradient samples whenever the view is dirty.
use super::theme::Theme;
use slint::{Image, Rgb8Pixel, SharedPixelBuffer};
use std::cell::RefCell;

#[derive(Default)]
pub(super) struct Backdrop(RefCell<Vec<(u32, u32, Theme, Image)>>);

fn shape(w: i32, h: i32) -> (u32, u32) {
    let (w, h) = (i64::from(w.max(1)), i64::from(h.max(1)));
    let longest = w.max(h);
    let size = |n: i64| (16 * ((n * 40 + longest / 2) / longest).max(1)) as u32;
    (size(w), size(h))
}

fn raster(w: u32, h: u32, theme: Theme) -> SharedPixelBuffer<Rgb8Pixel> {
    let mut pixels = SharedPixelBuffer::<Rgb8Pixel>::new(w, h);
    let inv = 1. / (w as f32).hypot(h as f32);
    let mut noise = 0x7129_d124u32;
    for (y, row) in pixels
        .make_mut_slice()
        .chunks_exact_mut(w as usize)
        .enumerate()
    {
        let v = (2 * y + 1) as f32 - h as f32;
        for (x, px) in row.iter_mut().enumerate() {
            let u = (2 * x + 1) as f32 - w as f32;
            let alpha = (1. - (u * u + v * v).sqrt() * inv) * (119. / 255.);
            // Deterministic, sub-level dither keeps dark transitions smooth.
            noise = noise.wrapping_mul(1664525).wrapping_add(1013904223);
            let round = (noise >> 24) as f32 * (1. / 256.);
            // Use soft overlapping pools of light for a glass effect. It is
            // generated once per shape, not a blurred copy of the desktop.
            let (r, g, b) = match theme {
                Theme::Steam => (14. + 2. * alpha, 20. + 33. * alpha, 27. + 52. * alpha),
                Theme::Eclipse => (16. + 29. * alpha, 17. + 25. * alpha, 19. + 23. * alpha),
                Theme::Mist => {
                    let x = u / w as f32;
                    let y = v / h as f32;
                    let light = |dx: f32, dy: f32| {
                        let z = 1. + 1.8 * (dx * dx + dy * dy);
                        1. / (z * z)
                    };
                    let sky = light(x + 0.8, y + 0.86);
                    let violet = light(x - 0.92, y + 0.64);
                    let ice = light(x - 0.63, y - 1.04);
                    (18. + sky * 10. + violet * 64. + ice * 12.,
                     38. + sky * 74. + violet * 28. + ice * 60.,
                     65. + sky * 79. + violet * 92. + ice * 60.)
                }
            };
            *px = Rgb8Pixel::new((r + round) as u8, (g + round) as u8, (b + round) as u8);
        }
    }
    pixels
}

impl Backdrop {
    pub(super) fn image(&self, width: i32, height: i32, theme: Theme) -> Image {
        let (w, h) = shape(width, height);
        let mut cache = self.0.borrow_mut();
        if let Some((_, _, _, img)) = cache.iter().find(|(x, y, t, _)| (*x, *y, *t) == (w, h, theme)) {
            return img.clone();
        }
        let img = Image::from_rgb8(raster(w, h, theme));
        if cache.len() == 2 {
            cache.remove(0);
        }
        cache.push((w, h, theme, img.clone()));
        img
    }
}

#[test]
fn backdrop_keeps_center_and_edge_colors_and_bounds_memory() {
    for (w, h) in [
        (0, 0),
        (1120, 720),
        (1920, 1080),
        (7680, 2160),
        (500, 2160),
        (i32::MAX, 1),
    ] {
        let (w, h) = shape(w, h);
        let pixels = raster(w, h, Theme::Steam);
        let bytes = pixels.as_bytes();
        assert!(bytes.len() <= 640 * 640 * 3);
        let center = (w * h / 2 + w / 2) as usize * 3;
        for (start, expected) in [(0, [14, 20, 27]), (center, [15, 35, 51])] {
            for i in 0..3 {
                assert!(bytes[start + i].abs_diff(expected[i]) <= 1);
            }
        }
    }
}

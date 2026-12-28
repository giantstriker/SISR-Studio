//! Bound draw cost by screen width. Each pixel column retains both extrema
//! as well as entry and exit values. Brief spikes survive zooming out.
use super::trace::Trace;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::time::Instant;

pub(super) const COLORS: [u32; 3] = [0xff6375, 0x36dba5, 0x579eff];
const GRID: u32 = 0x2b394a;
const AXIS: u32 = 0x405269;
const PAPER: u32 = 0x141d28;

struct Surface<'a> {
    px: &'a mut [u8],
    w: usize,
    h: usize,
}
fn rgba(rgb: u32) -> [u8; 4] {
    [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255]
}
impl Surface<'_> {
    fn pixel(&mut self, x: usize, y: usize, c: u32) {
        let i = (y * self.w + x) * 4;
        self.px[i..i + 4].copy_from_slice(&rgba(c));
    }
    fn blend(&mut self, x: i32, y: i32, c: u32, a: f32) {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h || a <= 0. {
            return;
        }
        let i = (y as usize * self.w + x as usize) * 4;
        let a = (a.min(1.) * 255.) as u32;
        for (p, v) in self.px[i..i + 3].iter_mut().zip(rgba(c)) {
            *p = ((u32::from(v) * a + u32::from(*p) * (255 - a) + 127) / 255) as u8;
        }
    }
    fn line(&mut self, a: (i32, f32), b: (i32, f32), color: u32) {
        let dx = (b.0 - a.0) as f32;
        let dy = b.1 - a.1;
        let n = (dx.abs().max(dy.abs()).ceil() as i32).max(1);
        for i in 0..=n {
            let f = i as f32 / n as f32;
            let x = a.0 as f32 + f * dx;
            let y = a.1 + f * dy;
            let (u, v) = (x.round() as i32, y.round() as i32);
            self.blend(u, v, color, 1.);
            if dx.abs() >= dy.abs() {
                let d = y - v as f32;
                self.blend(u, v - 1, color, 0.38 - d);
                self.blend(u, v + 1, color, 0.38 + d);
            } else {
                let d = x - u as f32;
                self.blend(u - 1, v, color, 0.38 - d);
                self.blend(u + 1, v, color, 0.38 + d);
            }
        }
    }
    fn grid(&mut self) {
        let paper = rgba(PAPER);
        for p in self.px.chunks_exact_mut(4) {
            p.copy_from_slice(&paper);
        }
        for i in 0..=4 {
            let y = i * (self.h - 1) / 4;
            let x = i * (self.w - 1) / 4;
            for a in 0..self.w {
                if i % 2 == 0 || a % 8 < 4 {
                    self.pixel(a, y, if i == 2 { AXIS } else { GRID });
                }
            }
            for b in 0..self.h {
                if i == 0 || i == 4 || b % 8 < 4 {
                    self.pixel(x, b, GRID);
                }
            }
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Column {
    first: [f32; 3],
    last: [f32; 3],
    low: [f32; 3],
    high: [f32; 3],
    exists: bool,
    start: bool,
}
impl Column {
    fn add(&mut self, values: [f32; 3], start: bool) {
        if !self.exists {
            self.exists = true;
            self.first = values;
            self.low = values;
            self.high = values;
        }
        self.start |= start;
        self.last = values;
        for (k, v) in values.into_iter().enumerate() {
            self.low[k] = self.low[k].min(v);
            self.high[k] = self.high[k].max(v);
        }
    }
}

fn limit(peak: f32, gyro: bool) -> f32 {
    let minimum = if gyro { 10. } else { 1.25 };
    let target = (peak * 1.07).max(minimum);
    let base = 10f32.powf(target.log10().floor());
    for m in [1., 1.25, 1.5, 2., 2.5, 3., 4., 5., 6., 8., 10.] {
        let n = m * base;
        if n >= target {
            return n;
        }
    }
    target
}

fn columns(trace: &Trace, now: Instant, seconds: f32, w: usize, gyro: bool) -> (Vec<Column>, f32) {
    let mut columns = vec![Column::default(); w];
    let mut peak = 0f32;
    for p in trace.series.iter().rev() {
        let age = now.saturating_duration_since(p.at).as_secs_f32();
        if age > seconds {
            break;
        }
        let x = ((1. - age / seconds) * (w - 1) as f32).round() as usize;
        let v = if gyro { p.axes.gyro } else { p.axes.accel };
        peak = peak.max(v.x.abs()).max(v.y.abs()).max(v.z.abs());
        // Traversal runs newest to oldest. Draw time backwards too.
        columns[x].add([v.x, v.y, v.z], p.start);
    }
    (columns, limit(peak, gyro))
}
pub(super) fn draw(
    trace: &Trace,
    now: Instant,
    seconds: f32,
    size: (i32, i32),
    gyro: bool,
) -> (Image, f32) {
    let w = size.0.clamp(64, 1600) as usize;
    let h = size.1.clamp(36, 540) as usize;
    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(w as u32, h as u32);
    let mut canvas = Surface {
        px: pixels.make_mut_bytes(),
        w,
        h,
    };
    canvas.grid();
    let (cols, range) = columns(trace, now, seconds, w, gyro);
    let mid = (h - 1) as f32 * 0.5;
    let y = |v: f32| mid - mid * (v / range).clamp(-1., 1.);
    for (i, color) in COLORS.into_iter().enumerate() {
        let mut last = None;
        for (x, c) in cols.iter().enumerate().rev().filter(|(_, a)| a.exists) {
            let x = x as i32;
            if let Some(prev) = last {
                canvas.line(prev, (x, y(c.first[i])), color);
            }
            if c.high[i] != c.low[i] || last.is_none() {
                canvas.line((x, y(c.low[i])), (x, y(c.high[i])), color);
            }
            last = (!c.start).then_some((x, y(c.last[i])));
        }
    }
    (Image::from_rgba8_premultiplied(pixels), range)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::motion::{Axes, Packet};
    use crate::motion_ms::math::Vec3;
    use std::time::Duration;
    #[test]
    fn one_millisecond_impulse_survives_twelve_seconds_of_compression() {
        let t = Instant::now();
        let mut trace = Trace::default();
        for n in 0..=12000 {
            let s = Axes {
                gyro: Vec3::new(
                    if n == 3333 {
                        420.
                    } else if n == 3334 {
                        -384.
                    } else {
                        0.
                    },
                    0.,
                    0.,
                ),
                ..Axes::default()
            };
            trace.push(
                Packet {
                    at: t + Duration::from_millis(n),
                    count: 1,
                    points: [s; 3],
                    dt: None,
                },
                false,
            );
        }
        let (points, y) = columns(&trace, t + Duration::from_secs(12), 12., 320, true);
        assert!(
            points
                .iter()
                .any(|c| c.high[0] == 420. && c.low[0] == -384.)
        );
        assert!(y > 420. && y < 610.);
    }
}

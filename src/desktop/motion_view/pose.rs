//! Small procedural, depth-tested controller mesh. Geometry lives only while
//! the monitor is active. X points right, Y through the buttons, Z at the user.
use crate::motion_ms::math::{Quat, Vec3};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

#[derive(Clone, Copy)]
struct Vertex {
    p: Vec3,
    n: Vec3,
    c: Vec3,
}
#[derive(Default)]
pub(super) struct Mesh {
    points: Vec<Vertex>,
    faces: Vec<[usize; 3]>,
}

fn pow(x: f32, k: f32) -> f32 {
    x.signum() * x.abs().powf(k)
}
fn shape(a: f32, b: f32, k: f32) -> Vec3 {
    let r = pow(b.cos(), k);
    Vec3::new(r * pow(a.cos(), k), pow(b.sin(), k), r * pow(a.sin(), k))
}
fn rgb(v: u32) -> Vec3 {
    Vec3::new(
        (v >> 16) as u8 as f32,
        (v >> 8) as u8 as f32,
        v as u8 as f32,
    )
}

impl Mesh {
    fn part(&mut self, center: [f32; 3], radius: [f32; 3], k: f32, angle: f32, color: u32) {
        let [x, y, z] = center;
        let [w, h, d] = radius;
        let q = Quat::from_rotation_y(angle);
        let major = w.max(d) > 0.25;
        let rows = if major { 12 } else { 6 };
        let cols = if major { 24 } else { 12 };
        let base = self.points.len();
        for i in 0..=rows {
            let b = PI * (i as f32 / rows as f32 - 0.5);
            for j in 0..cols {
                let a = TAU * j as f32 / cols as f32;
                let p = shape(a, b, k);
                let n = shape(a, b, 2. - k);
                self.points.push(Vertex {
                    p: Vec3::new(x, y, z) + q * Vec3::new(p.x * w, p.y * h, p.z * d),
                    n: q * Vec3::new(n.x / w, n.y / h, n.z / d).normalize_or_zero(),
                    c: rgb(color),
                });
                if i > 0 {
                    let u = base + (i - 1) * cols + j;
                    let v = base + (i - 1) * cols + (j + 1) % cols;
                    self.faces.push([u, v, u + cols]);
                    self.faces.push([v, v + cols, u + cols]);
                }
            }
        }
    }
    pub fn new(nintendo: bool) -> Self {
        let mut m = Self::default();
        let shell = if nintendo { 0x8daccb } else { 0xd6e3f1 };
        let ink = 0x192331;
        let rim = 0x44566a;
        let blue = 0x48baff;
        // Lower shell, shoulders, grips and deck. All parts have real depth.
        m.part([0., -0.04, -0.13], [0.94, 0.18, 0.455], 0.68, 0., 0x263344);
        for s in [-1., 1.] {
            m.part(
                [s * 0.66, -0.02, -0.505],
                [0.218, 0.143, 0.14],
                0.54,
                0.,
                ink,
            );
            m.part([s * 0.66, -0.09, -0.49], [0.16, 0.20, 0.135], 0.56, 0., rim);
            m.part(
                [s * 0.775, -0.057, 0.09],
                [0.26, 0.228, 0.653],
                0.82,
                s * 0.268,
                shell,
            );
            m.part(
                [s * 0.61, 0.012, -0.143],
                [0.375, 0.195, 0.435],
                0.84,
                0.,
                shell,
            );
        }
        m.part([0., 0.02, -0.135], [0.72, 0.158, 0.411], 0.54, 0., shell);
        m.part([0., 0.117, 0.07], [0.527, 0.089, 0.285], 0.74, 0., 0x273447);
        if !nintendo {
            m.part([0., 0.155, -0.287], [0.347, 0.055, 0.215], 0.39, 0., blue);
            m.part(
                [0., 0.172, -0.30],
                [0.333, 0.055, 0.201],
                0.39,
                0.,
                0xabbfd6,
            );
        }
        for s in [-1., 1.] {
            let high = nintendo && s < 0.;
            let x = s * if high { 0.66 } else { 0.31 };
            let z = if high { -0.175 } else { 0.183 };
            for (y, r, h, c) in [
                (0.174, 0.179, 0.048, ink),
                (0.208, 0.157, 0.044, rim),
                (0.222, 0.147, 0.05, ink),
                (0.273, 0.088, 0.095, ink),
                (0.349, 0.121, 0.041, 0x394a5d),
                (0.367, 0.103, 0.031, 0x1d2939),
            ] {
                m.part([x, y, z], [r, h, r], 0.96, 0., c);
            }
            m.part(
                [s * 0.402, 0.197, -0.319],
                [0.033, 0.022, 0.062],
                0.65,
                s * 0.14,
                ink,
            );
        }
        let (x, z) = if nintendo {
            (-0.31, 0.16)
        } else {
            (-0.666, -0.171)
        };
        m.part([x, 0.20, z], [0.188, 0.028, 0.188], 1., 0., rim);
        m.part([x, 0.231, z], [0.165, 0.037, 0.060], 0.35, 0., ink);
        m.part([x, 0.231, z], [0.06, 0.037, 0.165], 0.35, 0., ink);
        for (i, c) in [0xff7c8d, blue, 0xb497ff, 0x46e7ba].into_iter().enumerate() {
            let theta = i as f32 * FRAC_PI_2;
            let x = 0.666 + theta.cos() * 0.149;
            let z = -0.176 + theta.sin() * 0.149;
            m.part([x, 0.221, z], [0.079, 0.053, 0.079], 0.78, 0., ink);
            m.part([x, 0.262, z], [0.042, 0.015, 0.042], 0.95, 0., c);
        }
        m.part([0., 0.203, 0.064], [0.081, 0.025, 0.081], 1., 0., ink);
        m.part([0., 0.222, 0.064], [0.047, 0.015, 0.047], 1., 0., blue);
        m
    }

    fn raster(&self, q: Quat, width: usize, height: usize) -> Vec<[u8; 4]> {
        let scale = (width as f32 / 2.58).min(height as f32 / 1.95);
        let light = Vec3::new(-0.41, 0.73, 0.64).normalize_or_zero();
        let projected: Vec<_> = self
            .points
            .iter()
            .map(|v| {
                let p = q * v.p;
                let n = q * v.n;
                let k = scale * 5.8 / (5.8 - p.z);
                let shade = 0.5 + 0.60 * n.dot(light).max(0.) + 0.08 * n.z;
                let rim = (1. - n.z.abs()).max(0.).powi(3) * 0.32;
                Vertex {
                    p: Vec3::new(
                        p.x * k + width as f32 * 0.5,
                        -p.y * k + height as f32 * 0.51,
                        p.z,
                    ),
                    n,
                    c: v.c * shade + Vec3::new(107., 161., 223.) * rim,
                }
            })
            .collect();
        let mut px = vec![[0u8; 4]; width * height];
        let mut depth = vec![f32::NEG_INFINITY; width * height];
        for tri in &self.faces {
            let [a, b, c] = tri.map(|i| projected[i]);
            if a.n.z.max(b.n.z).max(c.n.z) < -0.35 {
                continue;
            }
            let ab = b.p - a.p;
            let ac = c.p - a.p;
            let det = ab.x * ac.y - ab.y * ac.x;
            if det.abs() < 0.0001 {
                continue;
            }
            let left = a.p.x.min(b.p.x).min(c.p.x).max(0.) as usize;
            let right = (a.p.x.max(b.p.x).max(c.p.x).ceil() as usize).min(width);
            let top = a.p.y.min(b.p.y).min(c.p.y).max(0.) as usize;
            let bottom = (a.p.y.max(b.p.y).max(c.p.y).ceil() as usize).min(height);
            let inv = 1. / det;
            for y in top..bottom {
                let dy = y as f32 + 0.5 - a.p.y;
                for x in left..right {
                    let dx = x as f32 + 0.5 - a.p.x;
                    let r = (dx * ac.y - dy * ac.x) * inv;
                    let s = (dy * ab.x - dx * ab.y) * inv;
                    let t = 1. - r - s;
                    if r < 0. || s < 0. || t < 0. {
                        continue;
                    }
                    let i = y * width + x;
                    let z = a.p.z + r * ab.z + s * ac.z;
                    if z > depth[i] {
                        depth[i] = z;
                        let rgb = a.c * t + b.c * r + c.c * s;
                        px[i] = [rgb.x as u8, rgb.y as u8, rgb.z as u8, 255];
                    }
                }
            }
        }
        px
    }
    pub fn render(&self, pose: Quat, view: usize, size: (i32, i32)) -> Image {
        let camera = match view {
            1 => Quat::from_rotation_x(FRAC_PI_2),
            2 => Quat::from_rotation_x(0.48) * Quat::from_rotation_y(1.08),
            _ => Quat::from_rotation_x(0.98),
        };
        let w = size.0.clamp(80, 364) as usize;
        let h = size.1.clamp(60, 264) as usize;
        let raw = self.raster(camera * pose, w * 2, h * 2);
        let mut out = SharedPixelBuffer::<Rgba8Pixel>::new(w as u32, h as u32);
        for (i, p) in out.make_mut_bytes().chunks_exact_mut(4).enumerate() {
            let j = (i / w * 4 * w) + (i % w) * 2;
            for (k, channel) in p.iter_mut().enumerate() {
                *channel = ((u16::from(raw[j][k])
                    + u16::from(raw[j + 1][k])
                    + u16::from(raw[j + 2 * w][k])
                    + u16::from(raw[j + 2 * w + 1][k])
                    + 2)
                    / 4) as u8;
            }
        }
        Image::from_rgba8_premultiplied(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn model_is_visible_front_back_and_in_profile() {
        for ns in [false, true] {
            let m = Mesh::new(ns);
            let front = m.raster(Quat::from_rotation_x(1.1), 200, 160);
            for a in [0., PI, -FRAC_PI_2] {
                let image = m.raster(Quat::from_rotation_x(a), 200, 160);
                assert_ne!(image, front);
                assert!(image.iter().filter(|px| px[3] > 0).count() > 1400);
            }
        }
    }
}

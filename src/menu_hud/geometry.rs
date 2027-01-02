use std::f32::consts::TAU;
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Shape {
    Ring,
    Grid,
    Bar,
}
#[derive(Clone, Copy)]
pub(crate) struct Geometry {
    pub shape: Shape,
    pub n: usize,
    pub center: bool,
    pub dead: f32,
}
impl Geometry {
    pub(crate) fn cols(&self) -> usize {
        if self.shape == Shape::Bar {
            self.n
        } else {
            (self.n as f32).sqrt().ceil() as usize
        }
    }
    pub(crate) fn hit(&self, x: f32, y: f32, live: bool) -> Option<usize> {
        if !(0.0..=1.).contains(&x) || !(0.0..=1.).contains(&y) {
            return None;
        }
        if self.shape == Shape::Ring {
            let (dx, dy) = (2. * x - 1., 2. * y - 1.);
            let r = dx.hypot(dy);
            if !live && r > 1. {
                return None;
            }
            if self.n == 0 && self.center {
                return (live || r < 0.235).then_some(0);
            }
            if r < if live { self.dead } else { 0.235 } {
                return self.center.then_some(self.n);
            }
            if self.n == 0 {
                return None;
            }
            return Some(
                ((dx.atan2(-dy) / TAU * self.n as f32).round() as i32).rem_euclid(self.n as i32)
                    as usize,
            );
        }
        let cols = self.cols();
        let rows = self.n.div_ceil(cols);
        let row = ((y * rows as f32) as usize).min(rows - 1);
        let count = cols.min(self.n - row * cols);
        Some(row * cols + ((x * count as f32) as usize).min(count - 1))
    }
}

// Steam's directional hotbar is a latched selector. Touch surfaces still
// use absolute position. Only observe gestures, never send a second binding.
#[derive(Clone, Copy, Default)]
pub(crate) struct Bar {
    pub(crate) open: bool,
    index: usize,
    direction: u8,
    wrap: bool,
    close: bool,
    center: bool,
    threshold: f32,
}
impl Bar {
    pub(crate) fn new(group: &crate::vdf::Entry) -> Self {
        let value = |key: &str| {
            group
                .get("settings")
                .and_then(|s| s.text(key).parse::<i32>().ok())
        };
        Self {
            wrap: value("scroll_wrap") == Some(1),
            close: value("test_param_0") == Some(1),
            center: value("test_param_1") != Some(0),
            threshold: value("deadzone").map_or(0.5, |n| n.clamp(0, 32767) as f32 / 32767.),
            ..Default::default()
        }
    }
    pub(crate) fn dismiss(&mut self) {
        self.open = false;
        self.direction = 0;
    }
    pub(crate) fn step(&mut self, n: usize, point: Option<(f32, f32)>) -> Option<usize> {
        if n == 0 {
            return None;
        }
        let (x, y) = point.map_or((0., 0.), |(x, y)| (2. * x - 1., 2. * y - 1.));
        let dir = if x.abs().max(y.abs()) < self.threshold.max(0.1) {
            0
        } else if x.abs() > y.abs() {
            if x < 0. { 1 } else { 2 }
        } else if y > 0. {
            3
        } else {
            4
        };
        if self.direction != dir {
            self.direction = dir;
            match dir {
                3 => {
                    self.open = !self.open;
                    if self.open && self.center {
                        self.index = n / 2;
                    }
                }
                1 if self.open => {
                    self.index = if self.index == 0 && self.wrap {
                        n - 1
                    } else {
                        self.index.saturating_sub(1)
                    }
                }
                2 if self.open => {
                    self.index = if self.index + 1 >= n && self.wrap {
                        0
                    } else {
                        (self.index + 1).min(n - 1)
                    }
                }
                4 if self.close => self.open = false,
                _ => {}
            }
        }
        self.open.then_some(self.index.min(n - 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const DOWN: Option<(f32, f32)> = Some((0.5, 1.));
    const UP: Option<(f32, f32)> = Some((0.5, 0.));
    const RIGHT: Option<(f32, f32)> = Some((1., 0.5));
    const LEFT: Option<(f32, f32)> = Some((0., 0.5));
    #[test]
    fn scroll_only_on_edges_and_keep_visible_at_neutral() {
        let mut b = Bar {
            threshold: 0.5,
            ..Default::default()
        };
        assert_eq!(b.step(4, RIGHT), None);
        assert_eq!(b.step(4, DOWN), Some(0));
        assert_eq!(b.step(4, DOWN), Some(0));
        assert_eq!(b.step(4, None), Some(0));
        assert_eq!(b.step(4, RIGHT), Some(1));
        assert_eq!(b.step(4, RIGHT), Some(1));
        assert_eq!(b.step(4, Some((0.55, 0.5))), Some(1));
        assert_eq!(b.step(4, UP), Some(1));
        assert_eq!(b.step(4, DOWN), None);
    }
    #[test]
    fn wrap_and_dismiss() {
        let mut b = Bar {
            wrap: true,
            close: true,
            ..Default::default()
        };
        b.step(4, DOWN);
        assert_eq!(b.step(4, LEFT), Some(3));
        assert_eq!(b.step(4, RIGHT), Some(0));
        assert_eq!(b.step(4, UP), None);
        b.step(4, DOWN);
        b.dismiss();
        assert_eq!(b.step(4, None), None);
    }
}

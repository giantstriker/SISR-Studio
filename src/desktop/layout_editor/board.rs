use super::*;
use std::f32::consts::TAU;

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Ring,
    Grid,
    Bar,
}
pub(super) struct Board {
    pub(super) index: usize,
    pub(super) sources: Vec<String>,
    shape: Shape,
    n: usize,
    center: bool,
    dead: f32,
    art: Option<slint::Image>,
    highlights: Vec<(i32, i32, slint::Image)>,
    names: Vec<String>,
    icons: Option<Vec<Option<slint::Image>>>,
}
impl Board {
    pub(super) fn new(index: usize, g: &Entry, entries: &[(usize, &Entry)]) -> Option<Self> {
        let center = entries.last()?.0 == 20;
        let n = entries.len() - usize::from(center);
        let shape = match g.text("mode") {
            "radial_menu" => Shape::Ring,
            "touch_menu" => Shape::Grid,
            _ => Shape::Bar,
        };
        if n == 0 || n > 20 || (center && shape != Shape::Ring) {
            return None;
        }
        let dead = g
            .get("settings")
            .and_then(|s| s.text("touchmenu_inner_deadzone").parse::<i32>().ok())
            .map_or(0.2, |d| d.clamp(0, 32767) as f32 / 32767.);
        let names = entries
            .iter()
            .map(|(_, slot)| {
                slot.get("activators")
                    .into_iter()
                    .flat_map(|a| &a.children)
                    .filter_map(|a| a.get("bindings"))
                    .flat_map(crate::profile::real_bindings)
                    .filter_map(|b| b.value.as_deref())
                    .filter_map(|s| s.split(',').nth(2))
                    .map(str::trim)
                    .find(|s| !s.is_empty())
                    .unwrap_or_default()
                    .to_owned()
            })
            .collect();
        let mut b = Self {
            index,
            shape,
            n,
            center,
            dead,
            sources: vec![],
            art: None,
            highlights: Vec::new(),
            names,
            icons: None,
        };
        if shape == Shape::Ring {
            let mut buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(512, 512);
            // Rasterize once per edit. A stick motion only changes the visible
            // overlay. Crop each mask to its sector instead of caching 21 discs.
            let mut pixels = vec![Vec::new(); n + usize::from(center)];
            for (i, p) in buf.make_mut_slice().iter_mut().enumerate() {
                let x = (i % 512) as f32 - 255.5;
                let y = (i / 512) as f32 - 255.5;
                let r = x.hypot(y);
                let angle = x.atan2(-y) / TAU * n as f32 + 0.5;
                let a = angle.rem_euclid(1.);
                let sector = (angle.floor() as i32).rem_euclid(n as i32) as usize;
                let divider = n > 1 && a.min(1. - a) * TAU * r / (n as f32) < 1.5;
                if (61.0..253.0).contains(&r) && !divider {
                    pixels[sector].push(i);
                } else if center && r < 57.0 {
                    pixels[n].push(i);
                }
                let c = if r > 255. {
                    [0; 4]
                } else if (r - 255. * dead).abs() < 1. || r > 253. {
                    [90, 170, 212, 255]
                } else if center && (r - 58.).abs() < 1.5 {
                    [90, 170, 212, 255]
                } else if r < 60. || divider {
                    [17, 26, 37, 255]
                } else if r < 255. * dead {
                    [27, 39, 54, 255]
                } else {
                    [37, 65, 88, 255]
                };
                *p = c.into();
            }
            for indices in pixels {
                let x0 = indices.iter().map(|i| i % 512).min()?;
                let x1 = indices.iter().map(|i| i % 512).max()?;
                let y0 = indices.first()? / 512;
                let y1 = indices.last()? / 512;
                let w = x1 - x0 + 1;
                let mut mask = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(
                    w as u32,
                    (y1 - y0 + 1) as u32,
                );
                let dst = mask.make_mut_slice();
                for i in indices {
                    dst[(i / 512 - y0) * w + (i % 512 - x0)] = [13, 139, 203, 235].into();
                }
                b.highlights
                    .push((x0 as i32, y0 as i32, slint::Image::from_rgba8(mask)));
            }
            b.art = Some(slint::Image::from_rgba8(buf));
        }
        Some(b)
    }
    fn position(&self, axes: [i16; 4], touch: [(bool, f32, f32); 2]) -> Option<(f32, f32)> {
        let bound = |key: &str| self.sources.iter().any(|s| s == key);
        let unbound = self.sources.is_empty();
        for (down, x, y) in touch {
            if !down {
                continue;
            }
            if bound("center_trackpad") || (unbound && self.shape != Shape::Ring) {
                return Some((x, y));
            }
            if x < 0.5 && bound("left_trackpad") {
                return Some((x * 2., y));
            }
            if x >= 0.5 && bound("right_trackpad") {
                return Some((x * 2. - 1., y));
            }
        }
        let [lx, ly, rx, ry] = axes.map(|a| a as f32 / 32768.);
        let fallback = unbound && self.shape == Shape::Ring;
        [(lx, ly, "joystick"), (rx, ry, "right_joystick")]
            .into_iter()
            .filter(|(x, y, key)| (fallback || bound(key)) && x.hypot(*y) > 0.10)
            .max_by(|a, b| a.0.hypot(a.1).total_cmp(&b.0.hypot(b.1)))
            .map(|(x, y, _)| (0.5 + x / 2., 0.5 + y / 2.))
    }
    fn cols(&self) -> usize {
        if self.shape == Shape::Bar {
            self.n
        } else {
            (self.n as f32).sqrt().ceil() as usize
        }
    }
    fn hit(&self, x: f32, y: f32, live: bool) -> Option<usize> {
        if !(0.0..=1.).contains(&x) || !(0.0..=1.).contains(&y) {
            return None;
        }
        if self.shape == Shape::Ring {
            let (dx, dy) = (2. * x - 1., 2. * y - 1.);
            let r = dx.hypot(dy);
            if !live && r > 1. {
                return None;
            }
            if r < if live { self.dead } else { 0.235 } {
                return self.center.then_some(self.n);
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
    pub(super) fn gesture(&self, s: &str) -> Option<(usize, usize)> {
        let mut values = s
            .split(':')
            .map(|v| v.parse::<i32>().ok().map(|n| n as f32 / 10000.));
        let mut next = || self.hit(values.next()??, values.next()??, false);
        Some((next()?, next()?))
    }
    pub(super) fn draw(&self, f: &mut Frame, items: &[Row], x: i32, y: i32, w: i32, h: i32) {
        f.boxy(x, y, w, h, BASE);
        let hint = f.text(
            x + 6,
            y + 2,
            w - 12,
            24,
            "单击编辑 · 拖动交换位置",
            12,
            CYAN,
        );
        hint.align = 1;
        hint.kind = 25;
        hint.seq = if self.center { self.n as i32 + 1 } else { 0 };
        let bar = self.shape == Shape::Bar;
        let size = (w - 24).min(h - 58);
        let (bw, bh) = if bar { (w - 20, 84) } else { (size, size) };
        let (x, y) = (x + (w - bw) / 2, y + (h - bh) / 2);
        if let Some(pic) = &self.art {
            let t = f.tile(x, y, bw, bh, 0);
            t.kind = 1;
            t.photo = pic.clone();
            let scale = |v: i32| (v * size + 256) / 512;
            for (i, (dx, dy, image)) in self.highlights.iter().enumerate() {
                let extent = image.size();
                let t = f.tile(
                    x + scale(*dx),
                    y + scale(*dy),
                    scale(extent.width as i32),
                    scale(extent.height as i32),
                    0,
                );
                t.kind = 24;
                t.seq = i as i32 + 1;
                t.photo = image.clone();
            }
        }
        for (i, item) in items
            .iter()
            .take(self.n + usize::from(self.center))
            .enumerate()
        {
            let (cx, cy, cw, ch) = if self.shape == Shape::Ring {
                if i == self.n {
                    (bw / 2, bh / 2, size / 5, 42)
                } else {
                    let a = TAU * i as f32 / self.n as f32;
                    let r = size as f32 * 0.36;
                    (
                        bw / 2 + (r * a.sin()) as i32,
                        bh / 2 - (r * a.cos()) as i32,
                        ((TAU * r / self.n as f32) as i32 - 5).clamp(30, size / 4),
                        (size / 8).min(44),
                    )
                }
            } else {
                let cols = self.cols();
                let row = i / cols;
                let width = bw / (cols.min(self.n - row * cols) as i32);
                let height = bh / self.n.div_ceil(cols) as i32;
                (
                    (i % cols) as i32 * width + width / 2,
                    row as i32 * height + height / 2,
                    width - 4,
                    height - 4,
                )
            };
            let (lx, ly) = (x + cx - cw / 2, y + cy - ch / 2);
            if self.shape != Shape::Ring {
                let t = f.boxy(lx, ly, cw, ch, SURF);
                t.kind = 22;
                t.seq = i as i32 + 1;
            }
            let label = if i == self.n {
                "◎".into()
            } else {
                (i + 1).to_string()
            };
            if let Some(pic) = self
                .icons
                .as_ref()
                .and_then(|v| v.get(i))
                .and_then(Option::as_ref)
            {
                let t = f.tile(lx + 1, ly + 1, cw - 2, ch / 2 - 1, 0);
                t.kind = 1;
                t.photo = pic.clone();
            } else {
                let t = f.text(lx, ly, cw, ch / 2, label, 12, WHITE);
                t.align = 1;
                t.bold = true;
            }
            let t = f.text(lx + 2, ly + ch / 2, cw - 4, ch / 2, &item.note, 11, INK);
            t.align = 1;
            t.verbatim = true;
        }
        let t = f.tile(x, y, bw, bh, 0);
        t.kind = 23;
        t.seq = if self.center { self.n as i32 + 1 } else { 0 };
        t.action = "le:board".into();
    }
}
impl Desk {
    pub(in crate::desktop) fn board_hit(&self, x: f32, y: f32) -> i32 {
        self.layout
            .as_ref().or(self.menu_panel.as_ref())
            .and_then(|p| p.list.board.as_ref())
            .and_then(|b| b.hit(x, y, false))
            .map_or(0, |i| i as i32 + 1)
    }
    pub(in crate::desktop) fn prepare_board_icons(&mut self) {
        if let Some(b) = self.layout.as_mut().or(self.menu_panel.as_mut()).and_then(|p| p.list.board.as_mut())
            && b.icons.is_none()
        {
            let steam = self.settings.active_steam();
            b.icons = Some(b.names.iter().map(|s| icons::preview(steam, s)).collect());
        }
    }
    pub(crate) fn menu_preview(&self, u: &Studio) {
        let Some(b) = self.layout.as_ref().or(self.menu_panel.as_ref()).and_then(|p| p.list.board.as_ref()) else {
            return;
        };
        let axes = crate::detection::read(u.get_virtual_model()).axes;
        let point = b.position(
            axes,
            [
                (u.get_touch_down(), u.get_touch_x(), u.get_touch_y()),
                (u.get_touch_down2(), u.get_touch_x2(), u.get_touch_y2()),
            ],
        );
        let (x, y) = point.unwrap_or((-1., -1.));
        if u.get_menu_px() != x {
            u.set_menu_px(x)
        }
        if u.get_menu_py() != y {
            u.set_menu_py(y)
        }
        let slot = point
            .and_then(|(x, y)| b.hit(x, y, true))
            .map_or(0, |i| i as i32 + 1);
        if u.get_menu_slot() != slot {
            u.set_menu_slot(slot)
        }
    }
}
#[test]
fn slot_geometry() {
    for (shape, n, last) in [
        (Shape::Ring, 4, 1),
        (Shape::Grid, 7, 6),
        (Shape::Bar, 16, 15),
    ] {
        let mut b = Board {
            index: 0,
            shape,
            n,
            center: true,
            dead: 0.2,
            sources: vec![],
            art: None,
            highlights: Vec::new(),
            names: vec![],
            icons: None,
        };
        assert_eq!(
            b.hit(1., if shape == Shape::Ring { 0.5 } else { 1. }, false),
            Some(last)
        );
        assert_eq!(b.hit(-1., 0., false), None);
        b.sources.push("left_trackpad".into());
        assert_eq!(b.position([32767; 4], [(false, 0., 0.); 2]), None);
        assert_eq!(b.position([32767; 4], [(true, 0.75, 0.); 2]), None);
        assert_eq!(
            b.position([0; 4], [(true, 0.25, 0.75); 2]),
            Some((0.5, 0.75))
        );
        if shape == Shape::Ring {
            assert_eq!(b.gesture("5000:1000:5000:9000"), Some((0, 2)));
            assert_eq!(b.hit(0.5, 0.5, true), Some(4));
        }
    }
}

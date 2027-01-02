//! Active mode shifts belong to their physical controls. Keep a second set
//! of hit targets outside the case and route it to the shifted group only.
use super::*;

pub(in crate::desktop) struct Diagram<'a> {
    items: &'a [Shift],
    pub(in crate::desktop) above: i32,
    pub(in crate::desktop) below: i32,
}
type Point = (i32, i32);

fn upper(src: &str) -> bool {
    src.ends_with("_trigger") || src.ends_with("_trackpad")
}

impl<'a> Diagram<'a> {
    pub(in crate::desktop) fn new(items: &'a [Shift], height: i32) -> Self {
        let size = if height < 420 {
            87
        } else if height < 500 {
            97
        } else {
            111
        };
        let above = if items.iter().any(|a| a.source.ends_with("_trackpad")) {
            75
        } else if items.iter().any(|a| upper(&a.source)) {
            62
        } else {
            0
        };
        let below = if items.iter().any(|a| !upper(&a.source)) {
            size
        } else {
            0
        };
        Self {
            items,
            above,
            below,
        }
    }

    // The shoulder keys stop shrinking at 19px. Include that minimum in
    // the fit so small windows never place a duplicate on top of an LT/RT.
    pub(in crate::desktop) fn fit(&self, mode: i32, ideal: f64, y: i32, h: i32) -> (f64, i32) {
        if self.items.is_empty() {
            return (ideal, y + 1 + (h + 36) / 2);
        }
        let height = h - self.above - self.below;
        let foot = 0.448 * pad_art_height(mode) as f64 - 126.;
        let scale = ideal
            .min((height - 53).max(1) as f64 / (126. + foot))
            .min((height - 10).max(1) as f64 / (174. + foot));
        let head = if scale < 0.85 {
            (126. * scale).round() as i32 + 2 * ((23. * scale).round() as i32).max(19) + 5
        } else {
            (166. * scale).round() as i32 + ((23. * scale).round() as i32) / 2 + 1
        };
        let base = (foot * scale).round() as i32;
        (scale, y + self.above + head + (height - head - base) / 2)
    }

    pub(in crate::desktop) fn draw(
        &self,
        f: &mut Frame,
        u: &Studio,
        rect: (i32, i32, i32, i32),
        controls: std::ops::Range<usize>,
        gyro: Point,
        chosen: Option<(&str, usize)>,
    ) {
        if self.items.is_empty() {
            return;
        }
        let pad = input_mode(u);
        let (left, top, w, bottom) = rect;
        let cx = left + w / 2;
        // Use the live diagram rectangles, so none of the copies depend on
        // a PS-specific scale or the selected virtual output.
        let key = |id: i32| {
            f.v[controls.clone()]
                .iter()
                .find(|t| t.pad == id)
                .map(|t| (t.x + t.w / 2, t.y + t.h / 2))
        };
        let trigger = |id: i32| {
            f.v[controls.clone()]
                .iter()
                .find(|t| t.pad == id)
                .map(|t| (t.x + t.w / 2, t.y))
        };
        let point = |id: i32| key(id).unwrap_or((cx, (top + bottom) / 2));
        let face = (
            point(0).0,
            point(0).1 + point(0).1.abs_diff(point(1).1) as i32 / 6,
        );
        let dpad = (point(12).0, point(12).1);
        let touch = |side: i32| {
            f.v[controls.clone()]
                .iter()
                .find(|t| (t.kind == 13 && t.seq == side)
                    || (is_gordon(u) && ((side == 0 && t.action == "qpad")
                        || (side == 2 && t.action == "pad:17"))))
                .map_or((cx + (side - 1) * 35, point(4).1), |t| (t.x + t.w / 2, t.y))
        };
        let mut above = Vec::with_capacity(5);
        let mut below = Vec::with_capacity(6);
        for item in self.items {
            let src = item.source.as_str();
            let line = if upper(src) { &mut above } else { &mut below };
            if line
                .iter()
                .any(|&(_, _, s): &(Point, i32, &Shift)| s.source == src)
            {
                continue;
            }
            let (anchor, desired) = match src {
                "left_trigger" => {
                    let pt = trigger(15).unwrap_or(point(15));
                    (pt, pt.0)
                }
                "right_trigger" => {
                    let pt = trigger(16).unwrap_or(point(16));
                    (pt, pt.0)
                }
                "left_trackpad" => (touch(0), cx - 84),
                "center_trackpad" => (touch(1), cx),
                "right_trackpad" => (touch(2), cx + 84),
                "dpad" => (dpad, cx + (dpad.0 - cx) * 7 / 4),
                "button_diamond" => (face, cx + (face.0 - cx) * 7 / 4),
                "joystick" => (point(7), cx + (point(7).0 - cx) * 5 / 4),
                "right_joystick" => (point(8), cx + (point(8).0 - cx) * 5 / 4),
                "gyro" => (gyro, cx + (gyro.0 - cx) * 8 / 5),
                "left_gyro" => ((2 * cx - gyro.0, gyro.1), cx - (gyro.0 - cx) * 8 / 5),
                _ => continue,
            };
            line.push((anchor, desired, item));
        }
        // Alternate wires go underneath all of the controls. They are
        // decorative only and must never capture input or appear in hit tests.
        let start = f.v.len();
        let mut nodes = vec![];
        for (upper, slots) in [(true, &mut above), (false, &mut below)] {
            if slots.is_empty() {
                continue;
            }
            slots.sort_by_key(|s| s.0.0);
            let size = if upper { self.above } else { self.below };
            let step = ((w - 20) / slots.len() as i32).min(if upper { 94 } else { 112 });
            let gap = step - 7;
            let centers = spread(slots.iter().map(|s| s.1), left + 10, left + w - 10, step);
            for ((anchor, _, item), xp) in slots.iter().zip(centers) {
                let h = size - 31;
                let yp = if upper {
                    top + 25 + h / 2
                } else {
                    bottom - 24 - h / 2
                };
                let badge_y = if upper { top + 2 } else { bottom - 20 };
                let focused = chosen
                    .filter(|(name, _)| *name == item.source)
                    .map(|(_, part)| part);
                let dy = if upper { 1 } else { -1 };
                let end = yp
                    + dy * (if item.source.ends_with("_trigger") {
                        12
                    } else {
                        h.min(gap) / 2
                    });
                // Keep the face-button connector clear of the gyro icon.
                // A short vertical run also anchors the line unambiguously
                // when both groups use the same modifier.
                if item.source == "button_diamond"
                    && anchor.0 < gyro.0
                    && xp > anchor.0
                    && gyro.1 < end
                {
                    let past_gyro =
                        (gyro.1 + ((gyro.0 - anchor.0) * 3 / 4).clamp(12, 26)).min(end - 3);
                    if past_gyro > anchor.1 {
                        segment(f, *anchor, (anchor.0, past_gyro), focused.is_some());
                        segment(f, (anchor.0, past_gyro), (xp, end), focused.is_some());
                        endpoints(f, *anchor, (xp, end), focused.is_some());
                    } else {
                        wire(f, *anchor, (xp, end), focused.is_some());
                    }
                } else {
                    wire(f, *anchor, (xp, end), focused.is_some());
                }
                nodes.push((*item, xp, yp, h, gap, badge_y, focused));
            }
        }
        for (item, x, y, h, w, by, selected) in nodes {
            let mask = item.modifiers.iter().fold(0, |bits, name| bits | crate::pads::shift_bit(name));
            for t in &mut f.v[controls.clone()] {
                let source = if t.kind == 13 {
                    match t.seq { 0 => "left_trackpad", 2 => "right_trackpad", _ => "center_trackpad" }
                } else {
                    match t.pad {
                        0..=3 => "button_diamond",
                        7 => "joystick",
                        8 => "right_joystick",
                        11..=14 => "dpad",
                        15 => "left_trigger",
                        16 => "right_trigger",
                        _ => continue,
                    }
                };
                if source == item.source { t.shift_mask = mask; }
            }
            let first = f.v.len();
            controls_for(f, pad, item, (x, y, w, h), selected);
            for t in &mut f.v[first..] {
                t.shift_copy = true;
                t.shift_mask = mask;
            }
            let mut name = view::badge(pad, item);
            if item.source.ends_with("gyro") && self.items.iter().any(|s| s.source == "left_gyro") {
                let title = if item.source == "left_gyro" { "L" } else { "R" };
                name = format!("{title} · {name}");
            }
            let width = ((name.chars().count() as i32) * 10 + 28).clamp(42, w);
            let b = f.btn(
                x - width / 2,
                by,
                width,
                19,
                name,
                format!("shift:open:{}", item.source),
                if selected.is_some() { BLUE } else { 0x1c3346 },
            );
            b.ink = col(if selected.is_some() { WHITE } else { CYAN });
            b.edge = col(if selected.is_some() { CYAN } else { 0x365a72 });
            let units: usize = b
                .label
                .chars()
                .map(|c| if c.is_ascii() { 1 } else { 2 })
                .sum();
            b.font = if units as i32 * 6 > width - 6 { 10 } else { 11 };
            b.bold = true;
            b.verbatim = true;
            b.radius = 9;
        }
        // All normal pad controls and their leads remain on top of the
        // connectors. Only decorations occupy the space between the two.
        let count = f.v.len() - start;
        f.v[controls.start..].rotate_right(count);
    }
}

// The center of a crowded run should not drift towards either shoulder.
fn spread(desired: impl Iterator<Item = i32>, left: i32, right: i32, step: i32) -> Vec<i32> {
    spaced_positions(
        desired.collect(),
        step,
        left + step / 2,
        right - (step + 1) / 2,
    )
}

fn wire(f: &mut Frame, start: Point, end: Point, focused: bool) {
    segment(f, start, end, focused);
    endpoints(f, start, end, focused);
}

fn segment(f: &mut Frame, (x, y): Point, (a, b): Point, focused: bool) {
    let ink = if focused { CYAN } else { BLUE };
    if (x - a).abs() <= 1 {
        f.tile(x - 1, b.min(y), 2, (b - y).abs(), ink);
    } else {
        f.line(x, y, a, b, true);
        if let Some(line) = f.v.last_mut() {
            line.ink = col(ink);
            line.seq = 1;
        }
    }
}

fn endpoints(f: &mut Frame, start: Point, end: Point, focused: bool) {
    let ink = if focused { CYAN } else { BLUE };
    for (px, py) in [start, end] {
        f.tile(px - 2, py - 2, 5, 5, ink).radius = 3;
    }
}

fn controls_for(
    f: &mut Frame,
    pad: i32,
    item: &Shift,
    (x, y, w, h): (i32, i32, i32, i32),
    selected: Option<usize>,
) {
    let source = item.source.as_str();
    let face = source == "button_diamond";
    let four = matches!(
        item.mode.as_str(),
        "four_buttons" | "buttons" | "dpad" | "2dscroll"
    );
    let input = format!("shift:input:{source}");
    let open = format!("shift:open:{source}");
    let direct = item.menu.is_none();
    let side = h.min(w);
    let bg = if selected.is_some() { BLUE } else { 0x1c2c3c };
    let outline = if selected.is_some() { CYAN } else { 0x61839e };
    if matches!(source, "joystick" | "right_joystick") {
        let a = f.btn(
            x - side / 2,
            y - side / 2,
            side,
            side,
            "",
            if direct { input } else { open },
            0,
        );
        a.kind = 9;
        a.seq = 1;
        a.pad = if source == "joystick" { 7 } else { 8 };
        a.selected_part = selected.map_or(-1, |n| n as i32);
        a.radius = side / 2;
        return;
    }
    if source.ends_with("_trigger") {
        let width = w.min(66);
        let id = if source == "left_trigger" { 15 } else { 16 };
        let t = f.btn(
            x - width / 2,
            y - 12,
            width,
            24,
            glyph(pad, id),
            if direct { input } else { open },
            bg,
        );
        t.pad = id as i32;
        t.edge = col(outline);
        t.font = 12;
        t.bold = true;
        t.radius = 5;
        return;
    }
    if face || source == "dpad" || (four && direct) {
        // Physical lettering follows the controller in hand. For converted
        // modes the editor resolves each position using its target behavior.
        let shapes =
            face || (source != "dpad" && matches!(item.mode.as_str(), "four_buttons" | "buttons"));
        let keys = if shapes {
            [3, 0, 2, 1]
        } else {
            [11, 12, 13, 14]
        };
        let size = (side / 3).min(26);
        let gap = (side - size) / 2;
        f.tile(x - side / 2, y - side / 2, side, side, 0x111e2b)
            .radius = side / 2;
        if source.ends_with("gyro") {
            let icon = f.btn(x - size / 2, y - size / 2, size, size, "", &open, 0x1c3346);
            icon.radius = size / 2;
            icon.edge = col(0x547699);
            icon.kind = 7;
        }
        for (i, (dx, dy)) in [(0, -1), (0, 1), (-1, 0), (1, 0)].into_iter().enumerate() {
            let active = selected == Some(i + 1);
            let target = if direct && four {
                format!("{input}:{}", i + 1)
            } else if direct && item.mode == "single_button" {
                input.clone()
            } else {
                open.clone()
            };
            let t = f.btn(
                x + dx * gap - size / 2,
                y + dy * gap - size / 2,
                size,
                size,
                glyph(pad, keys[i]),
                target,
                if active { BLUE } else { 0x223245 },
            );
            // Only physical button clusters share the main diagram's input IDs.
            // A touchpad or gyro in d-pad mode must not light up on a real d-pad press.
            if face || source == "dpad" {
                t.pad = keys[i] as i32;
            }
            t.radius = if shapes { size / 2 } else { 4 };
            t.font = if pad == 1 && shapes {
                (size - 2).clamp(12, 18)
            } else {
                (size - 5).clamp(10, 14)
            };
            t.bold = true;
            t.edge = col(if active { CYAN } else { 0x6283a1 });
            t.ink = col(if !active && shapes && pad == 1 {
                [0x76dfd2, 0x85c8ff, 0xf8aee7, 0xfa9b9b][i]
            } else {
                WHITE
            });
            t.help_key = format!("shift:input:{source}:{}",i+1).into();
        }
    } else if source.ends_with("_trackpad") {
        let width = w.min(84);
        let caption = match source {
            "left_trackpad" => tr("左"),
            "right_trackpad" => tr("右"),
            _ => tr("整板"),
        };
        let b = f.btn(
            x - width / 2,
            y - h / 2,
            width,
            h,
            caption,
            if direct { input } else { open },
            bg,
        );
        b.kind = 13;
        b.seq = match source {
            "left_trackpad" => 0,
            "right_trackpad" => 2,
            _ => 1,
        };
        b.font = 12;
        b.radius = 6;
        b.edge = col(outline);
    } else {
        let size = side.min(45);
        let a = f.btn(x - size / 2, y - size / 2, size, size, "", open, bg);
        a.kind = 7;
        a.radius = size / 2;
        a.edge = col(outline);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_shift_buttons_remain_inside_their_band() {
        for width in [496, 592, 776, 931, 1200, 2048] {
            for n in 1..=6 {
                let step = ((width - 20) / n).min(112);
                for dx in [-99, width / 2, width + 99] {
                    let centers = spread((0..n).map(|i| dx + i * 4), 10, width - 10, step);
                    assert!(centers[0] - step / 2 >= 10);
                    assert!(centers.last().unwrap() + (step + 1) / 2 <= width - 10);
                    assert!(centers.windows(2).all(|xs| xs[1] - xs[0] >= step));
                }
            }
        }
    }
}

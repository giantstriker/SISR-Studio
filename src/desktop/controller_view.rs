use super::*;

// The diagram has 90px per callout, or 64px beside the "+N" badge.
// The full coordinates stay visible in the quick panel and edit dialog.
fn compact_mouse_label(label: String, badge: bool) -> String {
    for (name, short) in [("鼠标定位", "定位"), ("鼠标偏移", "偏移")] {
        let Some(pair) = label.strip_prefix(name)
            .and_then(|s| s.strip_prefix(" ("))
            .and_then(|s| s.strip_suffix(')')) else { continue };
        let Ok((x, y)) = picker::mouse_pair(pair) else { continue };
        let coords = format!("{x},{y}");
        if !badge && coords.len() <= 8 {
            return format!("{short} {coords}");
        }
        return name.into();
    }
    label
}

impl Desk {
    pub(super) fn artwork(&self, mode: usize, width: u32) -> Image {
        let original = &self.art[mode];
        if width == 0 || width >= original.size().width {
            return original.clone();
        }
        let mut cache = self.scaled.borrow_mut();
        if let Some((last, buffer)) = &cache[mode] {
            if width == *last {
                return buffer.clone();
            }
        }
        let Some(src) = original.to_rgba8_premultiplied() else {
            return original.clone();
        };
        let sw = src.width() as usize;
        let sh = src.height() as usize;
        let dw = width as usize;
        let dh = ((sh * dw + sw / 2) / sw).max(1);
        let mut result = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(width, dh as u32);
        let bytes = src.as_bytes();
        let out = result.make_mut_bytes();
        for y in 0..dh {
            let (top, bottom) = (y * sh, (y + 1) * sh);
            for x in 0..dw {
                let (left, right) = (x * sw, (x + 1) * sw);
                let mut sum = [0usize; 4];
                for v in top / dh..bottom.div_ceil(dh) {
                    let wy = bottom.min((v + 1) * dh) - top.max(v * dh);
                    for u in left / dw..right.div_ceil(dw) {
                        let weight = wy * (right.min((u + 1) * dw) - left.max(u * dw));
                        for i in 0..4 {
                            sum[i] += weight * bytes[4 * (v * sw + u) + i] as usize;
                        }
                    }
                }
                for i in 0..4 {
                    out[4 * (y * dw + x) + i] = ((sum[i] + sw * sh / 2) / (sw * sh)) as u8;
                }
            }
        }
        let image = Image::from_rgba8_premultiplied(result);
        cache[mode] = Some((width, image.clone()));
        image
    }
    pub(super) fn overview(&self, f: &mut Frame, u: &Studio, profile: &Profile) {
        let mode = display_mode(u);
        let input = u.get_input_name();
        let quick = !input.is_empty();
        let w = f.w - 189 - if quick { 435 } else { 0 };
        let h = f.h - 192;
        let cx = 189 + w / 2;
        let cy = 98 + h / 2;
        let reference = w + if quick { 96 } else { 0 };
        let avail = reference - 2 * (reference * 16 / 100).clamp(94, 146);
        let scale = (avail as f64 / 560.)
            .min((h - 28) as f64 / 380.)
            .clamp(0.42, 1.35)
            * 0.8;
        let scale = scale.min(((w - 264) as f64 / 560.).max(0.40));
        let px = |a: f64| cx + ((a - 280.) * scale).round() as i32;
        let py = |a: f64| cy + ((a - 190.) * scale).round() as i32;
        let sx = |n: i32| px(56. + 0.448 * n as f64);
        let sy = |n: i32| py(64. + 0.448 * n as f64);
        let p = pad_points(mode);
        f.tile(189, 97, w, h, 0).action = "closequick".into();
        f.tile(189, 97, w, h, 0).kind = 2;
        let t = f.tile(
            sx(0),
            sy(0),
            sx(1000) - sx(0),
            sy(pad_art_height(mode)) - sy(0),
            0,
        );
        t.kind = 1;
        t.photo = self.artwork(
            mode as usize,
            (t.w as f32 * u.window().scale_factor()).round() as u32,
        );
        let mut points = vec![];
        // A single circular hit surface per stick. Direction labels use
        // the midpoint of the four annular sectors as their leader anchors.
        let radius = (([34., 38., 41.][mode as usize] * scale).round() as i32).max(18);
        let distance = (radius as f32 * 0.77).round() as i32;
        let pad_start = f.v.len();
        for (i, name) in NAMES.iter().enumerate() {
            if i == 17 && mode != 1 {
                continue;
            }
            let shoulder = matches!(i, 9 | 10 | 15 | 16);
            let dir = i >= stick::FIRST;
            let axis = i.saturating_sub(stick::FIRST);
            let (x, y) = match i {
                stick::FIRST.. => {
                    let center = p[7 + axis / 4];
                    let (dx, dy) = [(0, -1), (0, 1), (-1, 0), (1, 0)][axis % 4];
                    (sx(center.0) + dx * distance, sy(center.1) + dy * distance)
                }
                0..=8 => (sx(p[i].0), sy(p[i].1)),
                11..=14 => (
                    sx(p[9].0 + [0, 0, -48, 48][i - 11]),
                    sy(p[9].1 + [-48, 48, 0, 0][i - 11]),
                ),
                17 => (sx(500), sy(126)),
                _ => (
                    px(if i == 9 || i == 15 { 158. } else { 402. }),
                    py(if i < 11 { 51. } else { 24. }),
                ),
            };
            let selected = input == *name;
            let stick_center = matches!(i, 7 | 8);
            let (ww, hh) = if stick_center {
                (2 * radius, 2 * radius)
            } else if shoulder {
                ((74. * scale).round() as i32, (23. * scale).round() as i32)
            } else if i == 17 {
                (sx(332) - sx(0), sy(190) - sy(0))
            } else {
                let s = ((if (11..15).contains(&i) { 21. } else { 29. }) * scale).round() as i32;
                (s, s)
            };
            if !dir {
                let bx = x - ww / 2;
                let bw = ww;
                if i == 17 {
                    for (zone, (group, action, caption)) in [
                        ("左触控板", "qpad", "左"),
                        ("中触控板", "qcenter", "中 · 整板"),
                        ("触控板", "pad:17", "右"),
                    ].into_iter().enumerate() {
                        // Steam's center source spans the entire surface. Its strip is
                        // an editor target, not a third range of physical X values.
                        let strip = (hh / 3).max(15);
                        let (from, to, top, height) = match zone {
                            0 => (bx, x, y - hh / 2, hh - strip),
                            1 => (bx, bx + ww, y - hh / 2 + hh - strip, strip),
                            _ => (x, bx + ww, y - hh / 2, hh - strip),
                        };
                        let active = behavior::source(&input) == Some(group);
                        let tile = f.btn(from, top, to - from, height,
                            caption, action, if active { 0x402688bd } else { 0x330d1723 });
                        tile.kind = 13;
                        tile.seq = zone as i32;
                        tile.font = 11;
                        tile.radius = 3;
                        tile.ink = col(if active { WHITE } else { 0x91a9bd });
                        tile.edge = col(if active { BLUE } else { 0x524e718a });
                        let outputs = u.get_rows().iter()
                            .filter(|r| behavior::source(&r.source) == Some(group))
                            .map(|r| output(&r.output)).collect::<Vec<_>>();
                        if let Some(first) = outputs.first() {
                            points.push((zone != 0, top + height / 2, if zone == 0 { from } else { to },
                                if zone == 1 { usize::MAX } else { i }, first.clone(), outputs.len(), active));
                        }
                    }
                    continue;
                }
                let t = f.btn(
                    bx,
                    y - hh / 2,
                    bw,
                    hh,
                    if shoulder { glyph(mode, i) } else { "" },
                    format!("pad:{i}"),
                    if selected {
                        0x9931a8ff
                    } else if shoulder {
                        0x272d36
                    } else {
                        0
                    },
                );
                t.radius = if shoulder { 5 } else { ww / 2 };
                t.pad = i as i32;
                t.font = 12;
                t.bold = true;
                t.edge = col(if selected {
                    BLUE
                } else if shoulder {
                    0x434b56
                } else {
                    0
                });
                if stick_center {
                    t.kind = 9;
                    t.edge = col(0);
                    t.bg = col(0);
                    t.selected_part = if selected {
                        0
                    } else {
                        stick::index(&input)
                            .filter(|d| d / 4 == i - 7)
                            .map_or(-1, |d| (d % 4 + 1) as i32)
                    };
                }
            }
            let outs = u
                .get_rows()
                .iter()
                .filter(|r| r.source == *name)
                .map(|r| output(&r.output))
                .collect::<Vec<_>>();
            if let Some(first) = outs.first() {
                points.push((
                    x > cx || i == 17,
                    y,
                    x,
                    i,
                    first.clone(),
                    outs.len(),
                    selected,
                ));
            }
        }
        let pad_end = f.v.len();
        // Leave space around the outer button when routing the inner button.
        // Only move the wire. The physical hit targets stay at their artwork coordinates.
        let offset = |i: usize| match i {
            17 => -((14. * scale).round() as i32),
            14 => ((14. * scale).round() as i32).max(6),
            2 => -((18. * scale).round() as i32).max(7),
            5 if mode == 1 => -distance / 2,
            _ => 0,
        };
        points.sort_by_key(|a| (a.0, a.1 + offset(a.3), a.2));
        for right in [false, true] {
            let side: Vec<_> = points.iter().filter(|p| p.0 == right).collect();
            if side.is_empty() { continue; }
            let ex = if right { 189 + w - 130 } else { 319 };
            let sign = if right { 1 } else { -1 };
            let lanes = leader_rows(side.iter().map(|p| p.1 + offset(p.3)).collect(), 6, f.h);
            let labels = leader_rows(lanes.clone(), 33, f.h);
            let rail = side.iter().zip(&lanes)
                .map(|(p, y)| ((p.2 - ex).abs() - (p.1 - y).abs() - 3).max(1))
                .min().unwrap().min(82);
            for ((point, lane), ey) in side.into_iter().zip(lanes).zip(labels) {
            let (_, y, x, i, label, count, selected) = point.clone();
            let lx = if right { ex } else { ex - 108 };
            let stub = (lane - y).abs().min(((ex - x).abs() - rail).max(0));
            let start = x + sign * stub;
            if lane != y && stub > 0 {
                f.line(x, y, start, lane, selected);
                f.v.last_mut().unwrap().seq = 1;
            }
            if lane == ey {
                f.tile(start.min(ex), lane, (ex - start).abs(), if selected { 2 } else { 1 },
                    if selected { BLUE } else { 0x65798d });
            } else {
                f.line(start, lane, ex, ey, selected);
                f.v.last_mut().unwrap().font = rail;
            }
            for (a, b) in [(x, y), (ex, ey)] {
                f.tile(a - 2, b - 2, 4, 4, if selected { BLUE } else { 0x8296a9 })
                    .radius = 2;
            }

            if selected {
                f.boxy(lx, ey - 14, 108, 28, 0x243548).edge = col(BLUE);
            }
            let n = if count > 1 { 26 } else { 0 };
            let label = compact_mouse_label(label, count > 1);
            let t = f.text(lx + 9, ey - 14, 90 - n, 28, label, 12, WHITE);
            t.align = if right { 0 } else { 2 };
            let action = if i == usize::MAX {
                "qcenter".to_owned()
            } else if i == 17 && !right {
                "qpad".to_owned()
            } else {
                format!("pad:{i}")
            };
            t.action = action.as_str().into();
            if count > 1 {
                f.btn(
                    lx + if right { 73 } else { 4 },
                    ey - 7,
                    26,
                    15,
                    format!("+{}", count - 1),
                    action,
                    0x10304a,
                )
                .ink = col(CYAN);
            }
        }
        }
        // Paint the hit areas over leader lines so that a lit direction stays legible.
        f.v[pad_start..].rotate_left(pad_end - pad_start);
        if mode != 0 || u.get_gyro_available() || crate::motion_ms::enabled() {
            let (gx, gy) = (px(452.), py(if mode == 1 { 264. } else { 297. }));
            let s = ((40. * scale).round() as i32).max(21);
            let a = f.btn(gx - s / 2, gy - s / 2, s, s, "", "quickgyro", 0x212b36);
            a.kind = 7;
            a.radius = s / 2;
            a.edge = col(if input == "陀螺仪" {
                WHITE
            } else {
                0x455360
            });
        }
        f.tile(189, f.h - 131, w, 30, BASE);
        f.tile(189, f.h - 131, w, 1, EDGE);
        let set = u
            .get_sets()
            .row_data(u.get_set_index() as usize)
            .unwrap_or_default();
        let num = u
            .get_rows()
            .iter()
            .map(|r| r.source)
            .collect::<std::collections::HashSet<_>>()
            .len();
        let total = 22
            + u.get_rows()
                .iter()
                .filter(|r| stick::index(&r.source).is_some())
                .map(|r| r.source)
                .collect::<std::collections::HashSet<_>>()
                .len();
        let base = (205
            + 55
            + set
                .chars()
                .map(|c| if c.is_ascii() { 7 } else { 12 })
                .sum::<i32>())
        .min(408);
        f.text(
            205,
            f.h - 131,
            base - 205,
            30,
            if u.get_layout_loaded() {format!("操作集 · {set}")}
            else if u.get_file().ends_with("（仅预览）") {format!("仅预览 · {set}")}
            else {"未加载布局".into()},
            12,
            WHITE,
        )
        .bold = true;
        f.text(
            base,
            f.h - 131,
            (189 + w - base - if quick { 10 } else { 330 }).min(450),
            30,
            format!("·  已绑定 {num} / {} 个按键", total.max(num)),
            11,
            DIM,
        );
        if !quick {
            f.text(
                f.w - 320,
                f.h - 131,
                304,
                30,
                "选择手柄按键或指令即可编辑  ·  Ctrl+S 保存",
                11,
                MUTED,
            )
            .align = 2;
        }
        for (row, offset) in [101, 65].into_iter().enumerate() {
            let line = f.tile(189, f.h - offset, w, 36, 0x131c27);
            line.kind = 10;
            line.seq = row as i32;
            f.tile(189, f.h - offset, w, 1, EDGE);
        }
        if quick {
            self.quick(f, u, profile);
        }
    }
}

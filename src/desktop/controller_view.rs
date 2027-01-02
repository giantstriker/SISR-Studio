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

// Anchor to the artwork, including when the mapping drawer changes its scale.
fn draw_guide_button(f: &mut Frame, (x, y): (i32, i32), scale: f64, mode: i32,
                     slot: u8, selected: bool, mapped: bool, ns_row: Option<(i32, i32, i32, i32)>) {
    let action = "source:PS / HOME";
    let size = 2 * ((19. * scale).round() as i32).clamp(14, 21);
    // Switch Home sits above the left edge of R3. Use the gap between the
    // D-pad and stick, including their minimum hit sizes at narrow widths.
    let (x, top, caption_y) = if let Some((left, right, row, bottom)) = ns_row {
        let top = if right - left >= size + 8 { row - size / 2 } else { bottom + 4 };
        ((left + right) / 2, top, (top + size + 2).max(bottom + 4))
    } else {
        let top = y + (16. * scale).ceil() as i32 + 6;
        (x, top, top + size + 2)
    };
    let title = if mode == 1 { "PS" } else { "主页" };
    let key = f.btn(x - size / 2, top, size, size, title, action, if selected { BLUE } else { KEY });
    // Use the physical Guide bit before GIH translates it to either Fn key.
    key.pad = 5;
    key.radius = size / 2;
    key.bold = true;
    key.font = if size < 34 { 11 } else { 13 };
    key.edge = col(if selected { WHITE } else if mapped { CYAN } else { EDGE });
    key.ink = col(if selected { WHITE } else { CYAN });
    let caption = match slot {
        1 => "独立映射 · 左 Fn",
        2 => "独立映射 · 右 Fn",
        _ if mapped => "等待分配 Fn",
        _ => "点击映射",
    };
    let label = f.text(x - 51, caption_y, 102, 16, caption, 11, if mapped { CYAN } else { INK });
    label.align = 1;
    label.action = action.into();
}

#[test]
fn guide_button_follows_the_artwork_and_opens_the_same_input() {
    for mode in 0..=2 {
        for scale in [0.42, 0.8, 1.08] {
            for (slot, expected) in [(0, "点击映射"), (1, "独立映射 · 左 Fn"), (2, "独立映射 · 右 Fn")] {
                let mut f = Frame { v: vec![], w: 960, h: 640 };
                draw_guide_button(&mut f, (317, 208), scale, mode, slot, slot == 2, slot != 0, None);
                let key = &f.v[0];
                assert_eq!(NAMES[key.pad as usize], "主键");
                assert_eq!(f.v[1].pad, -1);
                assert_eq!(key.w, key.h);
                assert_eq!(key.radius * 2, key.w);
                assert_eq!(key.x + key.radius, 317);
                assert!(key.y > 208 + (15. * scale) as i32);
                assert_eq!(f.v[1].label, expected);
                assert!(f.v.iter().all(|t| t.action == "source:PS / HOME"));
            }
        }
    }
}

#[test]
fn switch_home_hit_boxes_clear_stick_and_dpad_at_all_scales() {
    for step in 33..=108 {
        let scale = step as f64 / 100.;
        let mut f = Frame { v: vec![], w: 960, h: 640 };
        let row = switch_home_row(150, 150 + (285. * 0.448 * scale).round() as i32,
                                  210, (41. * scale).round().max(18.) as i32, scale);
        draw_guide_button(&mut f, (250, 140), scale, 2, 1, false, true, Some(row));
        for tile in &f.v {
            assert!(tile.y >= row.3 + 4 || (tile.x >= row.0 + 4 && tile.x + tile.w <= row.1 - 4));
            assert_eq!(tile.action, "source:PS / HOME");
        }
        assert!(f.v[1].y >= f.v[0].y + f.v[0].h);
    }
}

fn switch_home_row(dpad: i32, stick: i32, y: i32, radius: i32, scale: f64) -> (i32, i32, i32, i32) {
    let reach = (48. * 0.448 * scale).ceil() as i32 + (11. * scale).ceil().max(14.) as i32;
    (dpad + reach, stick - radius, y, y + radius.max(reach))
}

impl Desk {
    pub(super) fn artwork(&self, mode: usize, width: u32) -> Image {
        let original = &self.art[mode];
        if width == 0 || width >= original.size().width {
            return original.clone();
        }
        let mut cache = self.scaled.borrow_mut();
        // A panel and the normal window usually have different physical
        // widths. Retain both sizes across the placement transition.
        if let Some(i) = cache.iter().position(|(m, w, _)| *m == mode && *w == width) {
            let hit = cache.remove(i);
            let image = hit.2.clone();
            cache.push(hit);
            return image;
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
        const LIMIT: u64 = 6 * 1024 * 1024;
        let bytes = |im: &Image| {
            let size = im.size();
            4 * u64::from(size.width) * u64::from(size.height)
        };
        if bytes(&image) <= LIMIT {
            let mut size = bytes(&image) + cache.iter().map(|(_, _, im)| bytes(im)).sum::<u64>();
            while size > LIMIT || cache.len() >= 6 {
                size -= bytes(&cache.remove(0).2);
            }
            cache.push((mode, width, image.clone()));
        }
        image
    }
    pub(super) fn overview(&self, f: &mut Frame, u: &Studio, profile: &Profile) {
        let diagram_start = f.v.len();
        let mode = input_mode(u);
        let gordon = is_gordon(u);
        let target = output_mode(u);
        // These switches are not part of the front-face illustration.
        // Keep them accessible in either the main window or the overlay.
        use crate::controller::Controller;
        let guide_button = crate::hid::mapped::source_controller() == Some(Controller::Edge)
            && crate::guide_relay::eligible(crate::hid::winusb::physical_kind());
        let extra: &[&str] = match input_controller(u) {
            _ if guide_button => &[],
            _ if gordon => &["左背键", "右背键"],
            Some(Controller::Edge) => &["左背键", "右背键"],
            Some(Controller::Switch2) => &["左背键", "截屏键", "右背键"],
            Some(Controller::Switch) => &["截屏键"],
            _ => &[],
        };
        let input = u.get_input_name();
        let quick = !input.is_empty() || self.right_commands(u) || self.popup == "shift" || self.shift_docked();
        let w = f.w - 189 - if quick { 435 } else { 0 };
        let top = if !quick && u.get_panel_app() == 0 && u.get_first_visit() {
            guidance::welcome(f);
            205
        } else { 141 };
        let can_shift = u.get_layout_loaded() && (u.get_set_index() as usize) < profile.base_set_count();
        let items = if can_shift {
            profile.sets[u.get_set_index() as usize].shifts.as_slice()
        } else { &[] };
        let canvas_h = f.h - physical_picker::HEIGHT;
        let floor = canvas_h - 131 - if extra.is_empty() { 0 } else { 48 };
        let diagram = shift_view::Diagram::new(items, floor - top);
        let art_h = f.h - 95 - top;
        let h = floor - top + 36;
        let cx = 189 + w / 2;
        let reference = w + if quick { 96 } else { 0 };
        let avail = reference - 2 * (reference * 16 / 100).clamp(94, 146);
        let scale = (avail as f64 / 560.)
            .min((h - 28) as f64 / 380.)
            .clamp(0.42, 1.35)
            * 0.8;
        // The silhouette spans 448 artwork units. Reserve the two label
        // columns once, keeping larger hit targets in a narrow drawer.
        let gutter = if w < 650 { 108 } else { 130 };
        let scale = scale.min(((w - 2 * (gutter + 6)) as f64 / 448.).max(0.40));
        let (scale, cy) = diagram.fit(mode, scale, top, floor - top);
        let shoulder_h=((23. * scale).round() as i32).max(19);
        let px = |a: f64| cx + ((a - 280.) * scale).round() as i32;
        let py = |a: f64| cy + ((a - 190.) * scale).round() as i32;
        let sx = |n: i32| px(56. + 0.448 * n as f64);
        let sy = |n: i32| py(64. + 0.448 * n as f64);
        let p = if gordon {
            [(610,412),(668,354),(554,354),(610,298),(413,202),(497,185),
                (582,202),(389,373),(774,201),(231,201)]
        } else { pad_points(mode) };
        f.tile(189, top, w, canvas_h - 131 - top, 0).action = "closequick".into();
        let theme = Theme::current(u);
        // The glass background already spans the whole window. Reusing it
        // across drawer transitions avoids generating a second large raster.
        if theme != Theme::Mist {
            let glow = f.tile(189, top, w, art_h, 0);
            glow.kind = 2;
            glow.photo = self.backdrop.image(w, art_h, theme);
        }
        let t = f.tile(
            sx(0),
            sy(0),
            sx(1000) - sx(0),
            sy(if gordon { 728 } else { pad_art_height(mode) }) - sy(0),
            0,
        );
        t.kind = 1;
        t.photo = self.artwork(
            if gordon { 3 } else { mode as usize },
            (t.w as f32 * u.window().scale_factor()).round() as u32,
        );
        let mut points = vec![];
        // A single circular hit surface per stick. Direction labels use
        // the midpoint of the four annular sectors as their leader anchors.
        let radius = (([34., 38., 41.][mode as usize] * scale).round() as i32).max(18);
        let distance = (radius as f32 * 0.77).round() as i32;
        let pad_start = f.v.len();
        if gordon {
            for (center, name, action, caption, bit) in [
                (231, "左触控板", "qpad", "左触控板", 17),
                (774, "触控板", "pad:17", "右触控板", 18),
            ] {
                let size = sx(238) - sx(0);
                let active = input == name || u.get_shift_held() & (1 << bit) != 0;
                let pad = f.btn(sx(center)-size/2, sy(201)-size/2, size, size,
                    "", action, if active { 0x662688bd } else { 0x3314202c });
                pad.radius = size/2;
                pad.edge = col(if active { BLUE } else { 0x607081 });
                let label = f.btn(sx(center)-32, sy(201)-10, 64, 20, caption, action,
                    if active { BLUE } else { 0x192430 });
                label.font = 11;
                label.ink = col(if active { WHITE } else { INK });
            }
        }
        for (i, name) in NAMES.iter().enumerate() {
            if gordon && (matches!(i, 8 | 11..=14) || i >= stick::FIRST + 4) {
                continue;
            }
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
                    if scale < 0.85 {
                        sy(0) - shoulder_h/2 - 2 - if i<11 {0} else {shoulder_h+3}
                    } else { py(if i < 11 { 51. } else { 24. }) },
                ),
            };
            let selected = input == *name;
            let stick_center = matches!(i, 7 | 8);
            let (ww, hh) = if stick_center {
                (2 * radius, 2 * radius)
            } else if shoulder {
                (((74. * scale).round() as i32).max(46), shoulder_h)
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
                            .map(|r| (mapping_keys::diagram_caption(target, &r.output), r.output.contains("  /  "))).collect::<Vec<_>>();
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
                    if gordon && i < 4 { glyph(mode, i) }
                    else if shoulder { glyph(mode, i) } else { "" },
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
                .map(|r| (mapping_keys::diagram_caption(target, &r.output), r.output.contains("  /  ")))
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
            let ex = if right { 189 + w - gutter } else { 189 + gutter };
            let label_width=gutter.min(116)-8;
            let sign = if right { 1 } else { -1 };
            let limit = if items.is_empty() { canvas_h } else { floor + 131 - diagram.below };
            let lanes = leader_rows(side.iter().map(|p| p.1 + offset(p.3)).collect(), 6, limit, top + 16 + diagram.above);
            let labels = leader_rows(lanes.clone(), 33, limit, top + 16 + diagram.above);
            let rail = side.iter().zip(&lanes)
                .map(|(p, y)| ((p.2 - ex).abs() - (p.1 - y).abs() - 3).max(1))
                .min().unwrap().min(82);
            for ((point, lane), ey) in side.into_iter().zip(lanes).zip(labels) {
            let (_, y, x, i, (label, alias), count, selected) = point.clone();
            // The software path renderer clips a 1–2 px high bend at large
            // aspect ratios. Snap such labels to the straight wire. Keep
            // the physical control and its click rectangle untouched.
            let ey = if (lane - ey).abs() <= 2 { lane } else { ey };
            let lx = if right { ex } else { ex - label_width };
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
                f.boxy(lx, ey - 14, label_width, 28, 0x243548).edge = col(BLUE);
            }
            let n = if count > 1 { 26 } else { 0 };
            let label = if alias { label } else { compact_mouse_label(label, count > 1) };
            let t = f.text(lx + 9, ey - 14, label_width - 18 - n, 28, label, 12, WHITE);
            t.verbatim = alias;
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
                    lx + if right { label_width - 35 } else { 4 },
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
        let end = f.v.len();
        diagram.draw(
            f, u, (189, top, w, floor), end - (pad_end - pad_start)..end,
            (px(452.), py(if mode == 1 { 264. } else { 297. })),
            self.layout.as_ref().and_then(|e| e.selected_shift()),
        );
        if gordon || mode != 0 || u.get_gyro_available() || crate::motion_ms::enabled() {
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
        if extra.contains(&"截屏键") {
            // Capture is the small square opposite Home on the Switch art.
            // Share the actual mapping with the larger accessible button.
            let size = ((29. * scale).round() as i32).max(16);
            let capture = f.btn(
                sx(1000 - p[5].0) - size / 2,
                sy(p[5].1) - size / 2,
                size, size, "", "source:截屏键", 0,
            );
            capture.radius = 4;
            capture.edge = col(if input == "截屏键" { CYAN } else { 0x50627280 });
        }
        if guide_button {
            let slot = crate::guide_relay::route(crate::hid::mapped::source_generation());
            let mapped = u.get_rows().iter().any(|row| row.source == "PS / HOME");
            draw_guide_button(f, (sx(p[5].0), sy(p[5].1)), scale, mode, slot,
                input == "PS / HOME", mapped, (mode == 2 && !gordon).then(||
                    switch_home_row(sx(p[9].0), sx(p[8].0), sy(p[8].1), radius, scale)));
        }
        if !extra.is_empty() {
            let span = 128.min((w - 24) / extra.len() as i32);
            let left = cx - span * extra.len() as i32 / 2;
            for (i, &name) in extra.iter().enumerate() {
                let x = left + span * i as i32 + 4;
                let y = canvas_h - 169;
                let action = format!("source:{name}");
                let key = f.btn(x, y, span - 8, 28, name, &action,
                    if input == name || (gordon && u.get_shift_held() & (1 << (23+i)) != 0) {BLUE} else {KEY});
                key.edge = col(if input == name {CYAN} else {EDGE});
                if u.get_rows().iter().any(|row| row.source == name) {
                    let dot = f.tile(x + 9, y + 11, 6, 6, if input == name {WHITE} else {CYAN});
                    dot.action = action.as_str().into();
                    dot.radius = 3;
                }
            }
        }
        if let Some(panel) = self.menu_panel.as_ref().or_else(|| self.layout.as_ref().filter(|e| e.menu_picker())) {
            f.v.truncate(diagram_start);
            panel.draw_side(f, w, u.get_menu_hud());
        }
        f.tile(189, canvas_h - 131, w, 30, BASE);
        f.tile(189, canvas_h - 131, w, 1, EDGE);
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
        let area_button = can_shift && self.popup != "shift" && !self.right_commands(u);
        let base = (205
            + 55
            + set
                .chars()
                .map(|c| if c.is_ascii() { 7 } else { 12 })
                .sum::<i32>())
        .min(408);
        f.text(
            205,
            canvas_h - 131,
            base - 205,
            30,
            if u.get_layout_loaded() {format!("操作集 · {set}")}
            else if u.get_file().ends_with("（仅预览）") {format!("仅预览 · {set}")}
            else if document::copy_only(u) {self.document_owner(u)}
            else {"未加载布局".into()},
            12,
            WHITE,
        )
        .bold = true;
        f.text(
            base,
            canvas_h - 131,
            (189 + w - base - if quick { 10 } else { 330 } - if area_button { 128 } else { 0 }).clamp(1,450),
            30,
            format!("·  此布局已绑定 {num} 个输入"),
            11,
            DIM,
        );
        if area_button {
            f.btn(189 + w - 126, canvas_h - 128, 116, 24, "选择切换区域", "shift:areas", ROW).font=11;
        }
        if !quick {
            f.text(
                f.w - 320 - if area_button { 128 } else {0},
                canvas_h - 131,
                304,
                30,
                if u.get_dirty() { "修改后可在「布局详情」查看验证步骤" } else { "点击手柄上的按键开始编辑" },
                11,
                MUTED,
            )
            .align = 2;
        }
        self.physical_row(f, w);
        for (row, offset) in [101, 65].into_iter().enumerate() {
            let line = f.tile(189, f.h - offset, w, 36, 0x131c27);
            line.kind = 10;
            line.seq = row as i32;
            f.tile(189, f.h - offset, w, 1, EDGE);
        }
        if quick && !self.shift_docked() && !self.right_commands(u) && self.popup != "shift" {
            self.hold_view(f, u, profile);
        }
    }
}

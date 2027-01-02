//! Alternate mappings occupy the same column as the normal mapping panel.
use super::*;

const WIDTH: i32 = 408;
const PITCH: i32 = 68;
const FOOT: i32 = 65 + 46;

impl Layout {
    pub(in crate::desktop) fn is_shift(&self) -> bool {
        self.active.starts_with("shift:")
    }

    fn rows_top(&self) -> i32 {
        if self.list.tabs.is_empty() { 193 } else { 231 }
    }

    pub(super) fn capacity(&self, height: i32) -> usize {
        if self.is_shift() {
            ((height.max(720) - FOOT - self.rows_top()) / PITCH).max(1) as usize
        } else {
            if self.side_page() { ((height.max(720)-455-if self.list.fire.is_empty(){0}else{36})/ROW_H).max(1) as usize }
            else { visible(height) }
        }
    }

    pub(super) fn draw_dock(&self, f: &mut Frame, key: Option<String>) {
        let x = f.w - 422;
        let bottom = f.h - FOOT;
        let source = &self.active["shift:".len()..];
        f.tile(x - 13, 97, 435, bottom + 46 - 97, SURF).action = "block".into();
        f.tile(x - 13, 97, 1, bottom + 46 - 97, EDGE);
        let title = format!("{} {}", tr("模式切换到"), name_of(source));
        let t = f.text(x, 102, 151, 30, title, 13, CYAN);
        t.verbatim = true;
        t.bold = true;
        let label = shift_view::short_label("激活键", key, 19);
        let button = f.btn(x + 156, 102, 128, 28, label, "le:shiftkey", KEY);
        button.font = 12;
        button.verbatim = true;
        button.ink = col(CYAN);
        f.btn(x + 290, 102, 81, 28, "目标模式", "le:shiftmode", KEY)
            .font = 12;
        f.btn(x + 377, 102, 30, 28, "×", "le:done", ROW);
        let back = if self.history.is_empty() { 0 } else { 76 };
        if back > 0 {
            f.btn(x, 137, 70, 28, "‹  返回", "le:back", KEY).font = 12;
        }
        let t = f.text(x + back, 136, WIDTH - back, 30, &self.list.title, 15, WHITE);
        t.bold = true;
        t.verbatim = true;
        f.text(x, 166, WIDTH, 22, &self.list.note, 11, DIM).verbatim = true;
        if let Some(g) = &self.gallery {
            g.draw(f, x, 193, WIDTH, bottom - 193, &self.list.note);
        } else {
            draw_buttons(f, x, 193, WIDTH, "tab", &self.list.tabs, false);
            self.draw_dock_rows(f, x, bottom);
        }
        f.tile(x, bottom, WIDTH, 1, EDGE);
        for (dx, label, action) in [(0, "撤销", "le:undo"), (65, "重做", "le:redo")] {
            f.btn(x + dx, bottom + 8, 60, 30, label, action, KEY).font = 12;
        }
        f.btn(x + 339, bottom + 8, 69, 30, "完成", "le:done", BLUE)
            .font = 12;
    }

    fn draw_dock_rows(&self, f: &mut Frame, x: i32, bottom: i32) {
        let cap = self.capacity(f.h);
        let count = self.list.rows.len();
        let first = self.first.min(count.saturating_sub(cap));
        let mut y = self.rows_top();
        for (id, row) in self.list.rows.iter().enumerate().skip(first).take(cap) {
            f.boxy(x, y, WIDTH, PITCH - 4, ROW).help_key = format!("le:hint:{id}").into();
            let t = f.text(x + 9, y + 1, WIDTH - 18, 26, &row.title, 13, WHITE);
            t.bold = true;
            t.verbatim = true;
            let slider = match row.controls.first().map(|b| &b.op) {
                Some(Op::Prompt(Ask::Field(_, field), _, value))
                    if matches!(field.kind, Kind::Slider(..)) && field.lo < field.hi =>
                {
                    Some((field, value))
                }
                _ => None,
            };
            let reserved = if slider.is_some() { 202 } else { 0 };
            let left = draw_buttons(
                f,
                x + 8 + reserved,
                y + 28,
                WIDTH - 16 - reserved,
                &id.to_string(),
                &row.controls,
                true,
            );
            if let Some((field, value)) = slider {
                // A reset button can appear during a drag. Keep the track fixed.
                let t = f.tile(x + 8, y + 28, 192, 30, 0);
                t.kind = 14;
                t.action = format!("le:slide:{id}").into();
                t.seq = field.parse(value).ok().map_or(-1, |n| {
                    (((n as f64 - field.lo as f64) / (field.hi as f64 - field.lo as f64))
                        .clamp(0., 1.)
                        * 100000.)
                        .round() as i32
                });
            } else if left - x > 54 {
                f.text(x + 9, y + 28, left - x - 15, 30, &row.note, 11, DIM)
                    .verbatim = true;
            }
            y += PITCH;
        }
        if count == 0 {
            f.text(x, y, WIDTH, 32, "这里还没有指令", 13, DIM).align = 1;
        } else if count > cap {
            for (dx, label, action, enabled) in [
                (137, "‹", "le:prev", first > 0),
                (292, "›", "le:next", first + cap < count),
            ] {
                f.btn(
                    x + dx,
                    bottom + 8,
                    36,
                    30,
                    label,
                    if enabled { action } else { "" },
                    if enabled { KEY } else { ROW },
                );
            }
            f.text(
                x + 174,
                bottom + 8,
                117,
                30,
                format!("{}–{} / {count}", first + 1, first + cap),
                12,
                INK,
            )
            .align = 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shift_source_stays_in_the_right_column() {
        for &(source, _) in layout::SOURCES.iter().filter(|s| layout::shiftable(s.0)) {
            let zone = Zone::Source(source.into(), true);
            let mut list = List::default();
            list.tabs.push(Button::new("选择激活键", Op::Back));
            let field = motion::slider("灵敏度", "sensitivity", 0, 100, 50, 1., "%", "");
            for _ in 0..33 {
                list.row(
                    "灵敏度",
                    "0–100%",
                    vec![
                        Button::new(
                            "50",
                            Op::Prompt(Ask::Field(zone.node(), field), String::new(), "50".into()),
                        ),
                        Button::new("还原未设", Op::Back),
                    ],
                );
            }
            let mut panel = Layout {
                version: 0,
                set: 0,
                page: Page::Settings(zone.node()),
                history: vec![(Page::Source(zone), 0)],
                list,
                first: 0,
                active: format!("shift:{source}"),
                pending: None,
                pick: None,
                alternate: None,
                pick_label: String::new(),
                pick_text: String::new(),
                gallery: None,
            };
            for (w, h) in [(1120, 720), (1400, 890), (1920, 1080)] {
                for first in [0, 33 - panel.capacity(h)] {
                    panel.first = first;
                    let mut frame = Frame {
                        w,
                        h,
                        ..Default::default()
                    };
                    panel.draw_dock(&mut frame, Some("L2 软拉".into()));
                    assert!(frame.v.iter().any(|t| t.label.starts_with(&tr("模式切换到"))));
                    assert!(frame.v.iter().any(|t| t.action == "le:shiftkey" && t.label.contains("L2 软拉")));
                    for tile in &frame.v {
                        assert!(tile.x >= w - 435 && tile.x + tile.w <= w, "{source}");
                        assert!(tile.y >= 97 && tile.y + tile.h <= h - 65, "{source}");
                    }
                    assert_eq!(
                        frame.v.iter().filter(|t| t.kind == 14).count(),
                        panel.capacity(h)
                    );
                    assert!(
                        frame
                            .v
                            .iter()
                            .any(|t| t.action.as_str() == format!("le:slide:{first}"))
                    );
                    assert!(frame.v.iter().any(|t| t.action.as_str() == "le:back"));
                    assert!(frame.v.iter().any(|t| t.action.as_str() == "le:done"));
                }
            }
        }
    }
}

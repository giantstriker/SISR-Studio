//! A read-only projection. Moving between columns must never select a preset,
//! edit the active document, or initiate a Steam operation.
use super::*;
mod data;
pub(super) use data::command;

const ROW_HEIGHT: i32 = 31;
const LEFT: i32 = 180;
const INFO: i32 = 127;
fn width(frame: i32) -> i32 {
    (frame - 48).clamp(1060, 1390)
}
fn height(frame: i32) -> i32 {
    (frame - 44).clamp(676, 964)
}
fn capacity(frame: i32) -> usize {
    ((height(frame) - 144) / ROW_HEIGHT).max(1) as usize
}

// A long macro should remain readable without sending the user to an editor.
// Split only on UTF-8 boundaries and only when the visible columns change.
fn wrap(s: &str, max: i32) -> Vec<&str> {
    let mut result = vec![];
    let (mut start, mut used) = (0, 0);
    for (i, c) in s.char_indices() {
        let units = match c {
            ' ' | 'i' | 'l' | '.' | '|' => 5,
            'M' | 'W' | 'm' | 'w' => 13,
            c if c.is_ascii_uppercase() => 10,
            c if c.is_ascii() => 8,
            _ => 14,
        };
        if used + units > max && i > start {
            result.push(&s[start..i]);
            start = i;
            used = 0;
        }
        used += units;
    }
    result.push(&s[start..]);
    result
}

struct Line {
    row: usize,
    parts: Vec<String>,
}

pub(in crate::desktop) struct Overview {
    version: u64,
    mode: i32,
    selected: usize,
    sets: Vec<(String, String)>,
    rows: Vec<data::Row>,
    first: usize,
    from: usize,
    count: usize,
    width: i32,
    lines: Vec<Line>,
}

impl Overview {
    fn new(u: &Studio, p: &Profile, version: u64) -> Result<Self> {
        let mode = input_mode(u);
        let selected = u.get_set_index() as usize;
        let sets = p
            .sets
            .iter()
            .take(p.base_set_count())
            .map(|s| (crate::i18n::set_title(&s.title), s.id.clone()))
            .collect::<Vec<_>>();
        if sets.is_empty() {
            return Err("没有可读取的独立操作集".into());
        }
        let mut view = Self {
            version,
            mode,
            selected,
            sets,
            rows: data::collect(p, mode)?,
            first: 0,
            from: 0,
            count: 0,
            width: 0,
            lines: vec![],
        };
        view.resize(u.get_frame_w());
        Ok(view)
    }

    fn column_width(&self) -> i32 {
        (self.width - 32 - LEFT - INFO) / self.count.max(1) as i32
    }
    fn arrange(&mut self) {
        let column = self.column_width();
        self.lines.clear();
        for (index, row) in self.rows.iter().enumerate() {
            let mut cells = vec![wrap(&row.input, LEFT - 24), wrap(&row.press, INFO - 20)];
            for i in self.from..self.from + self.count {
                cells.push(wrap(
                    row.outputs.get(&i).map_or("—", String::as_str),
                    column - 24,
                ));
            }
            for line in 0..cells.iter().map(Vec::len).max().unwrap_or(1) {
                let parts = cells
                    .iter()
                    .map(|c| c.get(line).copied().unwrap_or("").to_owned())
                    .collect();
                self.lines.push(Line { row: index, parts });
            }
        }
    }
    pub(in crate::desktop) fn resize(&mut self, frame: i32) {
        let w = width(frame);
        if self.width == w {
            return;
        }
        let anchor = if self.width == 0 {
            self.selected.min(self.sets.len() - 1)
        } else {
            self.from
        };
        self.width = w;
        self.count = (((w - 32 - LEFT - INFO) / 250).max(1) as usize).min(self.sets.len());
        self.from = anchor
            .saturating_sub(self.count / 2)
            .min(self.sets.len() - self.count);
        self.arrange();
    }
    pub(in crate::desktop) fn valid(&self, u: &Studio, version: u64) -> bool {
        self.version == version
            && self.selected == u.get_set_index() as usize
            && self.mode == input_mode(u)
    }
    pub(in crate::desktop) fn scroll(&mut self, u: &Studio, steps: i32) {
        let last = self.lines.len().saturating_sub(capacity(u.get_frame_h()));
        self.first = self
            .first
            .min(last)
            .saturating_add_signed(steps as isize)
            .min(last);
    }
    fn turn(&mut self, forward: bool) {
        let from = if forward {
            (self.from + self.count).min(self.sets.len() - self.count)
        } else {
            self.from.saturating_sub(self.count)
        };
        if self.from != from {
            let row = self.lines.get(self.first).map_or(0, |l| l.row);
            self.from = from;
            self.arrange();
            self.first = self.lines.partition_point(|l| l.row < row);
        }
    }
    pub(in crate::desktop) fn draw(&self, f: &mut Frame, u: &Studio) {
        let (w, h) = (self.width, height(f.h));
        let (x, y) = f.dialog(w, h, "映射总览");
        let x = x + 16;
        let right = x + w - 32;
        f.text(x + 188, y + 7, w - 528, 32, u.get_file(), 13, DIM)
            .verbatim = true;
        let more = self.count < self.sets.len();
        if more {
            let is_left = self.from > 0;
            let is_right = self.from + self.count < self.sets.len();
            f.btn(
                right - 245,
                y + 9,
                32,
                28,
                "‹",
                if is_left { "overview:left" } else { "" },
                if is_left { KEY } else { ROW },
            );
            f.text(
                right - 210,
                y + 9,
                120,
                28,
                format!(
                    "{} – {}  /  {}",
                    self.from + 1,
                    self.from + self.count,
                    self.sets.len()
                ),
                12,
                INK,
            )
            .align = 1;
            f.btn(
                right - 86,
                y + 9,
                32,
                28,
                "›",
                if is_right { "overview:right" } else { "" },
                if is_right { KEY } else { ROW },
            );
        }
        let top = y + 51;
        f.tile(x, top, w - 32, 38, ROW);
        let column = self.column_width();
        f.text(x + 11, top, LEFT - 17, 38, "按键", 13, DIM).bold = true;
        f.text(x + LEFT + 9, top, INFO - 15, 38, "按法", 13, DIM)
            .bold = true;
        for j in 0..self.count {
            let left = x + LEFT + INFO + j as i32 * column;
            let i = self.from + j;
            let (title, id) = &self.sets[i];
            if self.selected == i {
                f.tile(left, top, column, 38, 0x2a435c);
                f.tile(left, top + 36, column, 2, BLUE);
            }
            let t = f.text(
                left + 11,
                top,
                column - 75,
                38,
                title,
                14,
                if self.selected == i { WHITE } else { INK },
            );
            t.bold = true;
            t.verbatim = true;
            f.text(left + column - 66, top, 56, 38, format!("#{id}"), 11, DIM)
                .align = 2;
        }
        let cap = capacity(f.h);
        let first = self.first.min(self.lines.len().saturating_sub(cap));
        for (j, line) in self.lines.iter().skip(first).take(cap).enumerate() {
            let y = top + 38 + j as i32 * ROW_HEIGHT;
            f.tile(
                x,
                y,
                w - 32,
                ROW_HEIGHT,
                if line.row % 2 == 0 { BASE } else { SURF },
            );
            for (index, text) in line.parts.iter().enumerate() {
                let (offset, cell, color) = match index {
                    0 => (0, LEFT, WHITE),
                    1 => (LEFT, INFO, DIM),
                    n => (
                        LEFT + INFO + (n - 2) as i32 * column,
                        column,
                        if text == "—" {
                            MUTED
                        } else if self.from + n - 2 == self.selected {
                            CYAN
                        } else {
                            INK
                        },
                    ),
                };
                if index > 0 {
                    f.tile(x + offset, y, 1, ROW_HEIGHT, EDGE);
                }
                let t = f.text(x + offset + 10, y, cell - 18, ROW_HEIGHT, text, 13, color);
                t.verbatim = true;
                t.bold = index == 0;
            }
        }
        let bottom = y + h - 44;
        f.tile(x, bottom - 9, w - 32, 1, EDGE);
        f.text(
            x,
            bottom,
            w - 530,
            29,
            "只读 · 破折号表示没有映射，翻页不会切换操作集。",
            12,
            DIM,
        );
        if self.lines.len() > cap {
            let prev = first > 0;
            let next = first + cap < self.lines.len();
            f.btn(
                right - 430,
                bottom,
                87,
                29,
                "上一页",
                if prev { "overview:up" } else { "" },
                if prev { KEY } else { ROW },
            )
            .font = 12;
            f.text(
                right - 339,
                bottom,
                136,
                29,
                format!("{} – {}  /  {}", first + 1, first + cap, self.lines.len()),
                12,
                INK,
            )
            .align = 1;
            f.btn(
                right - 199,
                bottom,
                87,
                29,
                "下一页",
                if next { "overview:down" } else { "" },
                if next { KEY } else { ROW },
            )
            .font = 12;
        }
        f.btn(right - 96, bottom, 96, 29, "关闭", "overview:close", BLUE);
    }
}

impl Desk {
    pub(in crate::desktop) fn overview_action(
        &mut self,
        u: &Studio,
        state: &State,
        id: &str,
    ) -> Result<bool> {
        if self.popup != "overview" {
            if id != "overview" {
                return Ok(false);
            }
            if self.popup.is_empty()
                && self.edit.is_empty()
                && u.get_page() == 0
                && u.get_layout_loaded()
                && !u.get_timeline()
            {
                let e = state.borrow();
                self.summary = Some(Box::new(Overview::new(u, &e.profile, e.version)?));
                self.popup = "overview".into();
            }
            return Ok(true);
        }
        let exit = matches!(id, "min" | "max" | "quit");
        if exit
            || matches!(id, "escape" | "dismiss" | "overview:close")
            || !self
                .summary
                .as_ref()
                .is_some_and(|s| s.valid(u, state.borrow().version))
        {
            self.popup.clear();
            self.summary = None;
            return Ok(!exit);
        }
        if let Some(view) = &mut self.summary {
            let page = capacity(u.get_frame_h()) as i32;
            match id {
                "overview:up" | "pageup" => view.scroll(u, -page),
                "overview:down" | "pagedown" => view.scroll(u, page),
                "overview:left" => view.turn(false),
                "overview:right" => view.turn(true),
                _ => {}
            }
        }
        Ok(true)
    }
}

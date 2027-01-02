use super::*;

impl Desk {
    // Only the catalog and board live beside the mapping pane. Nested editors
    // keep their own history, command picker and confirmation dialogs.
    pub(in crate::desktop) fn sync_menu_panel(&mut self, u: &Studio, p: &Profile) {
        if u.get_page() != 0 || !u.get_layout_loaded() || u.get_stale_mapping() {
            self.menu_panel = None;
        } else if self.popup == "layoutedit"
            && self.edit.is_empty()
            && self.layout.as_ref().is_some_and(|e| e.side_page())
        {
            self.menu_panel = self.layout.take();
            self.popup.clear();
            self.menu_text.clone_from(&p.text);
        } else if let Some(panel) = self.menu_panel.as_mut() {
            if panel.set != u.get_set_index() as usize {
                self.menu_panel = None;
            } else if self.menu_text != p.text {
                // A right-side edit can change links, menu slots or group IDs.
                if panel.rebuild(u, p).is_err() {
                    self.menu_panel = None;
                }
                self.menu_text.clone_from(&p.text);
            }
        }
        if self.menu_panel.is_none() {
            self.menu_text.clear();
        }
    }
}

impl Layout {
    pub(in crate::desktop::layout_editor) fn side_page(&self) -> bool {
        self.active == "menus" && matches!(self.page, Page::Menus(None) | Page::Menu(_))
    }

    pub(super) fn display_rows(&self) -> usize {
        if self.side_page() && matches!(self.page, Page::Menus(None)) {
            self.list.menu_columns.iter().map(Vec::len).max().unwrap_or(0)
        } else {
            self.list.rows.len()
        }
    }

    fn draw_catalog(&self, f: &mut Frame, x: i32, w: i32, first: usize, cap: usize) {
        let stride = (w + 8) / 3;
        let width = stride - 8;
        for (col, ids) in self.list.menu_columns.iter().enumerate() {
            let left = x + col as i32 * stride;
            for (line, &id) in ids.iter().skip(first).take(cap).enumerate() {
                let row = &self.list.rows[id];
                let y = 240 + line as i32 * ROW_H;
                f.boxy(left, y, width, ROW_H - 4, SURF).help_key = format!("le:hint:{id}").into();
                let compact = width < 210;
                let controls = if compact { 92 } else { 112 };
                let end = draw_buttons(f, left + width - controls - 5, y + if compact { 19 } else { 10 },
                    controls, &id.to_string(), &row.controls, true);
                let title_width = if compact { width - 14 } else { end - left - 12 };
                let title = f.text(left + 8, y, title_width, if compact { 19 } else { 24 }, &row.title, 14, WHITE);
                title.verbatim = true;
                title.bold = true;
                if end - left >= 76 {
                    f.text(left + 8, y + 24, end - left - 12, 21, &row.note, 12, DIM).verbatim = true;
                }
            }
        }
    }

    pub(in crate::desktop) fn draw_side(&self, f: &mut Frame, width: i32, hud: bool) {
        let x = 200;
        let w = width - 22;
        let bottom = f.h - 208;
        f.tile(189, 141, width, bottom - 100, BASE).action = "block".into();
        let back = if self.history.is_empty() { 0 } else { 76 };
        if back > 0 {
            f.btn(x, 147, 68, 30, "‹  返回", "le:back", ROW);
        }
        let title = f.text(
            x + back,
            147,
            w - back - 154,
            30,
            &self.list.title,
            15,
            WHITE,
        );
        title.bold = true;
        title.verbatim = true;
        f.btn(x+w-146,147,108,30,if hud {"浮窗已开"} else {"浮窗已关"},"le:hud",if hud {BLUE} else {KEY});
        f.icon(x + w - 32, 147, 30, 30, "\u{e711}", "le:exit", DIM);

        if matches!(self.page, Page::Menus(None)) {
            let stride = (w + 8) / 3;
            for (i, tip) in [
                "推摇杆选方向，例如切换武器",
                "手指滑到对应格，例如打开地图",
                "下开关，左右选，上确认",
            ]
            .iter()
            .enumerate()
            {
                let b = &self.list.tabs[i];
                f.btn(
                    x + stride * i as i32,
                    181,
                    stride - 8,
                    30,
                    &b.text,
                    format!("le:tab:{i}"),
                    KEY,
                )
                .verbatim = true;
                f.text(x + stride * i as i32, 212, stride - 8, 26, *tip, 12, DIM)
                    .align = 1;
            }
        } else {
            draw_buttons(f, x, 181, w, "tab", &self.list.tabs, false);
            f.text(x, 212, w, 26, &self.list.note, 12, DIM).verbatim = true;
        }
        let mut y = 240;
        if !self.list.fire.is_empty() {
            f.text(x, y, 72, 30, if self.list.auto_fire { "自动触发" } else { "触发方式" }, 13, INK).bold = true;
            draw_buttons(f, x+72, y, w-72, "fire", &self.list.fire, false);
            y += 36;
        }
        let (left, rw) = if let Some(board) = &self.list.board {
            let split = (w * 56 / 100).min(w - 220).min(550);
            board.draw(f, &self.list.rows, x, y, split - 8, bottom - y);
            (x + split, w - split)
        } else {
            (x, w)
        };
        let cap = self.capacity(f.h);
        let count = self.display_rows();
        let first = self.first.min(count.saturating_sub(cap));
        if matches!(self.page, Page::Menus(None)) {
            self.draw_catalog(f, x, w, first, cap);
        } else {
            for (id, row) in self.list.rows.iter().enumerate().skip(first).take(cap) {
                let selected = self.alternate.as_ref().is_some_and(|a| a.part == id);
                f.boxy(left, y, rw, ROW_H - 4, if selected { KEY } else { SURF }).help_key = format!("le:hint:{id}").into();
                if self.list.board.is_some() {
                    let t = f.text(
                        left + 6,
                        y,
                        rw - 12,
                        20,
                        format!("{}   {}", row.title, row.note),
                        12,
                        INK,
                    );
                    t.verbatim = true;
                    let start = f.v.len();
                    draw_buttons(
                        f,
                        left + 5,
                        y + 20,
                        rw - 10,
                        &id.to_string(),
                        &row.controls,
                        false,
                    );
                    for tile in &mut f.v[start..] {
                        tile.h = 26;
                    }
                } else {
                    let end = draw_buttons(
                        f,
                        left + rw - 160,
                        y + 10,
                        150,
                        &id.to_string(),
                        &row.controls,
                        true,
                    );
                    f.text(left + 10, y + 2, end - left - 16, 24, &row.title, 14, WHITE)
                        .verbatim = true;
                    f.text(left + 10, y + 25, end - left - 16, 21, &row.note, 12, DIM)
                        .verbatim = true;
                }
                y += ROW_H;
            }
        }
        if count == 0 {
            f.text(x, y + 12, w, 32, "这里还没有指令", 13, DIM).align = 1;
        }
        let y = bottom + 5;
        f.btn(x, y, 56, 30, "撤销", "le:undo", KEY);
        f.btn(x + 62, y, 56, 30, "重做", "le:redo", KEY);
        if count > cap {
            f.btn(
                x + 126,
                y,
                65,
                30,
                "上一页",
                if first > 0 { "le:prev" } else { "" },
                KEY,
            );
            f.text(
                x + 192,
                y,
                106,
                30,
                format!("{}–{} / {}", first + 1, (first + cap).min(count), count),
                12,
                DIM,
            )
            .align = 1;
            f.btn(
                x + 300,
                y,
                65,
                30,
                "下一页",
                if first + cap < count { "le:next" } else { "" },
                KEY,
            );
        }
        f.btn(x + w - 78, y, 78, 30, "完成", "le:done", BLUE);
    }
}

use super::*;

mod dock;
mod side;

const ROW_H: i32 = 54;
fn height(h: i32) -> i32 {
    (h - 44).clamp(676, 856)
}
fn visible(h: i32) -> usize {
    ((height(h) - 214) / ROW_H).max(1) as usize
}

fn draw_buttons(
    f: &mut Frame,
    x: i32,
    y: i32,
    w: i32,
    prefix: &str,
    buttons: &[Button],
    right: bool,
) -> i32 {
    if buttons.is_empty() {
        return x + w;
    }
    let gap = 6;
    let len = buttons.len() as i32;
    let limit = ((w + gap) / len - gap).max(1);
    let widths = buttons
        .iter()
        .map(|b| {
            (b.text
                .chars()
                .map(|c| if c.is_ascii() { 7 } else { 13 })
                .sum::<i32>()
                + 25)
                .clamp(46, if len > 1 { 196 } else { 295 })
                .min(limit)
        })
        .collect::<Vec<_>>();
    let total = widths.iter().sum::<i32>() + (len - 1) * gap;
    let first = if right { x + w - total } else { x };
    let mut left = first;
    for (j, (b, width)) in buttons.iter().zip(widths).enumerate() {
        let t = f.btn(
            left,
            y,
            width,
            30,
            &b.text,
            format!("le:{prefix}:{j}"),
            b.color,
        );
        t.font = 12;
        t.ink = col(b.ink);
        if b.swatch {
            t.kind = 20; // The same literal color tiles as the theme picker.
        }
        t.verbatim = true;
        left += width + gap;
    }
    first
}

impl Layout {
    pub(super) fn max_first(&self, u: &Studio) -> usize {
        self.list
            .rows
            .len()
            .saturating_sub(self.capacity(u.get_frame_h()))
    }
    pub(in crate::desktop) fn scroll(&mut self, u: &Studio, steps: i32) {
        if let Some(g) = self.gallery.as_mut() {
            g.turn(steps);
            return;
        }
        self.first = self
            .first
            .saturating_add_signed(steps as isize)
            .min(self.max_first(u));
    }
    pub(super) fn page_step(&self, u: &Studio) -> i32 {
        self.capacity(u.get_frame_h()) as i32
    }

    pub(in crate::desktop) fn draw(&self, f: &mut Frame, u: &Studio, p: &Profile) {
        if let Some(source) = self.shift_source() {
            let key = p.sets.get(self.set)
                .and_then(|set| set.shifts.iter().find(|s| s.source == source))
                .map(|s| shift_view::badge(input_mode(u), s));
            self.draw_dock(f, key);
            return;
        }
        let (w, h) = ((f.w - 48).clamp(1060, 1190), height(f.h));
        let (caption, sidebar) = match self.active.as_str() {
            "menus" => ("虚拟菜单", 0),
            "global" => ("光标状态切换", 0),
            _ => ("输入设置", 219),
        };
        let (x, y) = f.dialog(w, h, caption);
        // Nested menus keep their history on Done, Esc and backdrop clicks.
        // Only the explicit window close control exits the whole editor.
        if self.menu_child() && let Some(close)=f.v.last_mut() && close.action=="dismiss" {
            close.action="le:exit".into();
        }
        let left = x + sidebar + 16;
        let width = w - sidebar - 32;
        let bottom = y + h - 51;
        let title = u.get_sets().row_data(self.set).unwrap_or_default();
        let context = format!("{}   /   {}", u.get_file(), crate::i18n::set_title(&title));
        let t = f.text(
            x + 235,
            y + 7,
            w - 291,
            32,
            context,
            13,
            DIM,
        );
        t.verbatim = true;
        f.tile(x + 1, y + 47, w - 2, 1, EDGE);
        if sidebar > 0 {
        f.tile(x + 1, y + 48, sidebar - 1, h - 99, BASE);
        let nav = layout::SOURCES.iter().copied().chain([("other", "其他输入")]);
        let mut top = y + 60;
        for (k, (key, label)) in nav.enumerate() {
            if k == layout::SOURCES.len() {
                f.tile(x + 18, top + 4, sidebar - 36, 1, EDGE);
                top += 13;
            }
            let selected = self.active == key;
            let a = f.btn(
                x + 9,
                top,
                sidebar - 18,
                31,
                format!("    {}", tr(label)),
                format!("le:nav:{key}"),
                if selected { 0x2a435c } else { BASE },
            );
            a.verbatim = true;
            a.align = 0;
            a.ink = col(if selected { WHITE } else { INK });
            a.bold = selected;
            if selected {
                f.tile(x + 9, top + 2, 3, 27, BLUE);
            }
            top += 35;
        }
        }
        let back = if self.history.is_empty() { 0 } else { 97 };
        if back != 0 {
            f.btn(left, y + 60, 87, 30, "‹  返回", "le:back", ROW).font = 12;
        }
        let title = f.text(
            left + back,
            y + 58,
            width - back,
            32,
            &self.list.title,
            17,
            WHITE,
        );
        title.bold = true;
        title.verbatim = true;
        if matches!(self.page,Page::Menus(_)) && !self.list.tabs.is_empty() {
            let count=self.list.tabs.len() as i32;
            let stride=(width+8)/count;
            for (j,b) in self.list.tabs.iter().enumerate(){
                let Op::Prompt(Ask::NewMenu(kind,_),..)=&b.op else {continue};
                let x=left+stride*j as i32;
                let tip=match kind {
                    0=>"推摇杆选方向，例如切换武器",
                    1=>"手指滑到对应格，例如打开地图",
                    _=>"沿一排图标滑动，例如选择道具",
                };
                let t=f.btn(x,y+92,stride-8,32,&b.text,format!("le:tab:{j}"),KEY);
                t.verbatim=true;
                t.bold=true;
                f.text(x,y+125,stride-8,28,tip,12,DIM).align=1;
            }
        }else{
            f.text(left, y + 93, width, 24, &self.list.note, 12, DIM).verbatim = true;
            draw_buttons(f, left, y + 124, width, "tab", &self.list.tabs, false);
        }
        let first = self
            .first
            .min(self.list.rows.len().saturating_sub(visible(f.h)));
        let (left,width)=if let Some(board)=&self.list.board {
            let split=(width-430).min(540);
            board.draw(f,&self.list.rows,left,y+161,split-10,bottom-y-171);
            (left+split,width-split)
        } else {(left,width)};
        let mut line = y + 161;
        for (id, r) in self
            .list
            .rows
            .iter()
            .enumerate()
            .skip(first)
            .take(visible(f.h))
        {
            f.boxy(left, line, width, ROW_H - 5, SURF).help_key = format!("le:hint:{id}").into();
            let buttons = draw_buttons(
                f,
                left + width - 442.min(width-6),
                line + 9,
                430.min(width-18),
                &id.to_string(),
                &r.controls,
                true,
            );
            let mut dx = buttons - left - 24;
            if let Some(Button {
                op: Op::Prompt(Ask::Field(_, field), _, value),
                ..
            }) = r.controls.first()
                && matches!(field.kind, Kind::Slider(..))
                && field.lo < field.hi
            {
                // Reserve a stable column for value and reset. A first edit
                // must not move the track under a stationary mouse pointer.
                let end = (left + width - 275).min(buttons - 13);
                let width = (end - left - 335).clamp(128, 345);
                let t = f.tile(end - width, line + 10, width, 29, 0);
                t.kind = 14;
                t.action = format!("le:slide:{id}").into();
                t.seq = field.parse(value).ok().map_or(-1, |n| {
                    (((n - field.lo) as f64 / (field.hi - field.lo) as f64) * 100000.0).round()
                        as i32
                });
                dx = end - width - left - 22;
            }
            let t = f.text(
                left + 13,
                line + if r.note.is_empty() { 0 } else { 3 },
                dx,
                if r.note.is_empty() { 47 } else { 23 },
                &r.title,
                13,
                INK,
            );
            t.verbatim = true;
            t.bold = true;
            if !r.note.is_empty() {
                f.text(left + 13, line + 24, dx, 20, &r.note, 11, DIM)
                    .verbatim = true;
            }
            line += ROW_H;
        }
        if let Some(g) = &self.gallery {
            g.draw(f, left, y + 124, width, bottom - y - 124, &self.list.note);
        } else if self.list.rows.is_empty() {
            f.text(left, y + 176, width, 30, "这里还没有指令", 13, DIM)
                .align = 1;
        }
        f.tile(x + 1, bottom, w - 2, 1, EDGE);
        f.btn(x + 11, bottom + 10, 94, 30, "撤销", "le:undo", KEY)
            .font = 12;
        f.btn(x + 112, bottom + 10, 94, 30, "重做", "le:redo", KEY)
            .font = 12;
        let (left, width) = (x + 235, w - 251);
        let count = self.list.rows.len();
        let cap = visible(f.h);
        if count > cap {
            f.btn(
                left,
                bottom + 10,
                92,
                30,
                "上一页",
                if first > 0 { "le:prev" } else { "" },
                if first > 0 { KEY } else { ROW },
            )
            .font = 12;
            f.text(
                left + 95,
                bottom + 10,
                122,
                30,
                format!("{} – {}  /  {}", first + 1, (first + cap).min(count), count),
                12,
                INK,
            )
            .align = 1;
            let more = first + cap < count;
            f.btn(
                left + 222,
                bottom + 10,
                92,
                30,
                "下一页",
                if more { "le:next" } else { "" },
                if more { KEY } else { ROW },
            )
            .font = 12;
        }
        let hint = if u.get_dirty() {
            "已修改 · 沿用当前同步设置"
        } else {
            "未设的参数沿用 Steam 设置"
        };
        f.text(
            left + 323,
            bottom + 10,
            width - 460,
            30,
            hint,
            12,
            if u.get_dirty() { CYAN } else { DIM },
        )
        .align = 2;
        f.btn(x + w - 137, bottom + 9, 121, 32, if self.menu_child(){"完成并返回"}else{"完成"}, "le:done", BLUE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swatches_keep_the_exact_rgb_and_an_opaque_label_in_every_theme() {
        let colors = [
            ([255, 0, 0], 0xff000000),
            ([0, 255, 0], 0xff000000),
            ([0, 0, 255], WHITE),
            ([255, 255, 255], 0xff000000),
            ([0, 0, 0], WHITE),
            ([26, 159, 255], 0xff000000),
        ];
        for theme in [Theme::Steam, Theme::Mist, Theme::Eclipse] {
            let mut frame = Frame::default();
            let buttons = colors
                .iter()
                .map(|(rgb, _)| extra::with_color(Button::new("RGB", Op::Back), *rgb))
                .collect::<Vec<_>>();
            draw_buttons(&mut frame, 0, 0, 640, "colors", &buttons, false);
            theme.finish(&mut frame.v);
            assert_eq!(frame.v.len(), colors.len());
            for (tile, ([r, g, b], ink)) in frame.v.iter().zip(colors) {
                assert_eq!(tile.bg, Color::from_rgb_u8(r, g, b));
                assert_eq!(tile.ink, col(ink));
                assert_eq!(tile.ink.alpha(), 255);
                assert!(!tile.action.is_empty());
            }
        }
    }
}

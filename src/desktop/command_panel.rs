//! The controller and the macro timeline keep their own work surface.
//! These controls replace just the right-hand or bottom command palette.
use super::*;
use crate::i18n::tr;

const TABS: [&str; 6] = ["手柄", "键盘", "数字键盘", "鼠标", "操作集", "系统 / 视角"];
const CATEGORIES: [i32; 4] = [2, 0, 3, 1];

impl Desk {
    pub(super) fn shift_docked(&self) -> bool {
        self.popup == "layoutedit" && self.layout.as_ref().is_some_and(|e| e.is_shift())
    }

    pub(super) fn commands_open(&self) -> bool {
        self.popup == "picker"
    }

    // Retargeting a block should never silently redirect a pending
    // replacement or a simultaneous key to the next selection.
    pub(super) fn cancel_block_choice(&mut self) {
        if self.commands_open() && matches!(self.key_mode, 1 | 2) {
            self.popup.clear();
            self.key_mode = 0;
            self.filter.clear();
            self.listen = false;
        }
    }

    pub(super) fn inline_entry(&self, u: &Studio) -> bool {
        !self.edit.is_empty()
            && (self.commands_open()
                || (u.get_timeline() && matches!(self.edit_cmd.as_str(), "ms" | "delaybase"))
                || (u.get_page() == 0
                    && self.popup.is_empty()
                    && !u.get_input_name().is_empty()
                    && matches!(
                        self.edit_cmd.as_str(),
                        picker::MOUSE_POSITION | picker::MOUSE_DELTA | picker::PLAYER_NUMBER
                    )))
    }

    pub(super) fn right_commands(&self, u: &Studio) -> bool {
        !u.get_timeline() && (self.commands_open() || self.inline_entry(u))
    }

    pub(super) fn side_panel(&self, f: &mut Frame, u: &Studio, p: &Profile) {
        let x = f.w - 421;
        let end = f.h - 75;
        f.tile(x - 14, 97, 435, end - 87, SURF).action = "block".into();
        f.tile(x - 14, 97, 1, end - 87, EDGE);
        let name = if self.key_mode == 4 {
            self.layout
                .as_ref()
                .map(|l| l.pick_title())
                .unwrap_or_default()
        } else if self.key_mode == 3 {
            tr("菜单项")
        } else {
            format!(
                "{}  ·  {}",
                tr(&input_title(input_mode(u), &u.get_input_name())),
                tr(edit::LABELS[u.get_trigger_index().clamp(0, 5) as usize])
            )
        };
        let alternate = self
            .layout
            .as_ref()
            .filter(|l| l.selected_shift().is_some());
        let pull = alternate
            .and_then(|l| l.selected_shift())
            .is_some_and(|(s, _)| s.ends_with("_trigger"));
        let title = f.text(x, 105, if pull { 214 } else { 365 }, 32, name, 16, WHITE);
        title.bold = true;
        title.verbatim = true;
        f.icon(x + 373, 105, 32, 30, "\u{e711}", "dismiss", DIM);
        let current = if self.key_mode == 4 {
            self.layout.as_ref().map_or(String::new(), |l| {
                l.pick_text
                    .split(',')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_owned()
            })
        } else if self.key_mode == 3 {
            String::new()
        } else {
            p.command_label(u.get_set_index() as usize, u.get_selected() as usize)
                .0
        };
        if self.inline_entry(u) {
            self.command_entry(f, u, x, 159, 406, end - 160);
            return;
        }
        if let Some(l) = alternate {
            l.shift_tabs(f, x);
        }
        let field_y = if alternate.is_some() { 201 } else { 143 };
        if self.key_mode != 3 {
            f.text(x, field_y, 91, 30, "显示名", 12, DIM);
            f.field(x + 95, field_y, 235, 30);
            f.btn(x + 337, field_y, 65, 30, "保存", "savelabel", BLUE).font = 12;
        }
        let y = if self.key_mode == 3 {
            149
        } else {
            field_y + 40
        };
        for (i, label) in TABS.iter().enumerate() {
            let top = y + 32 * (i / 3) as i32;
            f.btn(
                x + (i % 3) as i32 * 136,
                top,
                131,
                28,
                label,
                format!("picktab:{i}"),
                if self.sub == i { BLUE } else { KEY },
            )
            .font = 12;
        }
        self.search(f, x, y + 69, if self.sub == 1 { 255 } else { 403 });
        if self.sub == 1 {
            f.btn(
                x + 260,
                y + 69,
                143,
                30,
                if self.listen {
                    "按下任意键…"
                } else {
                    "从键盘录入"
                },
                "listen",
                KEY,
            )
            .font = 12;
        }
        let top = y + 108;
        let h = end - top - 44;
        self.command_choices(f, u, p, (x, top, 403, h), &current);
        if self.key_mode == 4 {
            let menu = alternate.is_some_and(|l| l.menu_picker());
            if menu {
                f.btn(x + 86, end - 32, 68, 31, "高级", "le:advanced", KEY).font = 12;
            }
            let clear = alternate.is_some() && !current.is_empty();
            if clear {
                f.btn(x + 160, end - 32, 89, 31, "清除", "shiftclear", KEY)
                    .ink = col(0xffaa92);
            }
            f.btn(
                x,
                end - 32,
                if menu { 80 } else if clear { 154 } else { 240 },
                31,
                if menu { "更多指令" } else { "游戏动作与更多指令" },
                "le:more",
                KEY,
            )
            .font = 12;
        } else if self.key_mode != 3 && u.get_selected() >= 0 {
            f.btn(x, end - 32, 181, 31, "清除这条绑定", "clear", KEY)
                .ink = col(0xffaa92);
        }
        f.btn(x + 255, end - 32, 148, 31, "‹  返回", "dismiss", KEY)
            .font = 12;
    }

    fn search(&self, f: &mut Frame, x: i32, y: i32, w: i32) {
        let label = if self.filter.is_empty() {
            tr("搜索按键或指令")
        } else {
            self.filter.clone()
        };
        let b = f.btn(x, y, w, 30, format!("    {label}"), "picksearch", INPUT);
        b.align = 0;
        b.font = 12;
        b.ink = col(DIM);
        b.verbatim = true;
    }

    pub(super) fn bottom_commands(
        &self,
        f: &mut Frame,
        u: &Studio,
        p: &Profile,
        rect: (i32, i32, i32, i32),
    ) {
        let (x, y, w, h) = rect;
        if self.inline_entry(u) {
            self.command_entry(f, u, x, y, w, h);
            return;
        }
        // The normal multi-device view stays in place until a category is
        // selected. Editing a block never covers the timeline or its tools.
        let active = self.commands_open();
        let chosen = if active { self.sub } else { 6 };
        let mut left = x;
        for (key, label) in std::iter::once((6, "全部按键")).chain(TABS.iter().copied().enumerate())
        {
            let width = [75, 80, 94, 78, 102, 122, 92][key];
            f.btn(
                left,
                y,
                width - 4,
                27,
                label,
                format!("picktab:{key}"),
                if chosen == key { BLUE } else { KEY },
            )
            .font = 12;
            left += width;
        }
        if active {
            self.search(f, left + 4, y, (x + w - left - 174).max(100));
            f.btn(x + w - 121, y, 121, 28, "取消选择", "dismiss", ROW)
                .font = 12;
        } else {
            f.text(
                left + 8,
                y,
                w - (left - x) - 12,
                27,
                "选择下方按键添加到当前序列",
                12,
                DIM,
            )
            .align = 2;
        }
        if chosen == 6 && (!active || self.filter.is_empty()) {
            macro_view::palettes(self, f, output_mode(u), x, y + 35, w, h - 35);
        } else {
            self.command_choices(f, u, p, (x, y + 35, w, h - 35), "");
        }
    }

    fn command_choices(
        &self,
        f: &mut Frame,
        u: &Studio,
        p: &Profile,
        rect: (i32, i32, i32, i32),
        current: &str,
    ) {
        let mode = output_mode(u);
        let (x, y, w, h) = rect;
        if !self.filter.is_empty() {
            let q = self.filter.to_lowercase();
            let mut matches = all_choices(mode)
                .into_iter()
                .enumerate()
                .map(|(i, (label, cmd))| (label, cmd, format!("key:{i}")))
                .chain(picker::system_view().enumerate().map(|(i, (label, cmd))| {
                    (label.to_owned(), cmd.to_owned(), format!("syscmd:{i}"))
                }))
                .filter_map(|(label, cmd, id)| {
                    let shown = tr(&label);
                    format!("{shown} {label} {cmd}")
                        .to_lowercase()
                        .contains(&q)
                        .then_some((shown, id))
                })
                .collect::<Vec<_>>();
            if matches.is_empty() {
                f.text(x, y + 8, w, 30, "没有找到匹配的指令", 13, DIM).align = 1;
            } else {
                self.grid(f, rect, &mut matches);
            }
        } else if let Some(&tab) = CATEGORIES.get(self.sub) {
            // Reuse the compact geometry, including all keyboard navigation
            // keys, mouse coordinates and the physical controller artwork.
            let width = w.min(if tab == 0 { 875 } else { 535 });
            let height = h.min(if tab == 0 { 258 } else { 330 });
            let start = f.v.len();
            palette::draw(
                f,
                mode,
                tab,
                (x + (w - width) / 2, y + (h - height) / 2, width, height),
                current,
                self.art[mode as usize].clone(),
                palette::Surface::Quick,
            );
            for tile in &mut f.v[start..] {
                if let Some(s) = tile.action.strip_prefix("mousecoord:") {
                    tile.action = if s == "0" { "special:7" } else { "special:8" }.into();
                }
            }
        } else if self.sub == 5 {
            system_view::grid(f, rect, current);
        } else if self.sub == 4 {
            let mut items = vec![];
            let set = u.get_set_index() as usize;
            for (i, s) in p.sets.iter().take(p.base_set_count()).enumerate() {
                let title = crate::i18n::set_title(&s.title);
                let id = format!("{} · #{}", title, s.id);
                items.push((format!("{} → {id}", tr("切换")), format!("commandset:{i}")));
                if self.key_mode == 0 && !u.get_timeline() && i != set {
                    items.push((format!("{} → {id}", tr("按住切换")), format!("pairto:{i}")));
                }
            }
            if !u.get_timeline()
                && self.key_mode == 0
                && p.held_switch(set, &u.get_input_name()).is_some()
            {
                items.push((tr("取消按住切换"), "unpair".into()));
            }
            if self.key_mode != 4
                && let Some(parent) = p.sets.get(set)
            {
                for (id, name) in p.layers(&parent.id) {
                    for i in 4..=6 {
                        items.push((
                            format!("{} · {}", tr(picker::TABS[4][i].0), name),
                            format!("layercmd:{i}:{id}"),
                        ));
                    }
                }
                if p.layer.is_some() {
                    items.push((tr(picker::TABS[4][7].0), "special:7".into()));
                }
            }
            self.grid(f, rect, &mut items);
        }
    }

    fn grid(
        &self,
        f: &mut Frame,
        (x, y, w, h): (i32, i32, i32, i32),
        items: &mut [(String, String)],
    ) {
        let cols = if w > 600 {
            4
        } else if self.filter.is_empty() {
            1
        } else {
            3
        };
        let per = ((h / 33).max(1) * cols) as usize;
        let cap = if items.len() > per {
            per.saturating_sub(cols as usize).max(1)
        } else {
            per
        };
        let first = self.command_page.min(items.len().saturating_sub(1) / cap) * cap;
        for (i, (label, id)) in items.iter().skip(first).take(cap).enumerate() {
            let (row, col) = (i as i32 / cols, i as i32 % cols);
            let b = f.btn(
                x + w * col / cols,
                y + row * 33,
                w / cols - 5,
                29,
                label,
                id,
                KEY,
            );
            b.font = 12;
            b.verbatim = true;
        }
        if items.len() > cap {
            let y = y + h - 30;
            let more = items.len() > first + cap;
            f.btn(
                x,
                y,
                100,
                28,
                "上一页",
                if first > 0 { "cmdpage:prev" } else { "" },
                KEY,
            );
            f.text(
                x + 104,
                y,
                w - 208,
                28,
                format!("{} / {}", first / cap + 1, items.len().div_ceil(cap)),
                12,
                INK,
            )
            .align = 1;
            f.btn(
                x + w - 100,
                y,
                100,
                28,
                "下一页",
                if more { "cmdpage:next" } else { "" },
                KEY,
            );
        }
    }

    fn command_entry(&self, f: &mut Frame, u: &Studio, x: i32, y: i32, w: i32, h: i32) {
        // Coordinates, player number, search and macro delay all share the
        // existing validation and cancellation logic, with a local text field.
        let wide = w > 600;
        let left = x + if wide { (w - 540) / 2 } else { 0 };
        let width = if wide { 540 } else { w };
        let position = self.edit_cmd == picker::MOUSE_POSITION;
        let mouse = position || self.edit_cmd == picker::MOUSE_DELTA;
        let dy = if wide { y } else { y + 6 };
        f.text(left, dy, width, 24, &self.edit, 14, WHITE).bold = true;
        f.field(left, dy + 29, width, 32);
        if mouse {
            let (tip, ink) = match picker::mouse_pair(&u.get_entry()) {
                Err(reason) => (reason, 0xffbf64),
                Ok(_) if !position => ("输入水平、垂直偏移量，用逗号分隔，可填负数", DIM),
                Ok(_) => ("输入 X、Y 两个整数坐标，用逗号分隔", DIM),
            };
            f.text(left, dy + 64, width, 21, tip, 12, ink);
        } else if matches!(self.edit_cmd.as_str(), "ms" | "delaybase") {
            f.text(
                left,
                dy + 65,
                width,
                22,
                format!("延迟范围 0–{} ms", self.timeline.borrow().limit()),
                12,
                DIM,
            );
        }
        if position {
            f.text(left, dy + 88, width - 202, 28, "结束后返回原位", 12, INK);
            for (dx, size, label, key, val) in [
                (195, 73, "未设置", "unset", None),
                (116, 54, "关", "off", Some(false)),
                (56, 54, "开", "on", Some(true)),
            ] {
                f.btn(
                    left + width - dx,
                    dy + 88,
                    size,
                    28,
                    label,
                    format!("mousereturn:{key}"),
                    if self.mouse_restore == val { BLUE } else { KEY },
                )
                .font = 12;
            }
        }
        let y = (dy + if position { 121 } else { 92 }).min(y + h - 31);
        f.btn(left, y, width / 2 - 3, 30, "确定", "ok", BLUE);
        f.btn(
            left + width / 2 + 3,
            y,
            width / 2 - 3,
            30,
            "取消",
            "cancelentry",
            KEY,
        );
    }
}

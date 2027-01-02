//! The mapping sidebar shares Steam field definitions, spelling resolution and
//! edits with the full layout editor. Only rebuild this list on a real change,
//! never on every mouse wheel event. Do not write default values on display.
use super::*;
use std::cell::Cell;
use std::collections::HashMap;

mod view;

#[derive(Default)]
pub(in crate::desktop) struct Inline {
    group: &'static str,
    set: usize,
    mode: String,
    pub(in crate::desktop) quick: Option<String>,
    pub(in crate::desktop) linked: Option<usize>,
    ms_enabled: bool,
    directions: bool,
    text: String,
    pt: usize,
    ms_generation: u64,
    ms: bool,
    revision: u64,
    rows: Vec<Row>,
    commands: Vec<(String, Page)>,
    expanded: Option<usize>,
    reveal: Cell<Option<usize>>,
    scroll: Cell<i32>,
    viewport: Cell<(i32, i32, i32)>,
}

struct Row {
    field: Field,
    path: Node,
    raw: Option<String>,
    legacy: bool,
}

fn group(u: &Studio) -> &'static str {
    let input = u.get_input_name();
    match input.as_str() {
        "左扳机" | "左扳机软拉" => "左扳机",
        "右扳机" | "右扳机软拉" => "右扳机",
        key if key.starts_with("陀螺仪") => "gyro",
        _ => behavior::menu_input(&input).filter(|s|behavior::button_group(s)).or_else(||behavior::source(&input)).unwrap_or(""),
    }
}

fn fraction(f: &Field, n: i32) -> i32 {
    let range = (i64::from(f.hi) - i64::from(f.lo)).max(1);
    (((i64::from(n) - i64::from(f.lo)).clamp(0, range) * 100_000 + range / 2) / range) as i32
}

fn unscale(f: &Field, v: i32) -> i32 {
    let range = i64::from(f.hi) - i64::from(f.lo);
    (i64::from(f.lo) + (range * i64::from(v.clamp(0, 100_000)) + 50_000) / 100_000) as i32
}

impl Inline {
    pub(in crate::desktop) fn prepare(&mut self, u: &Studio, p: &Profile, pt: usize) {
        self.viewport.set((0, 0, 0));
        let name = if u.get_page() == 0 && u.get_layout_loaded() && !u.get_timeline() {
            group(u)
        } else {
            ""
        };
        if name.is_empty() {
            if !self.group.is_empty() {
                *self = Self {
                    revision: self.revision.wrapping_add(1),
                    ..Self::default()
                };
            }
            return;
        }
        let set = u.get_set_index() as usize;
        let generation = if name == "gyro" {
            crate::motion_ms::config_generation()
        } else {
            0
        };
        let pt = if name == "gyro" { pt } else { 0 };
        let enabled = name == "gyro" && crate::motion_ms::enabled();
        let directions = name == "gyro" && u.get_input_name() != "陀螺仪";
        let switched = self.group != name
            || self.set != set
            || self.ms_enabled != enabled
            || self.directions != directions;
        self.directions = directions;
        if !switched && self.text == p.text && self.pt == pt && self.ms_generation == generation {
            return;
        }
        self.revision = self.revision.wrapping_add(1);
        self.group = name;
        self.set = set;
        self.text.clone_from(&p.text);
        self.pt = pt;
        self.ms_generation = generation;
        self.ms_enabled = enabled;
        // Steam also encodes a mouse stick as joystick_move with output 2.
        // Share the quick selector's interpretation, including menu links.
        self.quick = if behavior::button_group(name){behavior::button_mode(p,set,name)}else{p.quick_mode(set,name)};
        self.linked = self.quick.as_ref().and_then(|_| p.linked_menu(set, name));
        self.expanded = None;
        self.reveal.set(None);
        self.ms = false;
        self.rows.clear();
        self.commands.clear();
        let old = std::mem::take(&mut self.mode);
        if behavior::button_group(name){self.scroll.set(0);return;}
        if self.rebuild(u, p).is_err() {
            // Never guess between ambiguous groups. Ordinary mappings stay usable.
            self.rows.clear();
            self.ms = false;
        }
        if switched || self.mode != old {
            self.scroll.set(0);
        }
    }

    fn rebuild(&mut self, u: &Studio, p: &Profile) -> Result<()> {
        let root = crate::vdf::read(&p.text)?;
        let set = self.set;
        let pre = layout::preset(&root, p, set)?;
        let ctx = Context {
            u,
            p,
            set,
            root: &root,
            pre,
        };
        let source = layout::source_key(self.group);
        let zone = Zone::source(source);
        let g = zone.find(&root, pre)?;
        let mode = match g {
            Some(g) if menus::resolve(&root, g).is_some() => return Ok(()),
            Some(g) => self.quick.as_deref().unwrap_or_else(|| g.text("mode")),
            None if source.ends_with("_trigger") => "trigger",
            None => return Ok(()),
        };
        if mode.is_empty() || mode == "disabled" {
            return Ok(());
        }
        self.mode = mode.into();
        let section = zone.node().child("settings");
        let props = ctx.get(&section);
        self.ms = source == "gyro"
            && self.ms_enabled
            && matches!(
                mode,
                "gyro_to_mouse"
                    | "gyro_to_joystick"
                    | "gyro_to_camera_angles"
                    | "gyro_to_joystick_deflection"
            );
        let cfg = self.ms.then(crate::motion_ms::config);
        let mut fields = cfg
            .as_ref()
            .map_or_else(Vec::new, |cfg| ms_gyro_ui::fields(mode, cfg, self.pt));
        let n = fields.len();
        let mut steam = catalog::grouped(source, mode);
        steam.retain(|f| {
            if f.key.is_empty() {
                return true;
            }
            if source == "gyro" && matches!(f.key, "gyro_button_invert" | advanced::GYRO_MASK) {
                return false;
            }
            !self.ms
                || (!fields[..n].iter().any(|other| other.key == f.key)
                    && !crate::motion_ms::owns_layout_key(mode, f.key))
        });
        fields.extend(steam);
        // Keep the less common bindings that used to sit *behind* the
        // settings page (outer ring, diagonal, double tap, game actions).
        // Do not list normal buttons or the duplicated parameters again.
        if !source.ends_with("_trigger") {
            let mut list = List::default();
            ctx.source(&mut list, &zone)?;
            for row in list.rows {
                if let Some(Button {
                    op: Op::To(Page::Input(n)),
                    ..
                }) = row.controls.into_iter().next()
                {
                    let key = n.key().to_ascii_lowercase();
                    if !crate::profile::active_key(source, mode, &key) {
                        continue;
                    }
                    if n.pos() == 0
                        && (matches!(
                            key.as_str(),
                            "click" | "scroll_clockwise" | "scroll_counterclockwise"
                        ) || source.ends_with("trackpad") && key == "touch"
                            || matches!(mode, "dpad" | "2dscroll")
                                && matches!(
                                    key.as_str(),
                                    "dpad_north" | "dpad_south" | "dpad_east" | "dpad_west"
                                )
                                && (source != "gyro" || mode == "dpad")
                            || mode == "four_buttons" && key.starts_with("button_"))
                    {
                        continue;
                    }
                    self.commands.push((row.title, Page::Input(n)));
                }
            }
            for tab in list.tabs {
                if let Op::To(page @ Page::Analog(_)) = tab.op {
                    self.commands.push((tr("游戏动作"), page));
                }
            }
        }
        let mut values = HashMap::new();
        let mut section_label = None;
        let ms_value = |key: &str| {
            cfg.as_ref()
                .and_then(|c| ms_gyro_ui::read_ms_value(c, self.pt, key))
        };
        let seen = ctx.each_field(&section, &fields, |path, f| {
            if matches!(f.kind, Kind::Section) {
                section_label = Some(*f);
                return;
            }
            if matches!(f.kind, Kind::Picker) || f.key == "gyro_button_invert" && source == "gyro" {
                return;
            }
            if let Some((key, on)) = f.condition {
                let v = values
                    .get(key)
                    .copied()
                    .or_else(|| ms_value(key))
                    .or_else(|| props.and_then(|s| s.text(key).parse::<i32>().ok()))
                    .unwrap_or(0);
                if !on.contains(&v) {
                    return;
                }
            }
            if matches!(f.key, "anti_deadzone" | "anti_deadzone_buffer")
                && values.get("deadzone_enable_type").is_some_and(|v| *v != 2)
            {
                return;
            }
            let raw = if f.key.is_empty() {
                None
            } else if f.key.starts_with("ms_") {
                let Some(value) = ms_value(f.key) else {
                    return;
                };
                Some(value.to_string())
            } else {
                if ctx.get(path).is_some_and(|entry| entry.value.is_none()) {
                    return;
                }
                ctx.value(path).map(str::to_owned)
            };
            if !f.key.is_empty() {
                values.insert(
                    f.key,
                    raw.as_deref()
                        .and_then(|s| s.parse::<i32>().ok())
                        .unwrap_or(f.default),
                );
            }
            if let Some(field) = section_label.take() {
                self.rows.push(Row {
                    field,
                    path: section.clone(),
                    raw: None,
                    legacy: false,
                });
            }
            self.rows.push(Row {
                field: *f,
                path: path.clone(),
                raw,
                legacy: false,
            });
        });
        // Known numeric fields from older Steam layouts remain editable only
        // when already present. Never invent new aliases or unknown fields.
        if let Some(props) = props {
            for (path, entry) in row_paths(&section, props) {
                let key = entry.name.to_ascii_lowercase();
                if seen.contains(key.as_str())
                    || catalog::preserve_only(&key)
                    || matches!(
                        key.as_str(),
                        "gyro_button" | "gyro_button_invert" | advanced::GYRO_MASK
                    )
                    || crate::motion_ms::owns_layout_key(mode, &key)
                {
                    continue;
                }
                if let Some(label) = catalog::existing(&key)
                    && let Some(value) = entry.value.as_deref()
                    && value.parse::<i64>().is_ok()
                {
                    self.rows.push(Row {
                        field: motion::section(label),
                        path,
                        raw: Some(value.into()),
                        legacy: true,
                    });
                }
            }
        }
        Ok(())
    }

    pub(in crate::desktop) fn collapse_choice(&mut self) -> bool {
        self.expanded.take().is_some()
    }
    pub(in crate::desktop) fn group(&self) -> &'static str {
        if behavior::button_group(self.group){""}else{self.group}
    }
    pub(in crate::desktop) fn region(&self) -> bool {
        self.mode == "mouse_region" && self.active()
    }
    pub(in crate::desktop) fn ms(&self) -> bool {
        self.ms && self.active()
    }
    fn active(&self) -> bool {
        self.viewport.get().1 > 0
    }
    pub(in crate::desktop) fn viewport(&self) -> (i32, i32, i32) {
        self.viewport.get()
    }
    pub(in crate::desktop) fn pos(&self) -> i32 {
        self.scroll.get()
    }
    pub(in crate::desktop) fn scroll_to(&self, pos: i32) -> bool {
        let pos = pos.clamp(0, self.viewport.get().2);
        self.scroll.replace(pos) != pos
    }
}

impl Desk {
    pub(in crate::desktop) fn inline_number(&self) -> Option<usize> {
        if self.edit.is_empty() || !self.popup.is_empty() {
            return None;
        }
        let (rev, index) = self.edit_cmd.strip_prefix("inumber:")?.split_once(':')?;
        (rev.parse::<u64>().ok()? == self.inline.revision).then_some(index.parse().ok()?)
    }
    pub(in crate::desktop) fn inline_scrollable(&self, u: &Studio) -> bool {
        self.popup.is_empty()
            && self.edit.is_empty()
            && !self.ms_calib_open
            && self.ms_reset.is_none()
            && u.get_panel_prompt() == 0
            && !u.get_timeline()
            && self.inline.viewport().2 > 0
    }

    pub(in crate::desktop) fn inline_action(
        &mut self,
        u: &Studio,
        state: &State,
        args: &str,
    ) -> Result<()> {
        let (op, rest) = args.split_once(':').ok_or("选项无效")?;
        let (rev, rest) = rest.split_once(':').ok_or("选项无效")?;
        let (index, arg) = rest.split_once(':').unwrap_or((rest, ""));
        let index: usize = index.parse().map_err(|_| "选项无效")?;
        let panel = &self.inline;
        let set = panel.set;
        if !panel.active()
            || !self.popup.is_empty()
            || self.ms_calib_open
            || self.ms_reset.is_some()
            || !self.edit.is_empty() && op != "commit"
            || u.get_panel_prompt() != 0
            || rev.parse::<u64>().ok() != Some(panel.revision)
            || u.get_page() != 0
            || u.get_timeline()
            || !u.get_layout_loaded()
            || group(u) != panel.group
            || u.get_set_index() as usize != set
            || state.borrow().profile.text != panel.text
            || panel.group == "gyro"
                && (panel.ms_generation != crate::motion_ms::config_generation()
                    || panel.ms_enabled != crate::motion_ms::enabled())
        {
            return Err("设置项已变动，请重新选择".into());
        }
        if op == "nativegyro" && panel.group == "gyro" && native_gyro::supports(&panel.mode) {
            let edit = Edit::NativeGyro(Zone::source("gyro"), index);
            let selection = Selection::read(u);
            apply_change(u, state, set, |p| edit.apply(p, set))?;
            selection.restore(u);
            return Ok(());
        }
        if op == "binding" {
            let page = panel.commands.get(index).ok_or("选项无效")?.1.clone();
            self.open_layout(u, state, "bindings")?;
            let Some(editor) = self.layout.as_mut() else {
                return Err("目标已变化，请重新选择".into());
            };
            if let Err(e) = editor.home(u, &state.borrow().profile, page) {
                self.clear_layout(u);
                return Err(e);
            }
            return Ok(());
        }
        let Some(row) = panel.rows.get(index) else {
            return Err("选项无效".into());
        };
        let f = row.field;
        let path = row.path.clone();
        let ms = f.key.starts_with("ms_");
        let edit = match op {
            "list" if matches!(f.kind, Kind::Choice(_)) && !row.legacy => {
                self.inline.expanded = (panel.expanded != Some(index)).then_some(index);
                self.inline.reveal.set(self.inline.expanded);
                return Ok(());
            }
            "value" if row.legacy || matches!(f.kind, Kind::Slider(..)) => {
                let (title, value) = if row.legacy {
                    (tr(f.label), row.raw.clone().unwrap_or_default())
                } else {
                    let Kind::Slider(_, unit, _) = f.kind else {
                        unreachable!()
                    };
                    let v = fields::slider_value(&f,row.raw.as_deref())
                        .map(|v| f.number(v))
                        .unwrap_or_default();
                    (
                        format!(
                            "{}  ·  {} – {} {}",
                            tr(f.label),
                            f.number(f.lo),
                            f.number(f.hi),
                            tr(unit)
                        ),
                        v,
                    )
                };
                self.inline.reveal.set(Some(index));
                self.prompt(
                    u,
                    &format!("inumber:{}:{index}", panel.revision),
                    &title,
                    &value,
                );
                return Ok(());
            }
            "unset" if !ms && row.raw.is_some() => Edit::Delete(path),
            "commit" if row.legacy => Edit::Put(
                path,
                arg.trim()
                    .parse::<i64>()
                    .map_err(|_| "请输入整数")?
                    .to_string(),
            ),
            _ => {
                let n = match (op, f.kind) {
                    ("commit", Kind::Slider(..)) => f.parse(arg)?,
                    ("slide", Kind::Slider(..)) => {
                        unscale(&f, arg.parse().map_err(|_| "滑块位置无效")?)
                    }
                    ("set", Kind::Toggle) if matches!(arg, "0" | "1") => i32::from(arg == "1"),
                    ("set", Kind::Choice(items)) if panel.expanded == Some(index) => {
                        let n = arg.parse::<i32>().map_err(|_| "选项无效")?;
                        if !items.get(n as usize).is_some_and(|s| !s.is_empty()) {
                            return Err("选项无效".into());
                        }
                        n
                    }
                    _ => return Err("选项无效".into()),
                };
                if n < f.lo || n > f.hi {
                    return Err("超出可用范围".into());
                }
                if ms {
                    ms_gyro_ui::write_ms_value(f.key, n, self.ms_selected_pt)?;
                    if f.key == "ms_curve" {
                        self.ms_selected_pt = 0;
                    }
                    self.inline.expanded = None;
                    u.set_status("已更新 MS 鼠标输出曲线".into());
                    return Ok(());
                }
                Edit::Put(path, n.to_string())
            }
        };
        let selection = Selection::read(u);
        apply_change(u, state, set, |p| edit.apply(p, set))?;
        self.inline.expanded = None;
        selection.restore(u);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slider_round_trips_positive_signed_and_fractional_display_units() {
        for (lo, hi, scale) in [
            (0, 32767, 327.67),
            (-180, 180, 1.),
            (-10000, 10000, 100.),
            (10, 10000, 1.),
        ] {
            let field = motion::slider("test", "test", lo, hi, 0, scale, "", "");
            assert_eq!(unscale(&field, -1), lo);
            assert_eq!(unscale(&field, 100001), hi);
            for v in lo..=hi {
                assert_eq!(unscale(&field, fraction(&field, v)), v);
            }
        }
    }

    #[test]
    fn extreme_slider_bounds_do_not_overflow() {
        let f = motion::slider("test", "test", i32::MIN, i32::MAX, 0, 1., "", "");
        for (n, pos) in [(i32::MIN, 0), (0, 50000), (i32::MAX, 100000)] {
            assert_eq!(fraction(&f, n), pos);
            assert_eq!(unscale(&f, pos), n);
        }
    }
}

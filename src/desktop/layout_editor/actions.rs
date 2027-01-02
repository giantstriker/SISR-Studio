use super::*;

impl Edit {
    pub(super) fn apply(&self, p: &Profile, i: usize) -> Result<Profile> {
        let root = crate::vdf::read(&p.text)?;
        let pre = layout::preset(&root, p, i)?;
        if let Edit::Put(n,_) | Edit::Delete(n)=self
            && matches!(n.key(),"touch_menu_scale"|"touch_menu_opacity")
            && let Some(g)=n.parent().parent().get(&root,pre)
            && let Some(next)=menus::before_appearance(p,g)? {
            return match self {Edit::Put(_,value)=>n.put(&next,i,value),_=>n.remove(&next,i)};
        }
        match self {
            Edit::NativeGyro(zone, preset) => {
                if !native_gyro::direct() {
                    return Err("请先恢复 Steam 直连，再应用体感预设".into());
                }
                native_gyro::apply(p, i, zone, *preset)
            }
            Edit::Put(n, value) => {
                let section = n.parent();
                let chord = section.parent().key().eq_ignore_ascii_case("chord");
                let alternate = match n.key() {
                    advanced::GYRO_MASK => {
                        value.parse::<i64>().map_err(|_| "激活键数据无效")?;
                        Some(if chord { "chord_button" } else { "gyro_button" })
                    }
                    "chord_button" if chord => {
                        let mask = modifier_mask(value).ok_or("无法识别修饰键")?;
                        return Edit::Put(section.child(advanced::GYRO_MASK), mask.to_string())
                            .apply(p, i);
                    }
                    _ => None,
                };
                if let Some(alias) = alternate
                    && let Some(s) = section.get(&root, pre)
                {
                    if s.value.is_some()
                        || [n.key(), alias].iter().any(|k| {
                            s.all(k).count() > 1 || s.get(k).is_some_and(|e| e.value.is_none())
                        })
                    {
                        return Err("修饰键重复或格式异常，已保留原设置".into());
                    }
                    if s.get(alias).is_some() {
                        let next = section.child(alias).remove(p, i)?;
                        return n.put(&next, i, value);
                    }
                }
                if n.key() == advanced::INVERT_INPUT
                    && n.pos() == 0
                    && n.parent().get(&root, pre).is_some_and(|e| {
                        e.all("invert").count() == 1
                            && e.get("invert").is_some_and(|e| e.value.is_some())
                    })
                {
                    let next = n.parent().child("invert").remove(p, i)?;
                    return n.put(&next, i, value);
                }
                n.put(p, i, value)
            }
            Edit::Delete(n) => n.remove(p, i),
            Edit::Move(a, b) => a.swap(p, i, b),
            Edit::Retime(n, kind) => n.retime(p, i, kind),
            Edit::Enable(n, on) => n.enable(p, i, *on),
            Edit::Bind(f, cmd) => f.bind(p, i, cmd, ""),
            Edit::Mode(z, m) => z.select(p, i, m),
            Edit::Route(z, Some(a)) => a.route(p, i, z),
            Edit::Route(z, None) => {
                let node = z.node().child("gameactions").child(pre.text("name"));
                let mut q = node.remove(p, i)?;
                let mode = z.node().child("settings").child("virtual_mode");
                if mode.value(&root, pre) == Some("1") {
                    q = mode.remove(&q, i)?;
                }
                Ok(q)
            }
            Edit::Cursor(kind, target) => p.set_cursor(*kind, *target),
            Edit::Activate(id,source,key)=>{
                let zone=Zone::Source(source.clone(),true);
                let mut next=p.clone();
                if let Some(group)=zone.find(&root,pre)?{
                    if menus::resolve(&root,group).is_none_or(|m|m.text("id")!=id)
                        || p.sets[i].shifts.iter().any(|s|s.source==*source && s.modifiers.len()!=1){
                        return Err("已存在其他模式切换，请先在对应区域解除。".into());
                    }
                    if !key.is_empty() && p.mode_shift(i,source).is_some_and(|(k,_)|k==*key){return Ok(next)}
                    next=p.set_mode_shift(i,source,"","")?;
                }
                if key.is_empty(){Ok(next)}else{next.shift_to_menu(i,source,key,id)}
            }
            Edit::Menu(menu, j, action, arg) => p.virtual_edit(i, *menu, *j, action, arg),
        }
    }
}

impl Ask {
    fn resolve(&self, p: &Profile, i: usize, s: &str) -> Result<Edit> {
        let root = crate::vdf::read(&p.text)?;
        let pre = layout::preset(&root, p, i)?;
        let old = |n: &Node| n.value(&root, pre).ok_or("未找到指令");
        Ok(match self {
            Ask::Field(n, f) => Edit::Put(n.clone(), fields::number(f, s)?),
            Ask::Value(n) => Edit::Put(
                n.clone(),
                s.parse::<i32>().map_err(|_| "请输入整数")?.to_string(),
            ),
            Ask::Meta(n, index) => {
                if *index == 3 && !s.is_empty() && crate::menu_hud::colors(s).is_none(){
                    return Err("请填写背景色和图标色，例如 #232323 #00AD3D".into());
                }
                if *index == 2 && (s.contains(['/', '\\', ':']) || s.contains("..")) {
                    return Err("请只输入图标文件名".into());
                }
                Edit::Put(n.clone(), layout::component(old(n)?, *index, s)?)
            }
            Ask::Name(idx) => Edit::Menu(*idx, 0, "vmrename", s.into()),
            Ask::NewMenu(kind, _) => Edit::Menu(*kind, 0, "newmenu", s.into()),
            Ask::Light(_) => return Err("请先编辑灯光设置".into()),
            Ask::Camera(_) => return Err("目标已变化，请重新选择".into()),
            Ask::RawBinding(n) => {
                let cmd = old(n)?.split(',').next().unwrap_or("").trim();
                let (kind, _, _, restore) = picker::mouse_parameters(cmd).ok_or("无效鼠标指令")?;
                let (x, y) = picker::mouse_pair(s)?;
                Edit::Bind(
                    Fire::Replace(n.clone()),
                    picker::mouse_command(kind, x, y, restore),
                )
            }
        })
    }
}

// Applying a revision rebuilds the compact mapping. Keep its exact input,
// press and ordinal even if a different group's row count changed.
pub(in crate::desktop) struct Selection {
    input: slint::SharedString,
    trigger: i32,
    ordinal: usize,
}
impl Selection {
    pub(in crate::desktop) fn read(u: &Studio) -> Self {
        let input = u.get_input_name();
        let trigger = u.get_trigger_index();
        let ordinal = u
            .get_rows()
            .iter()
            .take(u.get_selected().max(0) as usize)
            .filter(|r| {
                r.source == input && edit::LABELS.get(trigger as usize) == Some(&r.trigger.as_str())
            })
            .count();
        Self {
            input,
            trigger,
            ordinal,
        }
    }
    pub(in crate::desktop) fn restore(self, u: &Studio) {
        if self.input.is_empty() {
            return;
        }
        let item = u
            .get_rows()
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                r.source == self.input
                    && edit::LABELS.get(self.trigger as usize) == Some(&r.trigger.as_str())
            })
            .nth(self.ordinal);
        if let Some((j, _)) = item {
            u.invoke_select_row(j as i32);
        } else {
            u.set_input_name(self.input.clone());
            u.set_selected(-1);
            if self.input != "陀螺仪" {
                u.invoke_choose_trigger(self.trigger.max(0));
            }
        }
    }
}

impl Layout {
    fn check(&self, u: &Studio, state: &State) -> Result<()> {
        if self.version != state.borrow().version
            || self.set != u.get_set_index() as usize
            || !u.get_layout_loaded()
        {
            return Err("布局已变化，请重新打开设置".into());
        }
        Ok(())
    }
    fn apply(
        &mut self,
        u: &Studio,
        state: &State,
        make: impl FnOnce(&Profile) -> Result<Profile>,
    ) -> Result<()> {
        self.check(u, state)?;
        let old = Selection::read(u);
        apply_change(u, state, self.set, make)?;
        let version = state.borrow().version;
        if version != self.version {
            self.version = version;
            old.restore(u);
        }
        Ok(())
    }
    fn change(&mut self, u: &Studio, state: &State, edit: &Edit, next: Option<Page>) -> Result<()> {
        let i = self.set;
        self.apply(u, state, |p| edit.apply(p, i))?;
        let p = &state.borrow().profile;
        if let Some(to) = next {
            if matches!(
                self.page,
                Page::Modes(_) | Page::ChangePress(_) | Page::Cursor(_)
            ) {
                self.history.pop();
            }
            self.page = to;
            self.first = 0;
        }
        if matches!(edit, Edit::Bind(..)) {
            while matches!(
                self.page,
                Page::More(_)
                    | Page::Extra(..)
                    | Page::Light(..)
                    | Page::Camera(..)
                    | Page::Confirm(..)
                    | Page::SetTargets(_)
                    | Page::GameActions(_)
                    | Page::Add(_)
            ) {
                self.back(u, p)?;
            }
        }
        if matches!(edit, Edit::Menu(_, _, "vmdel", _)) {
            return self.home(u, p, Page::Menus(None));
        }
        if matches!(
            self.page,
            Page::Choice(..) | Page::Modifier(_) | Page::GridSize(_) | Page::Confirm(..) | Page::Activation(_,Some(_))
        ) || self.rebuild(u, p).is_err()
        {
            self.back(u, p)?;
        }
        Ok(())
    }

    fn dispatch(&mut self, d: &mut Desk, u: &Studio, state: &State, op: Op) -> Result<()> {
        match op {
            Op::To(Page::Icons(n)) => {
                let p = &state.borrow().profile;
                let root = crate::vdf::read(&p.text)?;
                let pre = layout::preset(&root, p, self.set)?;
                let name = n
                    .value(&root, pre)
                    .and_then(|v| v.split(',').nth(2))
                    .unwrap_or("")
                    .trim();
                let gallery = icons::Gallery::open(d.settings.active_steam(), name)?;
                self.visit(u, p, Page::Icons(n))?;
                self.gallery = Some(gallery);
            }
            Op::Shift(source) => {
                self.check(u, state)?;
                d.open_shift_panel(u, state, &source, false)?;
            }
            Op::To(Page::Input(n)) if self.side_page() && self.list.board.is_some() => {
                let part = self.list.rows.iter().position(|row| {
                    matches!(row.controls.first().map(|b| &b.op), Some(Op::To(Page::Input(node))) if node.key()==n.key())
                }).ok_or("请选择菜单项")?;
                if self.menu_key(u, &state.borrow().profile, part, 0)? {
                    d.key_mode = 4;
                    d.popup = "picker".into();
                    d.sub = 0;
                    d.command_page = 0;
                    d.filter.clear();
                    d.listen = false;
                    u.set_entry(self.pick_label.as_str().into());
                }
            }
            Op::To(page) => self.visit(u, &state.borrow().profile, page)?,
            Op::Camera(value) => {
                let Page::Camera(_, draft) = &mut self.page else {
                    return Err("目标已变化，请重新选择".into());
                };
                *draft = value;
                self.rebuild(u, &state.borrow().profile)?;
            }
            Op::Light(color) => {
                let Page::Light(_, draft) = &mut self.page else {
                    return Err("目标已变化，请重新选择".into());
                };
                *draft = color;
                self.rebuild(u, &state.borrow().profile)?;
            }
            Op::Back => self.back(u, &state.borrow().profile)?,
            Op::Modify(edit) => self.change(u, state, &edit, None)?,
            Op::Then(edit, next) => self.change(u, state, &edit, Some(next))?,
            Op::Prompt(ask, title, value) => {
                self.pending = Some(ask);
                d.prompt(u, "le", &title, &value);
            }
            Op::Pick(target) => {
                let p = &state.borrow().profile;
                let root = crate::vdf::read(&p.text)?;
                let pre = layout::preset(&root, p, self.set)?;
                self.pick_text = target.original(&root, pre).unwrap_or("").to_string();
                self.pick = Some(target);
                self.pick_label = self.pick_text.split(',').nth(1).unwrap_or("").trim().to_owned();
                d.sub = 0;
                d.command_page = 0;
                d.filter.clear();
                d.listen = false;
                d.key_mode = 4;
                d.popup = "picker".into();
                u.set_entry(self.pick_label.as_str().into());
            }
        }
        Ok(())
    }

    fn answer(&mut self, u: &Studio, state: &State) -> Result<()> {
        let s = u.get_entry();
        let pending = self.pending.as_ref().ok_or("目标已变化，请重新选择")?;
        let i = self.set;
        if let Ask::Camera(field) = pending {
            let Page::Camera(_, draft) = &mut self.page else {
                return Err("目标已变化，请重新选择".into());
            };
            *draft = draft.update(*field, s.trim())?;
            self.rebuild(u, &state.borrow().profile)?;
            self.pending = None;
            return Ok(());
        }
        if let Ask::Light(rgb) = pending {
            let Page::Light(_, draft) = &mut self.page else {
                return Err("目标已变化，请重新选择".into());
            };
            *draft = draft.update(*rgb, s.trim())?;
            self.rebuild(u, &state.borrow().profile)?;
            self.pending = None;
            return Ok(());
        }
        let edit = pending.resolve(&state.borrow().profile, i, s.trim())?;
        if let Ask::NewMenu(kind, source) = pending {
            let source = source.clone();
            let kind = *kind;
            self.apply(u, state, |p| {
                if let Some(source) = source {
                    p.create_linked_menu(i, &source, kind, s.trim())
                } else {
                    edit.apply(p, i)
                }
            })?;
            let p = &state.borrow().profile;
            let root = crate::vdf::read(&p.text)?;
            let menu = root
                .all("group")
                .filter(|g| advanced::menu(g))
                .last()
                .ok_or("请选择虚拟菜单")?;
            self.visit(u, p, Page::Menu(menu.text("id").into()))?;
        } else {
            self.change(u, state, &edit, None)?;
        }
        self.pending = None;
        Ok(())
    }

    pub(super) fn menu_child(&self) -> bool {
        !self.history.is_empty() && (self.active=="menus" || matches!(self.page,Page::Menu(_))
            || self.history.iter().any(|(p,_)|matches!(p,Page::Menu(_)|Page::Menus(_))))
    }

    fn operate(
        &mut self,
        d: &mut Desk,
        u: &Studio,
        state: &State,
        k: &str,
        v: &str,
    ) -> Result<bool> {
        if !d.edit.is_empty() {
            match k {
                "cancelentry" | "dismiss" | "escape" => self.pending = None,
                "ok" => self.answer(u, state)?,
                _ => return Ok(true),
            }
            d.edit.clear();
            u.set_entry("".into());
            return Ok(true);
        }
        if (k == "escape" && !self.history.is_empty())
            || (self.menu_child() && (k=="dismiss" || (k=="le" && v=="done"))) {
            self.back(u, &state.borrow().profile)?;
            return Ok(true);
        }
        if matches!(k, "dismiss" | "escape") || (k == "le" && matches!(v,"done"|"exit")) {
            return Ok(false);
        }
        let action = match k {
            "le" => v,
            "pageup" => "prev",
            "pagedown" => "next",
            "undo" | "redo" => k,
            _ => return Ok(true),
        };
        match action {
            s if s.starts_with("board:") => {
                if let Some(b)=&self.list.board && let Some((from,to))=b.gesture(&s[6..]){
                    if from==to {
                        let op=self.list.rows[from].controls[0].op.clone();
                        self.dispatch(d,u,state,op)?;
                    } else {
                        self.change(u,state,&Edit::Menu(b.index,from,"vmswap",to.to_string()),None)?;
                    }
                }
            }
            s if s.starts_with("category:") => {
                if let Some(g) = self.gallery.as_mut()
                    && let Ok(i) = s[9..].parse()
                {
                    g.select(i);
                }
            }
            s if s.starts_with("icon:") => {
                if let Page::Icons(n) = &self.page
                    && let Some(name) = s[5..]
                        .parse()
                        .ok()
                        .and_then(|i| self.gallery.as_ref()?.name(i))
                {
                    let edit =
                        Ask::Meta(n.clone(), 2).resolve(&state.borrow().profile, self.set, name)?;
                    self.change(u, state, &edit, None)?;
                    self.back(u, &state.borrow().profile)?;
                }
            }
            s if s.starts_with("slide:") => {
                if let Some((row, pos)) = s[6..].split_once(':')
                    && let (Ok(index), Ok(raw)) = (row.parse::<usize>(), pos.parse::<i64>())
                    && (0..=100000).contains(&raw)
                    && let Some(Button {
                        op: Op::Prompt(Ask::Field(n, f), ..),
                        ..
                    }) = self.list.rows.get(index).and_then(|r| r.controls.first())
                    && matches!(f.kind, Kind::Slider(..))
                {
                    let value = f.lo as i64 + ((f.hi as i64 - f.lo as i64) * raw + 50000) / 100000;
                    self.change(u, state, &Edit::Put(n.clone(), value.to_string()), None)?;
                }
            }
            "shiftkey" | "shiftmode" if self.is_shift() => {
                d.open_shift_panel(u, state, &self.active["shift:".len()..], action == "shiftkey")?;
            }
            "back" => self.back(u, &state.borrow().profile)?,
            "prev" | "next" => {
                self.scroll(u, self.page_step(u) * if action == "prev" { -1 } else { 1 })
            }
            "undo" | "redo" => {
                let selection = Selection::read(u);
                let mut e = state.borrow_mut();
                if e.restore_revision(action == "redo")? {
                    e.persist_delays(u);
                    e.draw(u, self.set.min(e.profile.sets.len().saturating_sub(1)));
                    self.version = e.version;
                    drop(e);
                    selection.restore(u);
                    if self.set != u.get_set_index() as usize {
                        return Ok(false);
                    }
                    let p = &state.borrow().profile;
                    if self.rebuild(u, p).is_err() {
                        self.back(u, p)?;
                    }
                }
            }
            _ => {
                let Some((row, index)) = action.split_once(':') else {
                    return Ok(true);
                };
                if row == "nav" {
                    if matches!(self.active.as_str(), "global" | "menus")
                        || self.active.starts_with("shift:")
                    {
                        return Ok(true);
                    }
                    let next = match index {
                        "other" => Page::Other,
                        source if layout::SOURCES.iter().any(|s| s.0 == source) => {
                            Page::Source(Zone::source(source))
                        }
                        _ => return Ok(true),
                    };
                    self.home(u, &state.borrow().profile, next)?;
                    self.active = index.into();
                } else {
                    let buttons = if row == "fire" {
                        Some(&self.list.fire)
                    } else if row == "tab" {
                        Some(&self.list.tabs)
                    } else {
                        row.parse::<usize>()
                            .ok()
                            .and_then(|i| self.list.rows.get(i))
                            .map(|r| &r.controls)
                    };
                    if let Some(b) = buttons.and_then(|bs| bs.get(index.parse::<usize>().ok()?)) {
                        self.dispatch(d, u, state, b.op.clone())?;
                    }
                }
            }
        }
        Ok(true)
    }
}

impl Desk {
    pub(in crate::desktop) fn open_layout(
        &mut self,
        u: &Studio,
        state: &State,
        route: &str,
    ) -> Result<()> {
        if u.get_page() != 0 || u.get_timeline() || !u.get_layout_loaded() || !self.edit.is_empty()
        {
            return Ok(());
        }
        let e = state.borrow();
        let p = &e.profile;
        let set = u.get_set_index() as usize;
        let input = u.get_input_name();
        let raw = if route == "gyro" {
            "gyro"
        } else {
            layout::source_key(&input)
        };
        let name = if layout::SOURCES.iter().any(|s| s.0 == raw) {
            raw
        } else {
            "button_diamond"
        };
        let z = Zone::source(name);
        let settings = route.strip_prefix("settings:shift:");
        let route = if let Some(source) = settings {
            if !shift_view::has_settings(p, set, source) {
                return Err("请先选择切换按键".into());
            }
            &route["settings:".len()..]
        } else {
            route
        };
        let (active, page) = match route {
            r if r.starts_with("shift:") && layout::shiftable(&r[6..]) => {
                let source = &r[6..];
                let zone = Zone::Source(source.into(), true);
                let root = crate::vdf::read(&p.text)?;
                if zone.find(&root, layout::preset(&root, p, set)?)?.is_none() {
                    return Err("请先选择切换按键".into());
                }
                (r, Page::Source(zone))
            }
            "global" => ("global", Page::Global),
            "menus" => ("menus", Page::Menus(None)),
            r if r.starts_with("menu-id:") || r=="linked" => ("menus",Page::Menus(None)),
            "trigger" if name.ends_with("_trigger") => (name, Page::Source(z.clone())),
            "source" | "gyro" | "bindings" => (name, Page::Source(z.clone())),
            _ => return Ok(()),
        };
        let mut panel = Layout {
            version: e.version,
            set,
            page,
            history: vec![],
            list: List::default(),
            first: 0,
            active: active.into(),
            gallery: None,
            pick_label: String::new(),
            pending: None,
            pick: None,
            alternate: None,
            pick_text: String::new(),
        };
        panel.rebuild(u, p)?;
        if settings.is_some() && let Page::Source(zone) = &panel.page {
            // Keep the alternate zone even when the physical selection is different.
            panel.visit(u, p, Page::Settings(zone.node()))?;
        }
        match route {
            r if r.starts_with("menu-id:") => {
                panel.visit(u,p,Page::Menu(r[8..].into()))?;
            }
            "linked" => {
                let tree = crate::vdf::read(&p.text)?;
                let pre = layout::preset(&tree, p, set)?;
                let menu = z
                    .find(&tree, pre)?
                    .and_then(|g| menus::resolve(&tree, g))
                    .ok_or("请选择虚拟菜单")?;
                panel.visit(u, p, Page::Menu(menu.text("id").into()))?;
            }
            "source" | "gyro"
                if !name.ends_with("_trigger")
                    && p.describe_group(set, name).is_some()
                    && p.linked_menu(set, name).is_none() =>
            {
                panel.visit(u, p, Page::Settings(z.node()))?;
            }
            _ => {}
        }
        self.layout = Some(Box::new(panel));
        self.popup = "layoutedit".into();
        self.filter.clear();
        self.key_mode = 0;
        self.listen = false;
        u.set_entry("".into());
        Ok(())
    }

    pub(in crate::desktop) fn clear_layout(&mut self, u: &Studio) {
        self.layout = None;
        self.edit.clear();
        self.edit_cmd.clear();
        self.popup.clear();
        self.filter.clear();
        self.key_mode = 0;
        self.listen = false;
        u.set_entry("".into());
    }

    pub(in crate::desktop) fn layout_event(
        &mut self,
        u: &Studio,
        state: &State,
        k: &str,
        v: &str,
    ) -> Result<bool> {
        if k=="le" && v=="hud" {
            let dir=self.fixture_settings.clone().unwrap_or_else(||root().join("Data"));
            update_setting(&dir,"MenuHud",(!u.get_menu_hud()).into())?;
            u.set_menu_hud(!u.get_menu_hud());
            return Ok(true);
        }
        if self.popup.is_empty() && self.edit.is_empty() && self.menu_panel.is_some()
            && matches!(k,"le"|"pageup"|"pagedown"|"escape") {
            if self.menu_text != state.borrow().profile.text || u.get_stale_mapping() {
                return Ok(true);
            }
            self.layout = self.menu_panel.take();
            if let Some(panel) = &mut self.layout { panel.version = state.borrow().version; }
            self.popup = "layoutedit".into();
        }
        if self.popup != "layoutedit" && self.key_mode != 4 {
            self.layout = None;
            if k == "layoutedit" {
                self.open_layout(u, state, v)?;
                return Ok(true);
            }
            return Ok(k == "le");
        }
        let Some(editor) = self.layout.as_ref() else {
            self.clear_layout(u);
            return Ok(true);
        };
        if let Err(e) = editor.check(u, state) {
            self.clear_layout(u);
            return Err(e);
        }
        if self.key_mode == 4 {
            if !self.edit.is_empty() {
                if matches!(k, "cancelentry" | "dismiss" | "escape") {
                    u.set_entry(editor.pick_label.as_str().into());
                    self.edit.clear();
                    self.edit_cmd.clear();
                    return Ok(true);
                }
                if k == "ok" && self.edit_cmd == "picksearch" {
                    self.command_page = 0;
                    self.filter = u.get_entry().trim().to_string();
                    u.set_entry(editor.pick_label.as_str().into());
                    self.edit.clear();
                    self.edit_cmd.clear();
                    return Ok(true);
                }
                return Ok(k != "ok" && k != "mousereturn");
            }
            if self.listen && matches!(k, "dismiss" | "escape") {
                self.listen = false;
                return Ok(true);
            }
            if editor.menu_picker() && self.edit.is_empty()
                && (matches!(k,"dismiss"|"escape"|"closequick"|"pageup"|"pagedown"|"undo"|"redo")
                    || (k=="le" && v!="more")) {
                let editor = self.layout.as_mut().ok_or("请选择菜单项")?;
                let part = editor.alternate.take().ok_or("请选择菜单项")?.part;
                editor.pick = None;
                self.popup = "layoutedit".into();
                self.filter.clear();
                self.key_mode = 0;
                self.listen = false;
                u.set_entry("".into());
                if k=="le" && v=="advanced" {
                    if let Op::To(page) = editor.list.rows[part].controls[0].op.clone() {
                        editor.visit(u, &state.borrow().profile, page)?;
                    }
                    return Ok(true);
                }
                if matches!(k,"dismiss"|"escape"|"closequick") { return Ok(true); }
                return self.layout_event(u,state,k,v);
            }
            if let Some(a) = editor.alternate.as_ref() {
                match k {
                    "shiftpress" | "shiftpull" => {
                        if let Ok(j) = v.parse::<usize>() {
                            let (part, press) = match k {
                                "shiftpress" if j < 6 => (a.part, j),
                                "shiftpull"
                                    if a.source.ends_with("_trigger") && matches!(j, 0 | 5) =>
                                {
                                    (j, a.press)
                                }
                                _ => return Ok(true),
                            };
                            self.focus_shift_key(u, state, part, press)?;
                        }
                        return Ok(true);
                    }
                    "shiftclear" => {
                        if let Some(Fire::Replace(n)) = editor.pick.clone() {
                            let set = editor.set;
                            self.layout
                                .as_mut()
                                .ok_or("目标已变化，请重新选择")?
                                .apply(u, state, |p| n.remove(p, set))?;
                        }
                        self.refresh_shift_binding(u, state)?;
                        return Ok(true);
                    }
                    "dismiss" | "escape" | "closequick" => {
                        self.clear_layout(u);
                        return Ok(true);
                    }
                    "pad" | "quickgyro" | "qpad" | "qcenter" | "source" | "nav" | "undo"
                    | "redo" | "apply" | "savechanges" | "sync" | "retrylayout" | "quit"
                    | "min" | "max" => {
                        self.clear_layout(u);
                        return Ok(false);
                    }
                    _ => {}
                }
            }
            if k == "listen" {
                self.listen = !self.listen;
                return Ok(true);
            }
            if matches!(
                k,
                "key" | "special" | "syscmd" | "picksearch" | "picktab" | "commandset" | "cmdpage"
            ) {
                if let Some(editor) = self.layout.as_mut() {
                    editor.pick_label = u.get_entry().trim().to_owned();
                }
                self.listen = false;
                return Ok(false);
            }
            if !matches!(k, "dismiss" | "escape" | "le") {
                return Ok(true);
            }
            let editor = self.layout.as_mut().ok_or("目标已变化，请重新选择")?;
            let target = editor.pick.clone().ok_or("未找到指令")?;
            if k == "le" && v == "more" {
                editor.visit(u, &state.borrow().profile, Page::More(target))?;
            }
            editor.pick = None;
            editor.alternate = None;
            self.popup = "layoutedit".into();
            self.filter.clear();
            self.key_mode = 0;
            self.listen = false;
            u.set_entry("".into());
            return Ok(true);
        }
        if matches!(
            k,
            "apply" | "savechanges" | "sync" | "retrylayout" | "quit" | "min" | "max"
        ) && self.edit.is_empty()
        {
            self.clear_layout(u);
            return Ok(false);
        }
        let mut editor = self.layout.take().ok_or("目标已变化，请重新选择")?;
        let result = editor.operate(self, u, state, k, v);
        // Disabling the alternate (or undoing its creation) must not turn an
        // alternate-only editor into an editor for the normal bindings.
        let removed = editor.active.strip_prefix("shift:").is_some_and(|src| {
            !state
                .borrow()
                .profile
                .sets
                .get(editor.set)
                .is_some_and(|set| set.shifts.iter().any(|link| link.source == src))
        });
        if self.popup == "shift" {
            // The direct controls own the next edit, not this old page.
            return result.map(|_| true);
        }
        if matches!(result, Ok(false)) || removed {
            self.clear_layout(u);
        } else {
            self.layout = Some(editor);
        }
        result.map(|_| true)
    }

    pub(in crate::desktop) fn rename_layout_binding(
        &mut self, u: &Studio, state: &State, label: &str,
    ) -> Result<()> {
        let editor = self.layout.as_mut().ok_or("目标已变化，请重新选择")?;
        let Some(Fire::Replace(node) | Fire::Legacy(node)) = editor.pick.clone() else {
            return Err("请先选择要绑定的指令，再保存显示名".into());
        };
        let raw = layout::component(&editor.pick_text, 1, label)?;
        let set = editor.set;
        editor.apply(u, state, |p| Edit::Put(node, raw.clone()).apply(p, set))?;
        editor.pick_text = raw;
        editor.pick_label = label.to_owned();
        if editor.alternate.is_some() {
            self.refresh_shift_binding(u, state)?;
        }
        Ok(())
    }

    pub(in crate::desktop) fn assign_layout(
        &mut self,
        u: &Studio,
        state: &State,
        cmd: &str,
    ) -> Result<()> {
        let editor = self.layout.as_mut().ok_or("目标已变化，请重新选择")?;
        let target = editor.pick.clone().ok_or("未找到指令")?;
        let i = editor.set;
        let label = if self.edit.is_empty() {
            u.get_entry().trim().to_owned()
        } else {
            editor.pick_label.clone()
        };
        let mut replacement = None;
        let keep_picker = editor.is_shift() && editor.alternate.is_none();
        editor.apply(u, state, |p| {
            if keep_picker {
                let root = crate::vdf::read(&p.text)?;
                replacement = Some(target.replacement_target(&root, layout::preset(&root, p, i)?));
            }
            target.bind(p, i, cmd, &label)
        })?;
        if editor.alternate.is_some() {
            return self.refresh_shift_binding(u, state);
        }
        let p = &state.borrow().profile;
        while matches!(
            editor.page,
            Page::More(_) | Page::Add(_) | Page::SetTargets(_) | Page::GameActions(_)
        ) {
            editor.back(u, p)?;
        }
        if let Some(next) = replacement {
            let root = crate::vdf::read(&p.text)?;
            let pre = layout::preset(&root, p, i)?;
            if let Some(raw) = next.original(&root, pre)
                && raw.split(',').next().unwrap_or("").trim() == cmd.trim()
                && !bindings::locked(raw)
            {
                editor.pick_text = raw.to_owned();
                editor.pick = Some(next);
                editor.pick_label = raw.split(',').nth(1).unwrap_or("").trim().to_owned();
                self.listen = false;
                self.popup = "picker".into();
                u.set_entry(editor.pick_label.as_str().into());
                return editor.rebuild(u, p);
            }
        }
        editor.pick = None;
        self.popup = "layoutedit".into();
        self.key_mode = 0;
        self.listen = false;
        self.filter.clear();
        u.set_entry("".into());
        editor.rebuild(u, p)
    }
}

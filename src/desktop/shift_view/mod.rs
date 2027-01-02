//! Direct manipulation of a single source's alternate behavior. Picking a
//! button/behavior is a draft. Only the last step writes an undoable change.
use super::*;
use crate::{
    advanced::{layout, menus},
    i18n::tr,
    profile::Shift,
};
use layout_editor::Selection;
mod diagram;
mod view;
pub(super) use diagram::Diagram;
pub(super) use view::{badge, modifier, short_label};

#[derive(Default)]
pub(super) struct Panel {
    pending: Option<Draft>,
    resume: Option<Resume>,
}

enum Resume {
    Dock,
    Binding { part: usize, press: usize, sub: usize, page: usize, filter: String },
}

struct Draft {
    version: u64,
    set: usize,
    source: &'static str,
    pane: Pane,
    key: Option<&'static str>,
    mode: Option<usize>,
    options: Vec<Choice>,
    first: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pane {
    Sources,
    Ready,
    Key,
    Mode,
    Remove,
}

enum Choice {
    Mode(&'static str, &'static str),
    Menu(String, String),
    Create(usize, String),
}

fn areas() -> impl Iterator<Item = (&'static str, &'static str)> {
    layout::SOURCES
        .iter()
        .copied()
        .filter(|(s, _)| layout::shiftable(s))
}
fn area(s: &str) -> Option<&'static str> {
    areas().find(|(key, _)| *key == s).map(|(key, _)| key)
}
fn enabled<'a>(u: &Studio, p: &'a Profile) -> &'a [Shift] {
    p.sets
        .get(u.get_set_index() as usize)
        .map_or(&[], |s| &s.shifts)
}
pub(super) fn has_settings(p: &Profile, set: usize, source: &str) -> bool {
    p.sets.get(set).is_some_and(|s| {
        s.shifts.iter().any(|item| item.source == source && item.menu.is_none())
    })
}

fn options(root: &crate::vdf::Entry, source: &str) -> Vec<Choice> {
    let mut items: Vec<_> = layout::modes(source)
        .into_iter()
        .filter(|(key, _)| *key != "disabled")
        .map(|(key, label)| Choice::Mode(key, label))
        .collect();
    // Keep the common stick modes first, then creation and saved menus.
    // Rare camera/scroll modes must not push all saved menus off page one.
    let mut extra=Vec::new();
    if matches!(source,"joystick"|"right_joystick") {
        let common=advanced::quick_modes(source).iter().filter(|m|m.0!="disabled").count();
        extra=items.split_off(common);
    }
    for (i, label) in ["径向菜单","触摸菜单","快捷栏"].iter().enumerate() {
        if layout::menu_source(source,layout::MENU_TYPES[i]) {
            items.push(Choice::Create(i,tr(&format!("创建{label}"))));
        }
    }
    for menu in root
        .all("group")
        .filter(|g| advanced::menu(g) && layout::menu_source(source, g.text("mode")))
    {
        items.push(Choice::Menu(
            menu.text("id").into(),
            format!("{} · {}", crate::i18n::tr(match menu.text("mode") {
                "radial_menu"=>"径向菜单", "touch_menu"=>"触摸菜单", _=>"快捷栏"
            }), menus::title(menu)),
        ));
    }
    items.extend(extra);
    items
}

pub(super) fn create_shift_menu(p: &Profile, set:usize, source:&str, kind:usize, key:Option<&str>) -> Result<Profile,String> {
    let name = format!("{} {}", crate::i18n::tr(["径向菜单","触摸菜单","快捷栏"][kind]),p.menus().len()+1);
    let q=p.virtual_edit(set,kind,0,"newmenu",&name)?;
    let tree=crate::vdf::read(&q.text)?;
    let menu=tree.all("group").filter(|g|advanced::menu(g)).last().ok_or("请选择虚拟菜单")?;
    let id=menu.text("id");
    match key {
        Some(k)=>q.shift_to_menu(set,source,k,id),
        None=>layout::Zone::Source(source.into(),true).retarget_shift(&q,set,"reference",Some(id))
    }
}

impl Draft {
    fn new(
        p: &Profile,
        version: u64,
        set: usize,
        source: &'static str,
        pane: Pane,
    ) -> Result<Self, String> {
        let current = p
            .sets
            .get(set)
            .ok_or("无效操作集")?
            .shifts
            .iter()
            .find(|s| s.source == source);
        let key = current.and_then(|shift| {
            let [key] = shift.modifiers.as_slice() else {
                return None;
            };
            layout::MODIFIERS.iter().copied().find(|&name| name == key)
        });
        let mut choices = vec![];
        let mut mode = None;
        // Reassigning only a key needs no parse or menu enumeration. Resolve
        // both the choices and any selected menu from a single snapshot.
        if pane == Pane::Mode || (pane == Pane::Key && current.is_none()) {
            let root = crate::vdf::read(&p.text)?;
            choices = options(&root, source);
            if let Some(shift) = current {
                if shift.menu.is_some() {
                    let group = layout::by_id(&root, &shift.id)?;
                    if let Some(menu) = menus::resolve(&root, group) {
                        mode = choices
                            .iter()
                            .position(|c| matches!(c, Choice::Menu(id,_) if id==menu.text("id")));
                    }
                } else {
                    mode = choices
                        .iter()
                        .position(|c| matches!(c, Choice::Mode(id,_) if *id==shift.mode));
                }
            } else if choices.len() == 1 {
                mode = Some(0);
            }
        }
        Ok(Self {
            version,
            set,
            source,
            pane,
            key,
            mode,
            options: choices,
            first: mode.unwrap_or(0) / view::PAGE * view::PAGE,
        })
    }
}

impl Panel {
    pub(super) fn menu_help(&self, index: usize) -> Option<crate::ui::HelpCard> {
        match self.pending.as_ref()?.options.get(index)? {
            Choice::Create(kind, _) => hints::action_help(["le:ring-guide","le:grid-guide","le:bar-guide"][*kind]),
            Choice::Menu(_, title) => Some(hints::card(title,"按住激活键时使用这份菜单，松开恢复原映射。","修改菜单项会同步影响引用它的其他输入。","应用到 Steam 后生效。")),
            _ => None,
        }
    }
    pub(super) fn behavior(&self, index: usize) -> Option<&'static str> {
        match self.pending.as_ref()?.options.get(index)? {
            Choice::Mode(mode, _) => Some(mode),
            Choice::Create(..) | Choice::Menu(..) => None,
        }
    }
    pub(super) fn clear(&mut self) {
        self.pending = None;
        self.resume = None;
    }
    pub(super) fn stale(&self, u: &Studio, v: u64) -> bool {
        !self
            .pending
            .as_ref()
            .is_some_and(|d| d.version == v && d.set == u.get_set_index() as usize)
    }
}

fn representative(u: &Studio, state: &State, source: &str) {
    if layout::source_key(&u.get_input_name()) == source {
        return;
    }
    let name = match source {
        "button_diamond" => "下方键",
        "dpad" => "方向上",
        "joystick" | "right_joystick" => {
            let g = if source == "joystick" {
                "左摇杆"
            } else {
                "右摇杆"
            };
            let mode = state
                .borrow()
                .profile
                .quick_mode(u.get_set_index() as usize, g)
                .unwrap_or_default();
            u.invoke_hot(behavior::selection(g, &mode, "").into());
            return;
        }
        "gyro" => "陀螺仪",
        "left_trigger" => "左扳机",
        "right_trigger" => "右扳机",
        "left_trackpad" => "左触控板",
        "center_trackpad" => "中触控板",
        "right_trackpad" => "触控板",
        _ => return,
    };
    u.invoke_hot(name.into());
}

impl Desk {
    fn leave_shift(&mut self) {
        self.shifts.clear();
        self.popup.clear();
    }

    fn current_area(&self, u: &Studio) -> Option<&'static str> {
        if self.commands_open() && self.key_mode == 4 {
            return self
                .layout
                .as_ref()?
                .shift_source()
                .and_then(area);
        }
        area(layout::source_key(&u.get_input_name()))
    }

    pub(super) fn open_shift_panel(
        &mut self,
        u: &Studio,
        state: &State,
        name: &str,
        key: bool,
    ) -> Result<(), String> {
        let source = area(name).ok_or("此输入不支持模式切换")?;
        let set = u.get_set_index() as usize;
        let e = state.borrow();
        if set >= e.profile.base_set_count() {
            return Err("请选择唯一的基础操作集".into());
        }
        let pane = if enabled(u, &e.profile).iter().any(|s| s.source == source) {
            if key { Pane::Key } else { Pane::Mode }
        } else {
            Pane::Ready
        };
        let draft = Draft::new(&e.profile, e.version, set, source, pane)?;
        drop(e);
        self.clear_layout(u);
        representative(u, state, source);
        self.shifts.pending = Some(draft);
        self.shifts.resume = key.then_some(Resume::Dock);
        self.popup = "shift".into();
        Ok(())
    }

    fn resume_shift(&mut self, u: &Studio, state: &State) -> Result<(), String> {
        let source = self.shifts.pending.as_ref().map(|d| d.source);
        let resume = self.shifts.resume.take();
        self.leave_shift();
        let Some(source) = source else { return Ok(()) };
        match resume {
            Some(Resume::Dock) => {
                let prefix = if has_settings(&state.borrow().profile, u.get_set_index() as usize, source) {
                    "settings:"
                } else { "" };
                self.open_layout(u, state, &format!("{prefix}shift:{source}"))?;
            }
            Some(Resume::Binding { part, press, sub, page, filter }) => {
                self.open_layout(u, state, &format!("shift:{source}"))?;
                u.set_input_name("".into());
                u.set_selected(-1);
                self.focus_shift_key(u, state, part, press)?;
                self.sub = sub;
                self.command_page = page;
                self.filter = filter;
            }
            None => {}
        }
        Ok(())
    }

    pub(super) fn shift_action(
        &mut self,
        u: &Studio,
        state: &State,
        k: &str,
        v: &str,
    ) -> Result<bool, String> {
        if self.popup == "shift" {
            if self.shifts.stale(u, state.borrow().version)
                || !u.get_layout_loaded()
                || u.get_stale_mapping()
            {
                self.leave_shift();
                return Ok(k == "shift");
            }
            if matches!(k, "dismiss" | "escape" | "cancelentry") || (k == "shift" && v == "cancel")
            {
                self.resume_shift(u, state)?;
                return Ok(true);
            }
            if matches!(k, "pageup" | "pagedown") {
                return self.choose_shift(u, state, if k == "pageup" { "up" } else { "down" });
            }
            // While choosing a key, also accept a click on the real controller
            // drawing. No change to the normal command on that key.
            if let Some(d) = self.shifts.pending.as_mut()
                && (d.pane == Pane::Key || (d.pane == Pane::Mode && d.key.is_none()))
            {
                let picked = match k {
                    "pad" => v.parse::<usize>().ok().and_then(|i| NAMES.get(i).copied()),
                    "source" => Some(v),
                    "qpad" => Some("左触控板"),
                    "qcenter" => Some("中触控板"),
                    _ => None,
                };
                if let Some(key) = picked.filter(|b| layout::MODIFIERS.contains(b)) {
                    // The diagram is an explicit shortcut to the modifier tab.
                    d.pane = Pane::Key;
                    return self.choose_shift(u, state, &format!("button:{key}"));
                }
            }
            if k == "shift" && !v.starts_with("input:") && !v.starts_with("open:") && v != "areas" {
                return self.choose_shift(u, state, v);
            }
            if k == "block" {
                return Ok(true);
            }
            self.leave_shift();
        }
        if k != "shift" {
            return Ok(false);
        }
        if u.get_page() != 0
            || u.get_stale_mapping()
            || !self.edit.is_empty()
            || u.get_timeline()
            || !u.get_layout_loaded()
        {
            return Ok(true);
        }
        let (op, name) = v.split_once(':').unwrap_or((v, ""));
        let (name, part) = name.split_once(':').unwrap_or((name, "0"));
        let Some(source) = area(name).or_else(|| (op == "areas").then_some("button_diamond"))
        else {
            return Ok(true);
        };
        if op == "input" && matches!(source, "joystick" | "right_joystick") && part == "0" {
            return Ok(true);
        }
        if matches!(op, "toggle" | "key" | "mode") && self.current_area(u) != Some(source) {
            return Ok(true);
        }
        // A queued click from an old frame must not start a new shift
        // after the user has switched it off or cancelled the draft.
        if matches!(op, "key" | "mode")
            && !enabled(u, &state.borrow().profile)
                .iter()
                .any(|s| s.source == source)
        {
            return Ok(true);
        }
        let resume = self.layout.as_ref().filter(|e| op == "key" && e.is_shift()).map(|e| {
            match e.shift_press() {
                Some((part, press)) => Resume::Binding {
                    part, press, sub: self.sub, page: self.command_page, filter: self.filter.clone(),
                },
                None => Resume::Dock,
            }
        });
        if self.commands_open()
            && (self.key_mode == 0 || self.layout.as_ref().is_some_and(|e| e.is_shift()))
        {
            self.clear_layout(u);
        }
        if !self.popup.is_empty() {
            return Ok(true);
        }
        self.listen = false;
        let e = state.borrow();
        let set = u.get_set_index() as usize;
        if set >= e.profile.base_set_count() {
            return Ok(true);
        }
        let active = enabled(u, &e.profile).iter().any(|s| s.source == source);
        let pane = match op {
            "areas" => Pane::Sources,
            "toggle" if active => Pane::Remove,
            "toggle" | "key" => Pane::Key,
            "mode" => Pane::Mode,
            "input" | "open" if active => {
                let Ok(part @ 0..=4) = part.parse::<usize>() else {
                    return Ok(true);
                };
                if op=="open" && enabled(u,&e.profile).iter().any(|s|s.source==source && s.menu.is_some()){
                    let tree=crate::vdf::read(&e.profile.text)?;
                    let pre=layout::preset(&tree,&e.profile,set)?;
                    let zone=layout::Zone::Source(source.into(),true);
                    let menu=zone.find(&tree,pre)?.and_then(|g|menus::resolve(&tree,g)).ok_or("请选择虚拟菜单")?;
                    let route=format!("menu-id:{}",menu.text("id"));
                    drop(e);
                    representative(u,state,source);
                    self.open_layout(u,state,&route)?;
                    return Ok(true);
                }
                drop(e);
                if op == "open" {
                    if has_settings(&state.borrow().profile, set, source) {
                        self.open_layout(u, state, &format!("settings:shift:{source}"))?;
                    } else {
                        self.open_layout(u, state, &format!("shift:{source}"))?;
                    }
                    return Ok(true);
                }
                self.open_layout(u, state, &format!("shift:{source}"))?;
                u.set_input_name("".into());
                u.set_selected(-1);
                self.focus_shift_key(u, state, part, 0)?;
                return Ok(true);
            }
            _ => return Ok(true),
        };
        self.shifts.pending = Some(Draft::new(&e.profile, e.version, set, source, pane)?);
        // Selecting an already bound input calls back into the editor.
        drop(e);
        if op != "areas" && u.get_input_name().is_empty() {
            representative(u, state, source);
        }
        self.shifts.resume = resume;
        self.popup = "shift".into();
        Ok(true)
    }

    fn choose_shift(&mut self, u: &Studio, state: &State, v: &str) -> Result<bool, String> {
        let Some(d) = self.shifts.pending.as_mut() else {
            return Ok(true);
        };
        let (op, name) = v.split_once(':').unwrap_or((v, ""));
        let (source, set) = (d.source, d.set);
        if d.pane == Pane::Sources {
            if op == "area"
                && let Some(src) = area(name)
            {
                let e = state.borrow();
                if enabled(u, &e.profile).iter().any(|s| s.source == src) {
                    drop(e);
                    self.leave_shift();
                    return self.shift_action(u, state, "shift", &format!("open:{src}"));
                }
                if src == "left_gyro" {
                    // This source has no physical hit area on a single gyro pad.
                    *d = Draft::new(&e.profile, e.version, set, src, Pane::Ready)?;
                } else {
                    drop(e);
                    self.leave_shift();
                    representative(u, state, src);
                }
            }
            return Ok(true);
        }
        let selection = Selection::read(u);
        let active = enabled(u, &state.borrow().profile)
            .iter()
            .any(|s| s.source == source);
        if op == "toggle" && name == source {
            if d.pane == Pane::Ready && !active {
                let e = state.borrow();
                *d = Draft::new(&e.profile, e.version, set, source, Pane::Key)?;
            } else if active && d.pane != Pane::Remove {
                d.pane = Pane::Remove;
            } else {
                self.leave_shift();
            }
            return Ok(true);
        }
        if d.pane == Pane::Ready {
            return Ok(true);
        }
        if matches!(op, "key" | "mode") && name == source {
            let pane = if op == "key" { Pane::Key } else { Pane::Mode };
            if d.options.is_empty() && (pane == Pane::Mode || !active) {
                let e = state.borrow();
                *d = Draft::new(&e.profile, e.version, set, source, pane)?;
            } else {
                d.pane = pane;
            }
            return Ok(true);
        }
        if d.pane == Pane::Remove {
            if op != "remove" || !active {
                return Ok(true);
            }
            apply_change(u, state, set, |p| p.set_mode_shift(set, source, "", ""))?;
        } else {
            match op {
                "up" | "down" if d.pane == Pane::Mode => {
                    if op == "up" {
                        d.first = d.first.saturating_sub(view::PAGE);
                    } else if d.first + view::PAGE < d.options.len() {
                        d.first += view::PAGE;
                    }
                    return Ok(true);
                }
                "button" if d.pane == Pane::Key => {
                    let Some(&key) = layout::MODIFIERS.iter().find(|&&k| k == name) else {
                        return Ok(true);
                    };
                    if active {
                        apply_change(u, state, set, |p| p.rebind_shift(set, source, key))?;
                    } else {
                        d.key = Some(key);
                        if d.mode.is_none() {
                            return Ok(true);
                        }
                    }
                }
                "choose" if d.pane == Pane::Mode => {
                    let Ok(index) = name.parse::<usize>() else {
                        return Ok(true);
                    };
                    if !(d.first..d.first + view::PAGE).contains(&index) {
                        return Ok(true);
                    }
                    let Some(choice) = d.options.get(index) else {
                        return Ok(true);
                    };
                    if active {
                        if Some(index) != d.mode {
                            apply_change(u, state, set, |p| {
                                let zone = layout::Zone::Source(source.into(), true);
                                match choice {
                                    Choice::Create(kind,_)=>create_shift_menu(p,set,source,*kind,None),
                                    Choice::Mode(mode, _) => {
                                        zone.retarget_shift(p, set, mode, None)
                                    }
                                    Choice::Menu(id, _) => {
                                        zone.retarget_shift(p, set, "reference", Some(id))
                                    }
                                }
                            })?;
                        }
                    } else {
                        d.mode = Some(index);
                        if d.key.is_none() {
                            return Ok(true);
                        }
                    }
                }
                _ => return Ok(true),
            }
            if !active {
                let (Some(key), Some(target)) = (d.key, d.mode.and_then(|i| d.options.get(i)))
                else {
                    return Ok(true);
                };
                apply_change(u, state, set, |p| {
                    let next = match target {
                        Choice::Create(kind,_)=>create_shift_menu(p,set,source,*kind,Some(key))?,
                        Choice::Mode(mode, _) => p.set_mode_shift(set, source, key, mode)?,
                        Choice::Menu(id, _) => p.shift_to_menu(set, source, key, id)?,
                    };
                    if !next.sets[set].shifts.iter().any(|s| {
                        s.source == source && s.modifiers.len() == 1 && s.modifiers[0] == key
                    }) {
                        return Err("激活键未生效，已保留原有映射".into());
                    }
                    Ok(next)
                })?;
            }
        }
        let chose_behavior = d.pane == Pane::Mode || (!active && d.pane == Pane::Key);
        let created = d.mode.and_then(|i|d.options.get(i)).is_some_and(|c|matches!(c,Choice::Create(..))) && !active
            || active && op=="choose" && name.parse::<usize>().ok().and_then(|i|d.options.get(i)).is_some_and(|c|matches!(c,Choice::Create(..)));
        selection.restore(u);
        if created {
            self.leave_shift();
            let tree=crate::vdf::read(&state.borrow().profile.text)?;
            if let Some(g)=tree.all("group").filter(|g|advanced::menu(g)).last(){
                self.open_layout(u,state,&format!("menu-id:{}",g.text("id")))?;
            }
            return Ok(true);
        }
        if active && op == "button" {
            self.resume_shift(u, state)?;
        } else {
            self.leave_shift();
        }
        // Keep key-oriented controls ready for the next press after choosing a mode.
        // Gyros have no ordinary press target, so go straight to their settings.
        if chose_behavior && source.ends_with("gyro")
            && has_settings(&state.borrow().profile, set, source)
        {
            self.open_layout(u, state, &format!("settings:shift:{source}"))?;
        }
        Ok(true)
    }
}

#[test]
fn create_menu_on_shift_and_retarget_without_changing_primary() {
    let p=Profile::parse(r#""controller_mappings" {
        "group" { "id" "0" "mode" "switches" "inputs" {} }
        "group" { "id" "1" "mode" "joystick_move" }
        "preset" { "id" "0" "group_source_bindings" { "0" "switch active" "1" "right_joystick active" } }
    }"#.into()).unwrap();
    let mut q=p;
    for (kind,mode) in ["radial_menu","touch_menu","hotbar"].iter().enumerate(){
        q=create_shift_menu(&q,0,"right_joystick",kind,(kind==0).then_some("左肩键")).unwrap();
        let tree=crate::vdf::read(&q.text).unwrap();
        let pre=layout::preset(&tree,&q,0).unwrap();
        let shifted=layout::Zone::Source("right_joystick".into(),true).find(&tree,pre).unwrap().unwrap();
        assert_eq!(menus::resolve(&tree,shifted).unwrap().text("mode"),*mode);
        assert_eq!(layout::Zone::source("right_joystick").find(&tree,pre).unwrap().unwrap().text("mode"),"joystick_move");
        assert_eq!(q.sets[0].shifts[0].modifiers,["左肩键"]);
        let bound=q.virtual_edit(0,kind,0,"vmpick","key_press K").unwrap();
        let moved=bound.virtual_edit(0,kind,0,"vmswap","3").unwrap();
        assert_ne!(bound.text,moved.text);
        assert_eq!(moved.virtual_edit(0,kind,3,"vmswap","0").unwrap().text,bound.text);
    }
}

#[test]
fn menu_compatibility_in_primary_and_shift() {
    let mut p=Profile::parse(r#""controller_mappings" {
        "group" { "id" "0" "mode" "switches" "inputs" {} }
        "preset" { "id" "0" "group_source_bindings" { "0" "switch active" } }
    }"#.into()).unwrap();
    for i in 0..3 { p=p.virtual_edit(0,i,0,"newmenu",&format!("M{i}")).unwrap(); }
    let root=crate::vdf::read(&p.text).unwrap();
    for (source,mask) in [("joystick",7),("right_joystick",7),("left_trackpad",7),("right_trackpad",7),("center_trackpad",7),("gyro",2),("left_gyro",2),("button_diamond",5),("dpad",5),("left_trigger",0)] {
        let choices=options(&root,source);
        let quick=super::behavior::compatible(&p,source);
        for (i,g) in root.all("group").filter(|g|advanced::menu(g)).enumerate() {
            let id=g.text("id");
            let yes=mask & (1<<i)!=0;
            assert_eq!(quick.iter().any(|(j,_)|*j==i),yes,"{source} {i}");
            assert_eq!(choices.iter().any(|c|matches!(c,Choice::Create(j,_) if *j==i)),yes);
            assert_eq!(choices.iter().any(|c|matches!(c,Choice::Menu(j,_) if j==id)),yes);
            let regular=p.link_menu(0,source,i);
            assert_eq!(regular.is_ok(),yes,"{source} {i} {:?}",regular.err());
            let shifted=p.shift_to_menu(0,source,"左肩键",id);
            assert_eq!(shifted.is_ok(),yes,"{source} {i} {:?}",shifted.err());
        }
    }
}

//! The same editor and command picker are used by the desktop and the overlay.
//! Views are built only when opened, navigated or edited. Frame redraws read
//! a bounded page of cached rows and never parse the VDF or talk to Steam.
use super::*;
use crate::advanced::{
    layout::{self, Fire, GameAction, Node, Zone},
    menus,
};
use crate::{i18n::tr, vdf::Entry};
use motion::{Field, Kind};
mod board;
mod actions;

pub(super) fn bind_menu(p:&Profile,i:usize,source:&str,key:&str,id:&str)->Result<Profile>{
    Edit::Activate(id.into(),source.into(),key.into()).apply(p,i)
}

pub(super) fn set_menu_fire(p:&Profile,i:usize,source:&str,value:&str)->Result<Profile>{
    let root=crate::vdf::read(&p.text)?;
    let pre=layout::preset(&root,p,i)?;
    let menu=Zone::Source(source.into(),true).find(&root,pre)?
        .and_then(|g|menus::resolve(&root,g)).ok_or("未关联菜单")?;
    if !matches!(value,"0"|"2") && (matches!(menu.text("mode"),"hotbar"|"hotbar_menu") || !matches!(value,"1"|"3")){
        return Err("该菜单不支持此确认方式".into());
    }
    let field=Zone::Menu(menu.text("id").into()).node().child("settings").child("touchmenu_button_fire_type");
    Edit::Put(field,value.into()).apply(p,i)
}

pub(super) use actions::Selection;
mod bindings;
mod camera;
mod catalog;
mod extra;
mod fields;
mod inline;
pub(super) use inline::Inline;
mod help;
pub(crate) mod icons;
mod native_gyro;
mod overview;
mod pages;
mod shift_key;
pub(super) use overview::Overview;
#[cfg(test)]
mod tests;
mod view;

type Result<T> = std::result::Result<T, String>;

#[derive(Clone)]
enum Page {
    Source(Zone),
    Modes(Zone),
    Settings(Node),
    Input(Node),
    Press(Node),
    Add(Node),
    ChangePress(Node),
    Binding(Node),
    Icons(Node),
    More(Fire),
    Extra(Fire, extra::Group),
    Light(Fire, extra::Light),
    Camera(Fire, camera::Camera),
    SetTargets(Fire),
    GameActions(Fire),
    Analog(Zone),
    Choice(Node, Field),
    Mask(Node),
    Modifier(Node),
    Menus(Option<String>),
    Menu(String),
    Links(String),
    MenuArt(Node),
    GridSize(String),
    Global,
    Cursor(usize),
    Other,
    Confirm(String, Box<Op>),
}

#[derive(Clone)]
enum Ask {
    Field(Node, Field),
    Value(Node),
    Meta(Node, usize),
    Name(usize),
    NewMenu(usize, Option<String>),
    RawBinding(Node),
    Light(bool),
    Camera(camera::Adjust),
}

#[derive(Clone)]
enum Edit {
    NativeGyro(Zone, usize),
    Put(Node, String),
    Delete(Node),
    Move(Node, Node),
    Enable(Node, bool),
    Retime(Node, String),
    Bind(Fire, String),
    Mode(Zone, String),
    Route(Zone, Option<GameAction>),
    Cursor(usize, usize),
    Activate(String,String,String),
    Menu(usize, usize, &'static str, String),
}

#[derive(Clone)]
enum Op {
    MenuKey(Node),
    To(Page),
    Shift(String),
    Back,
    Modify(Edit),
    Then(Edit, Page),
    Prompt(Ask, String, String),
    Pick(Fire),
    Light(extra::Light),
    Camera(camera::Camera),
}

struct Button {
    text: String,
    op: Op,
    color: u32,
    ink: u32,
    swatch: bool,
}
impl Button {
    fn new(text: impl ToString, op: Op) -> Self {
        Self {
            text: text.to_string(),
            op,
            color: KEY,
            ink: INK,
            swatch: false,
        }
    }
    fn highlight(mut self) -> Self {
        self.color = BLUE;
        self.ink = WHITE;
        self
    }
    fn remove(mut self) -> Self {
        self.color = ROW;
        self.ink = 0xff9c88;
        self
    }
    fn to(label: &str, page: Page) -> Self {
        Self::new(tr(label), Op::To(page))
    }
    fn delete(label: &str, edit: Edit) -> Self {
        Self::to("移除", Page::Confirm(tr(label), Box::new(Op::Modify(edit)))).remove()
    }
}

struct Row {
    title: String,
    note: String,
    controls: Vec<Button>,
}

#[derive(Default)]
struct List {
    // Original row IDs, grouped for display only. Names need not be unique.
    menu_columns: [Vec<usize>; 3],
    board: Option<board::Board>,
    fire: Vec<Button>,
    auto_fire: bool,
    title: String,
    note: String,
    rows: Vec<Row>,
    tabs: Vec<Button>,
}
impl List {
    fn header(&mut self, title: impl ToString, note: impl ToString) {
        self.title = title.to_string();
        self.note = note.to_string();
    }
    fn row(&mut self, title: impl ToString, note: impl ToString, controls: Vec<Button>) {
        self.rows.push(Row {
            title: title.to_string(),
            note: note.to_string(),
            controls,
        });
    }
    fn link(&mut self, title: impl ToString, note: impl ToString, page: Page) {
        self.row(title, note, vec![Button::to("编辑", page)]);
    }
}

struct Context<'a> {
    u: &'a Studio,
    p: &'a Profile,
    set: usize,
    root: &'a Entry,
    pre: &'a Entry,
}

pub(super) struct Layout {
    version: u64,
    set: usize,
    page: Page,
    history: Vec<(Page, usize)>,
    list: List,
    first: usize,
    active: String,
    pending: Option<Ask>,
    pick: Option<Fire>,
    alternate: Option<shift_key::Alternate>,
    pick_label: String,
    pub(super) pick_text: String,
    gallery: Option<icons::Gallery>,
}

impl Layout {
    pub(in crate::desktop) fn pick_title(&self) -> String {
        self.shift_title()
            .map_or_else(|| self.list.title.clone(), str::to_owned)
    }
    pub(super) fn collect_icons(&mut self) -> bool {
        self.gallery.as_mut().is_some_and(icons::Gallery::poll)
    }
    fn rebuild(&mut self, u: &Studio, p: &Profile) -> Result<()> {
        let tree = crate::vdf::read(&p.text)?;
        let pre = layout::preset(&tree, p, self.set)?;
        let ctx = Context {
            u,
            p,
            set: self.set,
            root: &tree,
            pre,
        };
        let mut list = List::default();
        ctx.build(&self.page, &mut list)?;
        if !matches!(self.page, Page::Icons(_)) {
            self.gallery = None;
        }
        self.list = list;
        self.first = self.first.min(self.max_first(u));
        Ok(())
    }

    fn visit(&mut self, u: &Studio, p: &Profile, page: Page) -> Result<()> {
        let old = std::mem::replace(&mut self.page, page);
        let first = std::mem::take(&mut self.first);
        if let Err(e) = self.rebuild(u, p) {
            self.page = old;
            self.first = first;
            return Err(e);
        }
        if self.history.len() == 32 {
            self.history.remove(0);
        }
        self.history.push((old, first));
        Ok(())
    }
    fn home(&mut self, u: &Studio, p: &Profile, page: Page) -> Result<()> {
        self.visit(u, p, page)?;
        self.history.clear();
        Ok(())
    }
    fn back(&mut self, u: &Studio, p: &Profile) -> Result<()> {
        while let Some((page, first)) = self.history.pop() {
            self.page = page;
            self.first = first;
            if self.rebuild(u, p).is_ok() {
                return Ok(());
            }
        }
        self.page = match self.active.as_str() {
            "global" => Page::Global,
            "menus" => Page::Menus(None),
            "other" => Page::Other,
            s if s.starts_with("shift:") => Page::Source(Zone::Source(s[6..].into(), true)),
            source => Page::Source(Zone::source(source)),
        };
        self.first = 0;
        self.rebuild(u, p)
    }
}

pub(super) fn name_of(source: &str) -> String {
    tr(layout::SOURCES
        .iter()
        .find(|s| s.0 == source)
        .map_or(source, |s| s.1))
}
pub(super) fn mode_name(source: &str, mode: &str) -> String {
    match mode {
        "radial_menu" => tr("径向菜单"),
        "touch_menu" => tr("触摸菜单"),
        "hotbar" | "hotbar_menu" => tr("快捷栏"),
        _ => tr(layout::modes(source)
            .iter()
            .find(|m| m.0 == mode)
            .map_or(mode, |m| m.1)),
    }
}

fn row_paths<'a>(parent: &Node, section: &'a Entry) -> impl Iterator<Item = (Node, &'a Entry)> {
    let parent = parent.clone();
    let mut positions = std::collections::HashMap::<String, usize>::new();
    section.children.iter().map(move |e| {
        let n = positions.entry(e.name.to_ascii_lowercase()).or_default();
        let path = parent.at(&e.name, *n);
        *n += 1;
        (path, e)
    })
}

impl<'a> Context<'a> {
    fn get(&self, n: &Node) -> Option<&'a Entry> {
        n.get(self.root, self.pre)
    }
    fn value(&self, n: &Node) -> Option<&'a str> {
        n.value(self.root, self.pre)
    }
    fn menu(&self, id: &str) -> Result<(usize, &'a Entry)> {
        let g = layout::by_id(self.root, id)?;
        let idx = self
            .root
            .all("group")
            .filter(|g| advanced::menu(g))
            .position(|m| m.text("id") == id)
            .ok_or("请选择虚拟菜单")?;
        Ok((idx, g))
    }
    fn build(&self, page: &Page, list: &mut List) -> Result<()> {
        match page {
            Page::Source(z) => self.source(list, z)?,
            Page::Modes(z) => self.modes(list, z)?,
            Page::Settings(n) => self.settings(list, n)?,
            Page::Input(n) if matches!(n.zone, Zone::Menu(_)) => return Err("请在右侧映射区选择菜单按键".into()),
            Page::Input(n) => self.input(list, n),
            Page::Press(n) => self.press(list, n)?,
            Page::Add(n) => self.press_type(list, n, false),
            Page::ChangePress(n) => self.press_type(list, n, true),
            Page::Binding(n) => self.binding(list, n, false)?,
            Page::Icons(n) => {
                let cmd = self.value(n).ok_or("未找到绑定")?;
                list.header(tr("选择图标"), cmd.split(',').nth(2).unwrap_or("").trim());
            }
            Page::More(f) => self.more(list, f),
            Page::Extra(f, group) => extra::extra(list, f, *group),
            Page::Light(f, light) => light.page(list, f),
            Page::Camera(f, camera) => camera.page(list, f),
            Page::SetTargets(f) => self.targets(list, f),
            Page::GameActions(f) => self.game_commands(list, f),
            Page::Analog(z) => self.analog(list, z),
            Page::Choice(n, field) => self.choices(list, n, field),
            Page::Mask(n) => self.mask(list, n)?,
            Page::Modifier(n) => self.modifier(list, n),
            Page::Menus(source) => self.menus(list, source.as_deref()),
            Page::Menu(id) => self.menu_view(list, id)?,
            Page::MenuArt(n) => self.binding(list, n, true)?,
            Page::Links(id) => self.links(list, id)?,
            Page::GridSize(id) => self.grid_size(list, id)?,
            Page::Global => self.global(list),
            Page::Cursor(idx) => self.cursor(list, *idx),
            Page::Other => self.other(list),
            Page::Confirm(_, op) if matches!(op.as_ref(), Op::Modify(Edit::Menu(_, _, "vmdel", _))) => {
                if let Op::Modify(Edit::Menu(idx, _, _, _)) = op.as_ref() {
                    self.confirm_menu_delete(list, *idx, *op.clone())?;
                }
            }
            Page::Confirm(reason, op) => {
                list.header(tr("确认更改"), tr("完成后可使用 Ctrl+Z 撤销。"));
                list.row(
                    reason,
                    "",
                    vec![
                        Button::new(tr("取消"), Op::Back),
                        Button::new(tr("确认"), *op.clone()).highlight(),
                    ],
                );
            }
        }
        Ok(())
    }
}

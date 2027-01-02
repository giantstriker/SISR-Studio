use super::*;

const MENUS: [&str; 3] = ["径向菜单", "触摸菜单", "快捷栏"];
pub(super) fn input_label(u: &Studio, source: &str, key: &str) -> String {
    input_label_for(input_mode(u), source, key)
}

pub(super) fn input_label_for(pad: i32, source: &str, key: &str) -> String {
    let title = match key {
        "edge" if source.ends_with("_trigger") => "软拉",
        "click" | "full_pull" if source.ends_with("_trigger") => "全拉",
        "trigger_analog" => "模拟行程",
        "soft_pull" => "软拉",
        "edge" => "外圈指令",
        "click" => "按下",
        "touch" => "触摸",
        "doubletap" => "轻点两次",
        "button_steam" => "Steam 导航键（取决于客户端）",
        "button_macro1finger" => "单指手势",
        "button_macro2finger" => "双指手势",
        "scroll_clockwise" => "顺时针",
        "scroll_counterclockwise" => "逆时针",
        "button_fn_left" => "左功能键",
        "button_fn_right" => "右功能键",
        "button_back_left_upper" => "左上背键",
        "button_back_right_upper" => "右上背键",
        "button_leftauxcapsense" => "左侧电容触摸",
        "button_rightauxcapsense" => "右侧电容触摸",
        "always_on_action" => "始终激活的指令",
        "dpad_northwest" => "左上",
        "dpad_northeast" => "右上",
        "dpad_southwest" => "左下",
        "dpad_southeast" => "右下",
        _ => {
            if let Some(n) = key
                .strip_prefix("touch_menu_button_")
                .and_then(|x| x.parse::<usize>().ok())
            {
                return if n == 20 {
                    tr("中心按钮")
                } else {
                    format!("{} {}", tr("菜单项"), n.saturating_add(1))
                };
            }
            for (prefix, label) in [
                ("scroll_wheel_list_", "滚动列表项"),
                ("button_macro", "设备宏键"),
            ] {
                if let Some(n) = key.strip_prefix(prefix).and_then(|s| s.parse::<u32>().ok()) {
                    return format!("{} {}", tr(label), n.saturating_add(1));
                }
            }
            let name = crate::profile::source(source, key);
            if name.contains(" · ") {
                return key.into();
            }
            return tr(&input_title(pad, &name));
        }
    };
    tr(title)
}

fn summary(e: Option<&Entry>) -> String {
    let mut labels = e
        .into_iter()
        .filter_map(|e| e.get("activators"))
        .flat_map(|a| &a.children)
        .filter_map(|a| a.get("bindings"))
        .flat_map(crate::profile::real_bindings)
        .filter_map(|b| b.value.as_deref())
        .filter(|raw| !crate::profile::placeholder(raw))
        .map(|raw| {
            let mut p = raw.split(',');
            let cmd = p.next().unwrap_or("").trim();
            p.next()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(cmd)
        });
    let Some(first) = labels.next() else {
        return tr("未绑定");
    };
    let rest = labels.count();
    if rest == 0 {
        first.to_owned()
    } else {
        format!("{first}    +{rest}")
    }
}

fn route_name(z: &Zone) -> &str {
    if let Zone::Source(s, _) = z { s } else { "" }
}

impl Context<'_> {
    pub(super) fn source(&self, l: &mut List, z: &Zone) -> Result<()> {
        let Zone::Source(source, shifted) = z else {
            return Err("请选择输入组".into());
        };
        let g = z.find(self.root, self.pre)?;
        let mode = g.map_or("disabled", |g| g.text("mode"));
        let linked = g.and_then(|g| menus::resolve(self.root, g));
        let displayed = linked.map_or_else(|| mode_name(source, mode), |g| menus::title(g).into());
        let name = name_of(source);
        l.header(
            format!("{name}   ·   {displayed}"),
            if *shifted {
                tr("只编辑按住切换键时使用的行为。")
            } else if source.ends_with("_trigger") {
                tr("软拉和全拉独立触发。模拟输出、阈值和曲线在扳机设置中调整。")
            } else {
                tr("点选输入可编辑多种按法、指令和各自的触发参数。")
            },
        );
        if layout::SOURCES.iter().any(|s| s.0 == source) {
            if *shifted {
                l.tabs
                    .push(Button::new(tr("模式切换"), Op::Shift(source.clone())));
            } else {
                l.tabs.push(Button::to("选择行为", Page::Modes(z.clone())));
            }
        }
        let quick = !advanced::quick_modes(source).is_empty();
        if let Some(menu) = linked {
            l.tabs
                .push(Button::to("编辑菜单", Page::Menu(menu.text("id").into())).highlight());
        } else if g.is_some() || !quick && !source.contains("gyro") {
            let label = if source.ends_with("_trigger") {
                "扳机设置"
            } else {
                "行为参数"
            };
            l.tabs
                .push(Button::to(label, Page::Settings(z.node())).highlight());
        }
        if !*shifted && layout::shiftable(source) {
            l.tabs
                .push(Button::new(tr("模式切换"), Op::Shift(source.clone())));
            if layout::menu_source(source, "radial_menu")
                || layout::menu_source(source, "touch_menu")
            {
                l.tabs
                    .push(Button::to("虚拟菜单", Page::Menus(Some(source.clone()))));
            }
        }
        if linked.is_some() {
            l.row(
                tr("共享菜单"),
                tr("对此菜单的修改会影响使用它的其他输入。"),
                vec![],
            );
            if let Some(g) = linked {
                for (k, slot) in menus::slots(g) {
                    let n = Zone::Menu(g.text("id").into())
                        .node()
                        .child("inputs")
                        .child(&slot.name);
                    l.link(
                        input_label(self.u, "", &format!("touch_menu_button_{k}")),
                        summary(Some(slot)),
                        Page::Input(n),
                    );
                }
            }
            return Ok(());
        }
        if g.is_none() && (quick || source.contains("gyro")) || mode == "disabled" && g.is_some() {
            l.link(
                tr("选择输入行为"),
                tr("启用后可配置该输入的参数和指令。"),
                Page::Modes(z.clone()),
            );
            return Ok(());
        }
        if quick || source.contains("gyro") || source.ends_with("_trigger") {
            if !layout::game_actions(self.root, self.pre).is_empty()
                || g.is_some_and(|g| g.get("gameactions").is_some())
            {
                l.tabs.push(Button::to("游戏动作", Page::Analog(z.clone())));
            }
        }
        let fallback = match source.as_str() {
            "left_trigger" | "right_trigger" => "trigger",
            "button_diamond" => "four_buttons",
            "switch" => "switches",
            "dpad" => "dpad",
            _ => mode,
        };
        let mode = if g.is_none() { fallback } else { mode };
        let inputs = z.node().child("inputs");
        let section = g.and_then(|g| g.get("inputs"));
        let actual = section
            .into_iter()
            .flat_map(|e| row_paths(&inputs, e))
            .collect::<Vec<_>>();
        let mut items = Vec::new();
        for key in layout::inputs(source, mode) {
            let aliases = |k: &str| {
                crate::profile::source(source, k) == crate::profile::source(source, key)
                    && crate::profile::active_key(source, mode, &k.to_ascii_lowercase())
            };
            if !actual
                .iter()
                .any(|(_, e)| e.name.eq_ignore_ascii_case(key) || aliases(&e.name))
            {
                items.push((inputs.child(key), None));
            }
        }
        for (n, e) in actual {
            if e.value.is_none() {
                items.push((n, Some(e)));
            }
        }
        let order = layout::inputs(source, mode);
        items.sort_by_key(|(n, _)| {
            let alias = match n.key() {
                "soft_pull" if source.ends_with("_trigger") => "edge",
                "full_pull" if source.ends_with("_trigger") => "click",
                k => k,
            };
            order
                .iter()
                .position(|k| alias.eq_ignore_ascii_case(k))
                .unwrap_or(usize::MAX)
        });
        for (n, entry) in items {
            let mut label = input_label(self.u, source, n.key());
            if n.pos() > 0 {
                label.push_str(&format!("  #{}", n.pos() + 1));
            }
            if !crate::profile::active_key(source, mode, &n.key().to_ascii_lowercase()) {
                label.push_str(&format!("  ·  {}", tr("未激活")));
            }
            let mut detail = summary(entry);
            if entry.is_none_or(|s| s.children.is_empty()) && n.key() == "trigger_analog" {
                detail = tr("按行程输出模拟值");
            }
            l.link(label, detail, Page::Input(n));
        }
        if l.rows.is_empty() {
            l.link(
                tr("行为参数"),
                tr("此行为主要使用连续输入。"),
                Page::Settings(z.node()),
            );
        }
        Ok(())
    }

    pub(super) fn modes(&self, l: &mut List, z: &Zone) -> Result<()> {
        let source = route_name(z);
        let group = z.find(self.root, self.pre)?;
        let current = group.map_or("disabled", |g| g.text("mode"));
        l.header(
            format!("{}   ·   {}", name_of(source), tr("选择行为")),
            tr("休眠的行为保留在布局中，可随时切回。"),
        );
        for (key, label) in layout::modes(source) {
            // Removing a mode shift has a separate confirmation. Never
            // present "Off" as a reversible change of an alternate's mode.
            if key == "disabled" && matches!(z, Zone::Source(_, true)) {
                l.row(
                    tr("模式切换"),
                    tr("松开后恢复原来的映射。"),
                    vec![Button::delete(
                        "解除此模式切换？",
                        Edit::Mode(z.clone(), "disabled".into()),
                    )],
                );
                continue;
            }
            let next = z.clone();
            let op = Op::Then(Edit::Mode(z.clone(), key.into()), Page::Source(next));
            let b = if key == current {
                Button::new(tr("当前行为"), Op::Back).highlight()
            } else {
                Button::new(tr("选择"), op)
            };
            l.row(tr(if label == "关闭" { "关" } else { label }), key, vec![b]);
        }
        Ok(())
    }

    fn link_id<'a>(&'a self, pre: &'a Entry, source: &str, shifted: bool) -> Option<&'a str> {
        let group = Zone::Source(source.into(), shifted)
            .find(self.root, pre)
            .ok()??;
        menus::resolve(self.root, group).map(|m| m.text("id"))
    }
    pub(super) fn confirm_menu_delete(&self, l: &mut List, idx: usize, op: Op) -> Result<()> {
        let g = self.root.all("group").filter(|g| advanced::menu(g)).nth(idx).ok_or("请选择虚拟菜单")?;
        let name = menus::title(g);
        // Run the same immutable validation again on confirmation via Edit::Menu.
        if let Err(reason) = self.p.virtual_edit(self.set, idx, 0, "vmdel", "") {
            l.header(format!("无法删除「{name}」"), reason);
            l.row("请先解除关联", "普通映射请查看输入关联，模式切换请查看激活键。", vec![Button::new(tr("返回"), Op::Back)]);
            for (index, set) in self.p.sets.iter().enumerate() {
                let Ok(pre) = layout::preset(self.root, self.p, index) else { continue };
                for &(source, label) in layout::SOURCES {
                    for shifted in [false, true] {
                        if self.link_id(pre, source, shifted) != Some(g.text("id")) { continue; }
                        let mut detail = if shifted { tr("模式切换") } else { tr("普通映射") };
                        if shifted && let Some(link) = set.shifts.iter().find(|s| s.source == source) {
                            for key in &link.modifiers {
                                detail.push_str(&format!(" · {} {}", tr("激活键"), shift_view::modifier(input_mode(self.u), key)));
                            }
                        }
                        l.row(format!("{} · {}", set.title, tr(label)), detail, vec![]);
                    }
                }
            }
        } else {
            l.header(tr("删除菜单"), tr("完成后可使用 Ctrl+Z 撤销。"));
            l.row(format!("删除「{name}」及其所有菜单项？"),
                format!("{} · {} {}", tr(MENUS[match g.text("mode") { "radial_menu" => 0, "touch_menu" => 1, _ => 2 }]), menus::slots(g).len(), tr("菜单项")),
                vec![Button::new(tr("取消"), Op::Back), Button::new(tr("确认删除"), op).remove()]);
        }
        Ok(())
    }

    pub(super) fn menus(&self, l: &mut List, source: Option<&str>) {
        l.header(
            tr("虚拟菜单"),
            tr("菜单可被多个输入共用。打开菜单可管理按钮、图标和输入关联。"),
        );
        for (kind, label) in MENUS.iter().enumerate() {
            if source.is_some_and(|s| {
                !layout::menu_source(s, layout::MENU_TYPES[kind])
            }) {
                continue;
            }
            l.tabs.push(Button::new(
                tr(&format!("创建{label}")),
                Op::Prompt(
                    Ask::NewMenu(kind, source.map(str::to_owned)),
                    tr("创建虚拟菜单"),
                    tr(label),
                ),
            ));
        }
        for (idx, g) in self
            .root
            .all("group")
            .filter(|g| advanced::menu(g))
            .enumerate()
        {
            let id = g.text("id").to_owned();
            let mut buttons = vec![Button::to("编辑", Page::Menu(id))];
            if let Some(source) = source {
                let linked = self.link_id(self.pre, source, false) == Some(g.text("id"));
                if !linked && !layout::menu_source(source, g.text("mode")) {
                    continue;
                }
                let (cmd, label) = if linked {
                    ("vmunlink", "解除关联")
                } else {
                    ("vmto", "关联")
                };
                buttons.push(Button::new(
                    tr(label),
                    Op::Then(
                        Edit::Menu(idx, 0, cmd, source.into()),
                        Page::Source(Zone::source(source)),
                    ),
                ));
            }
            if source.is_none() {
                let column = match g.text("mode") {
                    "radial_menu" => 0,
                    "touch_menu" => 1,
                    _ => 2,
                };
                buttons.push(Button::to("删除", Page::Confirm(
                    format!("{}「{}」？", tr("删除菜单"), menus::title(g)),
                    Box::new(Op::Modify(Edit::Menu(idx, 0, "vmdel", String::new()))),
                )).remove());
                l.menu_columns[column].push(l.rows.len());
                l.row(menus::title(g), format!("{} {}", menus::slots(g).len(), tr("菜单项")), buttons);
                continue;
            }
            l.row(
                menus::title(g),
                format!(
                    "{}   ·   {} {}",
                    mode_name("", g.text("mode")),
                    menus::slots(g).len(),
                    tr("菜单项")
                ),
                buttons,
            );
        }
    }

    pub(super) fn menu_view(&self, l: &mut List, id: &str) -> Result<()> {
        let (idx, g) = self.menu(id)?;
        let zone = Zone::Menu(id.into());
        let entries = menus::slots(g);
        l.board = board::Board::new(idx,g,&entries);
        if g.text("mode") == "radial_menu" {
            let field = zone.node().child("settings").child("touchmenu_button_fire_type");
            l.auto_fire = self.value(&field).is_none();
            let current = self.value(&field).unwrap_or_else(|| menus::fire_default(self.root, g));
            for (i, label) in ["按下确认", "松开确认", "抬手或松键", "始终激活"].iter().enumerate() {
                let value = i.to_string();
                let button = Button::new(tr(label), Op::Modify(Edit::Put(field.clone(),value.clone())));
                l.fire.push(if value == current {button.highlight()} else {button});
            }
            if !l.auto_fire {
                l.fire.push(Button::new(tr("自动"), Op::Modify(Edit::Delete(field))));
            }
        }
        l.header(
            menus::title(g),
            tr(match g.text("mode"){
                "radial_menu"=>"点扇区设置指令，在「输入关联」选摇杆或触摸板。手动选择触发方式后，所有关联共用。",
                "touch_menu"=>"点格子设置按键，在「输入关联」选触摸板。手指滑到对应格，在「菜单参数」选按下或抬手触发。",
                _=>"摇杆向下开关，左右选项，向上执行。每次推杆后回中。触控板滑动选择。",
            }),
        );
        let mut links=Vec::new();
        for &(source,label) in layout::SOURCES {
            for shifted in [false,true] {
                if self.link_id(self.pre,source,shifted)==Some(id){
                    if let Some(board)=l.board.as_mut(){board.sources.push(source.to_owned());}
                    links.push(if shifted{format!("{} · {}",tr("模式切换"),tr(label))}else{tr(label)});
                }
            }
        }
        if !links.is_empty(){l.title.push_str(&format!("     /     {}",links.join("、")));}
        let modify = |cmd| Op::Modify(Edit::Menu(idx, 0, cmd, String::new()));
        l.tabs
            .push(Button::to("菜单参数", Page::Settings(zone.node())));
        l.tabs.push(Button::to("输入关联", Page::Links(id.into())));
        l.tabs.push(Button::new(
            tr("重命名"),
            Op::Prompt(Ask::Name(idx), tr("重命名菜单"), menus::title(g).into()),
        ));
        let touch = matches!(g.text("mode"), "touch_menu" | "hotbar" | "hotbar_menu");
        if touch {
            l.tabs.push(Button::to("格数", Page::GridSize(id.into())));
        }
        let limit = if touch { 16 } else { 20 };
        if entries.iter().filter(|(i, _)| *i < 20).count() < limit {
            l.tabs
                .push(Button::new(tr("添加菜单项"), modify("vmadd")).highlight());
        }
        if g.text("mode") == "radial_menu" && !entries.iter().any(|(i, _)| *i == 20) {
            l.tabs
                .push(Button::new(tr("添加中心按钮"), modify("vmcenter")));
        }
        l.tabs.push(Button::to("激活键",Page::Activation(id.into(),None)).highlight());
        for (pos, (_, slot)) in entries.iter().enumerate() {
            let n = zone.node().child("inputs").child(&slot.name);
            let edit = |cmd| Edit::Menu(idx, pos, cmd, String::new());
            let mut controls = vec![Button::new(tr("编辑"), Op::MenuKey(n.clone()))];
            if let Some(acts)=slot.get("activators") {
                for (act, entry) in row_paths(&n.child("activators"),acts) {
                    let Some(bindings)=entry.get("bindings") else {continue};
                    if let Some((path,_))=row_paths(&act.child("bindings"),bindings).find(|(_,b)|
                        b.name=="binding" && b.value.as_deref().is_some_and(|s| !crate::profile::placeholder(s) && !bindings::locked(s))) {
                        controls.push(Button::to("外观",Page::MenuArt(path)));
                        break;
                    }
                }
            }
            if controls.len()==1{controls.push(Button::new(tr("外观"), Op::MenuKey(n.clone())));}
            if pos > 0 && entries[pos].0 < 20 {
                controls.push(Button::new("↑", Op::Modify(edit("vmup"))));
            }
            if entries.get(pos + 1).is_some_and(|(i, _)| *i < 20) {
                controls.push(Button::new("↓", Op::Modify(edit("vmdown"))));
            }
            controls.push(Button::delete("删除此菜单项及其指令？", edit("vmremove")));
            l.row(
                input_label(self.u, "", &format!("touch_menu_button_{}", entries[pos].0)),
                summary(Some(slot)),
                controls,
            );
        }
        l.row(
            tr("删除菜单"),
            tr("仍被使用的菜单不会被删除。"),
            vec![Button::delete(
                "永久移除此虚拟菜单？",
                Edit::Menu(idx, 0, "vmdel", String::new()),
            )],
        );
        Ok(())
    }

    pub(super) fn grid_size(&self, l: &mut List, id: &str) -> Result<()> {
        let (idx, g) = self.menu(id)?;
        l.header(
            tr(if g.text("mode") == "touch_menu" {
                "触摸菜单格数"
            } else {
                "快捷栏格数"
            }),
            tr("缩小时仅移除多出的空格，保留已绑定的指令。"),
        );
        let count = g
            .get("settings")
            .and_then(|s| s.text("touch_menu_button_count").parse::<usize>().ok());
        for size in std::iter::once(0).chain(menus::TOUCH_SIZES.iter().copied()) {
            let label = if size == 0 {
                tr("随绑定数量调整")
            } else {
                format!("{size}  {}", tr("格"))
            };
            let selected = count == Some(size);
            let button = Button::new(
                tr(if selected { "已选" } else { "选择" }),
                Op::Modify(Edit::Menu(idx, size, "vmgrid", String::new())),
            );
            l.row(
                label,
                "",
                vec![if selected { button.highlight() } else { button }],
            );
        }
        Ok(())
    }

    pub(super) fn activation(&self,l:&mut List,id:&str,selected:Option<&str>)->Result<()>{
        let (_,g)=self.menu(id)?;
        let bar=matches!(g.text("mode"),"hotbar"|"hotbar_menu");
        let field=Zone::Menu(id.into()).node().child("settings").child("touchmenu_button_fire_type");
        let fire=self.value(&field).unwrap_or_else(||if g.text("mode")=="radial_menu"{menus::fire_default(self.root,g)}else{"0"});
        let caption=if bar {"摇杆向下打开，左右选择，向上执行。松键确认仅补发单个手柄按键。"}else{"按住激活键打开菜单，松开恢复原映射。确认方式由此菜单的所有关联共用。"};
        l.header(format!("{} · 选择设备和激活键",menus::title(g)),caption);
        if selected.is_none(){
            for &(source,title) in layout::SOURCES {
                if !(source.ends_with("joystick")||source.ends_with("trackpad")) || !layout::menu_source(source,g.text("mode")){continue}
                let current=self.p.mode_shift(self.set,source);
                let linked=self.link_id(self.pre,source,true)==Some(id);
                let mut buttons=vec![];
                let note:String=if current.is_some()&&!linked{"已有其他模式切换".into()}else{
                    buttons.push(Button::to("选择激活键",Page::Activation(id.into(),Some(source.into()))));
                    if let Some((k,_))=current{
                        buttons.push(Button::new("解除",Op::Modify(Edit::Activate(id.into(),source.into(),String::new()))));
                        format!("按住 {}",shift_view::modifier(input_mode(self.u),&k))
                    }else{"保留普通映射".into()}
                };
                l.row(tr(title),note,buttons);
            }
            let mut buttons=vec![];
            for (i,title) in ["按下确认","松开确认","抬手或松键","始终激活"].iter().enumerate(){
                if bar && i!=0 && i!=2{continue}
                let b=Button::new(if bar && i==0{"原生确认"}else{*title},Op::Modify(Edit::Put(field.clone(),i.to_string())));
                buttons.push(if fire==i.to_string(){b.highlight()}else{b});
            }
            l.row("确认方式","同一菜单的所有关联共用",buttons);
        }else if let Some(source)=selected{
            let current=self.p.mode_shift(self.set,source);
            for &key in layout::MODIFIERS {
                let b=Button::new("选择",Op::Modify(Edit::Activate(id.into(),source.into(),key.into())));
                l.row(shift_view::modifier(input_mode(self.u),key),format!("按住后用{}选择",tr(layout::SOURCES.iter().find(|s|s.0==source).map_or(source,|s|s.1))),vec![if current.as_ref().is_some_and(|(k,_)|k==key){b.highlight()}else{b}]);
            }
        }
        Ok(())
    }
    pub(super) fn links(&self, l: &mut List, id: &str) -> Result<()> {
        let (idx, g) = self.menu(id)?;
        l.header(
            menus::title(g),
            tr("在当前操作集中关联或解除关联。其他操作集请分别切换后修改。"),
        );
        // Keep the common stick and pad targets first.
        let choices = layout::SOURCES
            .iter()
            .filter(|s| !advanced::quick_modes(s.0).is_empty())
            .chain(
                layout::SOURCES
                    .iter()
                    .filter(|s| advanced::quick_modes(s.0).is_empty()),
            );
        for &(source, title) in choices {
            let linked = self.link_id(self.pre, source, false) == Some(g.text("id"));
            if !linked && !layout::menu_source(source, g.text("mode")) {
                continue;
            }
            let (cmd, label) = if linked {
                ("vmunlink", "解除关联")
            } else {
                ("vmto", "关联")
            };
            let b = Button::new(
                tr(label),
                Op::Modify(Edit::Menu(idx, 0, cmd, source.into())),
            );
            l.row(
                tr(title),
                if linked {
                    tr("已关联")
                } else {
                    tr("未关联")
                },
                vec![if linked { b.highlight() } else { b }],
            );
        }
        for (i, set) in self.p.sets.iter().enumerate() {
            let Ok(pre) = layout::preset(self.root, self.p, i) else {
                continue;
            };
            for &(source, label) in layout::SOURCES {
                if i != self.set && self.link_id(pre, source, false) == Some(id) {
                    l.row(crate::i18n::set_title(&set.title), tr(label), vec![]);
                }
                if self.link_id(pre, source, true) == Some(id) {
                    let note = format!("{}  ·  {}", tr(label), tr("模式切换"));
                    let buttons = if i == self.set {
                        vec![Button::new(tr("模式切换"), Op::Shift(source.into())).highlight()]
                    } else {
                        vec![]
                    };
                    l.row(crate::i18n::set_title(&set.title), note, buttons);
                }
            }
        }
        Ok(())
    }

    fn cursor_title(&self, n: usize) -> String {
        match n {
            0 => tr("不切换"),
            1 => tr("上一个操作集"),
            _ => self
                .p
                .sets
                .get(n - 2)
                .map(|s| crate::i18n::set_title(&s.title))
                .unwrap_or_default(),
        }
    }
    pub(super) fn cursor(&self, l: &mut List, kind: usize) {
        l.header(
            tr("按光标状态切换"),
            tr(if kind == 0 {
                "光标显示时"
            } else {
                "光标隐藏时"
            }),
        );
        let current = self.p.cursor()[kind] as usize;
        for n in 0..self.p.base_set_count() + 2 {
            let b = Button::new(tr("选择"), Op::Then(Edit::Cursor(kind, n), Page::Global));
            l.row(
                self.cursor_title(n),
                "",
                vec![if current == n { b.highlight() } else { b }],
            );
        }
    }
    pub(super) fn global(&self, l: &mut List) {
        l.header(
            tr("按光标状态切换"),
            tr("在游戏中显示或隐藏鼠标光标时，自动切换到指定的操作集。"),
        );
        let cursor = self.p.cursor();
        for (k, label) in ["光标显示时", "光标隐藏时"].iter().enumerate() {
            l.link(
                tr(label),
                self.cursor_title(cursor[k] as usize),
                Page::Cursor(k),
            );
        }
        // Never offer an empty settings screen. Keep real legacy overrides
        // reachable only in files which already contain an editable value.
        for (zone, label, note) in [
            (Zone::Layout, "布局设置", tr("所有操作集共用")),
            (
                Zone::Preset,
                "操作集设置",
                crate::i18n::set_title(&self.p.sets[self.set].title),
            ),
        ] {
            let n = zone.node();
            if self.get(&n.child("settings")).is_some_and(|s| {
                s.children.iter().any(|e| {
                    let key = e.name.to_ascii_lowercase();
                    !catalog::preserve_only(&key)
                        && catalog::existing(&key).is_some()
                        && e.value.as_deref().is_some_and(|v| v.parse::<i64>().is_ok())
                        && !crate::motion_ms::owns_layout_key("", &key)
                })
            }) {
                l.link(tr(label), note, Page::Settings(n));
            }
        }
        if let Some(g) = self
            .pre
            .get("switch_bindings")
            .and_then(|s| s.get("bindings"))
        {
            let parent = Zone::Preset
                .node()
                .child("switch_bindings")
                .child("bindings");
            for (node, e) in row_paths(&parent, g) {
                if let Some(v) = &e.value {
                    l.row(
                        input_label(self.u, "switch", &e.name),
                        v,
                        vec![Button::new(tr("选择指令"), Op::Pick(Fire::Legacy(node)))],
                    );
                }
            }
        }
    }
    pub(super) fn other(&self, l: &mut List) {
        l.header(
            tr("其他输入"),
            tr("查看特殊设备按键和布局中已有的其他输入源。"),
        );
        for label in [
            "switch",
            "left_trackpad",
            "center_trackpad",
            "right_trackpad",
            "left_gyro",
        ] {
            l.link(name_of(label), label, Page::Source(Zone::source(label)));
        }
        for link in self
            .pre
            .get("group_source_bindings")
            .into_iter()
            .flat_map(|e| &e.children)
        {
            let Some(value) = &link.value else { continue };
            let Some(name) = value.split_whitespace().next() else {
                continue;
            };
            if !value
                .split_whitespace()
                .nth(1)
                .is_some_and(|s| s == "active")
            {
                continue;
            }
            let shift = value.split_whitespace().nth(2) == Some("modeshift");
            if !shift && layout::SOURCES.iter().any(|s| s.0 == name) {
                continue;
            }
            l.link(
                name_of(name),
                if shift {
                    tr("模式切换")
                } else {
                    value.clone()
                },
                Page::Source(Zone::Source(name.into(), shift)),
            );
        }
    }
}

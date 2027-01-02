//! Compact source selector and Steam behavior controls for the simple layout.
use super::*;

use crate::advanced::layout;

pub(super) fn menu_input(input: &str) -> Option<&'static str> {
    source(input).or(match input {
        "方向上" | "方向下" | "方向左" | "方向右" => Some("dpad"),
        "下方键" | "上方键" | "左方键" | "右方键" => Some("button_diamond"),
        "陀螺仪" => Some("gyro"),
        "左侧陀螺仪" => Some("left_gyro"),
        _ => None,
    })
}

// Keep VDF indices intact when incompatible groups are skipped.
pub(super) fn compatible(p: &Profile, source: &str) -> Vec<(usize,String)> {
    let Ok(root) = crate::vdf::read(&p.text) else {return vec![]};
    root.all("group").filter(|g|advanced::menu(g)).enumerate()
        .filter(|(_,g)|layout::menu_source(source,g.text("mode")))
        .map(|(i,g)| (i,advanced::menus::title(g).to_owned())).collect()
}

const VIRTUAL: [&str; 3] = ["径向菜单", "触摸菜单", "快捷栏"];
// Steam source 11 covers the entire PS touchpad. Keep source 2's historical
// click name so existing saved selections and the physical pad index still match.
const PADS: [(&str, &str); 3] = [
    ("左触控板", "左"),
    ("中触控板", "中 · 整板"),
    ("触控板", "右"),
];
pub(super) fn source(input: &str) -> Option<&'static str> {
    // A stick click is a normal button even when its movement opens a virtual menu.
    if matches!(input, "左摇杆按下" | "右摇杆按下") {
        None
    } else if input.starts_with("左摇杆") {
        Some("左摇杆")
    } else if input.starts_with("右摇杆") {
        Some("右摇杆")
    } else if input.starts_with("左触控板") {
        Some("左触控板")
    } else if input.starts_with("中触控板") {
        Some("中触控板")
    } else if input == "触控板" || input.starts_with("右触控板") {
        Some("触控板")
    } else {
        None
    }
}
fn title(g: &str) -> &str {
    if g == "触控板" { return "右触控板"; }
    layout::SOURCES.iter().find(|(key,_)| *key == g).map(|(_,label)| *label).unwrap_or(g)
}
fn inputs(g: &str, mode: &str) -> Vec<(&'static str, String)> {
    let prefix = title(g);
    let is_pad = g.contains("触控板");
    let mut buttons = vec![];
    if is_pad {
        buttons.push(("按下", g.to_string()));
        buttons.push(("触摸", format!("{prefix}触摸")));
    }
    if mode == "scrollwheel" {
        for s in ["逆时针", "顺时针"] {
            buttons.push((s, format!("{prefix}{s}")));
        }
    } else if !is_pad || matches!(mode, "dpad" | "four_buttons" | "2dscroll") {
        for (d, arrow) in [("上", "↑"), ("下", "↓"), ("左", "←"), ("右", "→")] {
            buttons.push((arrow, format!("{prefix}{d}")));
        }
    }
    buttons
}

// After a mode change the old input may no longer be a visible button.
pub(super) fn selection(g: &str, mode: &str, current: &str) -> String {
    let buttons = inputs(g, mode);
    let selected = buttons.iter().find(|(_, key)| key == current);
    selected.unwrap_or(&buttons[0]).1.clone()
}
pub(super) fn button_group(g:&str)->bool {
    matches!(g,"dpad"|"button_diamond")
}
pub(super) fn button_mode(p:&Profile,i:usize,g:&str)->Option<String>{
    let root=crate::vdf::read(&p.text).ok()?;
    let pre=layout::preset(&root,p,i).ok()?;
    let active=layout::Zone::source(g).find(&root,pre).ok()?;
    Some(match active.map(|e|e.text("mode")){
        None=>"disabled",Some("buttons")=> "four_buttons",Some(s)=>s,
    }.into())
}
fn label(g: &str, mode: &str) -> &'static str {
    if button_group(g) {
        return layout::modes(g).into_iter().find(|m|m.0==mode).map_or("自定义行为",|m|m.1)
    }
    advanced::quick_modes(g)
        .iter()
        .find(|(key, _)| *key == mode)
        .map(|(_, s)| *s)
        .unwrap_or("自定义行为")
}
pub(super) fn header(desk: &Desk, f: &mut Frame, u: &Studio, p: &Profile, x: i32, g: &str) -> bool {
    let i = u.get_set_index() as usize;
    let is_pad = g.contains("触控板");
    let input = u.get_input_name();
    let name = if button_group(g){input_title(input_mode(u),&input)}else{title(g).to_owned()};
    let mode = desk.inline.quick.clone().unwrap_or_default();
    let linked = desk.inline.linked;
    let caption = if let Some(n) = linked {
        p.menus()
            .get(n)
            .map(|item| item.0.clone())
            .unwrap_or_default()
    } else {
        label(g, &mode).into()
    };
    f.btn(x, 103, 111, 28, format!("{name}  ▼"), "qdevice", ROW)
        .bold = true;
    f.btn(
        x + 115,
        103,
        261,
        28,
        format!("行为  ·  {caption}    ▼"),
        "qbehavior",
        KEY,
    )
    .ink = col(CYAN);
    f.icon(x + 381, 103, 30, 28, "\u{e711}", "closequick", DIM)
        .font = 10;
    if is_pad {
        let dual = is_gordon(u) && g != "中触控板";
        let step = if dual { 204 } else { 136 };
        for (index, (key, text)) in PADS.iter().copied()
            .filter(|(key, _)| !dual || *key != "中触控板").enumerate() {
            let tab = f.btn(
                x + step * index as i32,
                138,
                step - 5,
                27,
                text,
                format!("qinput:{key}"),
                if key == g { BLUE } else { ROW },
            );
            tab.bold = key == g;
        }
    }
    let offset = if is_pad { 31 } else { 0 };
    if button_group(g) && linked.is_none() {
        let set=u.get_sets().row_data(i).unwrap_or_default();
        f.text(x,134,401,20,format!("{}  ·  {}",crate::i18n::set_title(set.as_str()),crate::i18n::tr(group_label(&input))),11,DIM).verbatim=true;
        return false;
    }
    if linked.is_none() && matches!(mode.as_str(), "dpad" | "four_buttons") {
        let tabs = inputs(g, &mode);
        let width = 408 / tabs.len() as i32;
        for (j, (text, key)) in tabs.iter().enumerate() {
            f.btn(
                x + j as i32 * width,
                135 + offset,
                width - 3,
                25,
                *text,
                format!("qbind:{key}"),
                if input.as_str() == key { BLUE } else { ROW },
            );
        }
        return false;
    }
    if let Some(n) = linked
        && let Some((name, items)) = p.menus().get(n)
    {
        f.text(x, 144 + offset, 315, 28, name, 14, WHITE).bold = true;
        f.btn(x + 315, 144 + offset, 88, 27, "编辑菜单", "layoutedit:linked", KEY);
        let count = ((f.h - 288 - offset) / 36).max(1) as usize;
        for (j, item) in items.iter().enumerate().take(count) {
            let y = 182 + offset + j as i32 * 36;
            f.btn(x, y, 360, 32, item, format!("qslot:{j}"), KEY);
            f.btn(x + 364, y, 39, 32, "−", format!("qremove:{j}"), ROW);
        }
        let y = 188 + offset + items.len().min(count) as i32 * 36;
        if items.len() > count {
            f.btn(x, y, 403, 30, "全部菜单项", "layoutedit:linked", KEY);
        } else {
            f.btn(x, y, 403, 30, "添加菜单项", "qadd", KEY);
        }
        return true;
    }
    let set = u.get_sets().row_data(i).unwrap_or_default();
    let lane = match mode.as_str() {
        "dpad" | "four_buttons" | "2dscroll" => 1,
        "scrollwheel" => 2,
        "disabled" | "" => 3,
        _ => 0,
    };
    let first = f.v.len();
    let top = 138 + offset;
    let action = if lane == 3 { "qbehavior" } else { "" };
    let diagram = f.btn(x, 144 + offset, 140, 108, "", action, INPUT);
    diagram.kind = if is_pad { 12 } else { 11 };
    diagram.pad = if is_pad {
        17
    } else if g == "左摇杆" {
        7
    } else {
        8
    };
    diagram.seq = match g {
        "中触控板" => 2,
        "触控板" => 1,
        _ => 0,
    };
    diagram.lane = lane;
    diagram.selected_part = if is_pad && input.as_str() == g {
        5
    } else if is_pad && input.ends_with("触摸") {
        6
    } else if lane == 1 || lane == 2 {
        ["上", "下", "左", "右", "按下", "触摸", "逆时针", "顺时针"]
            .iter()
            .position(|suffix| {
                input.ends_with(*suffix) && !(input.ends_with("逆时针") && *suffix == "顺时针")
            })
            .map_or(0, |n| n as i32 + 1)
    } else {
        0
    };
    let hint = match mode.as_str() {
        "joystick_mouse" => "持续推杆可连续移动鼠标",
        "absolute_mouse" => "在触控板上滑动以移动鼠标",
        "flickstick" => "快速转向，沿外圈旋转调整视角",
        "mouse_region" => "将位置映射到屏幕区域",
        "joystick_move" | "mouse_joystick" => "输出模拟摇杆的方向与幅度",
        "scrollwheel" => "分别设置两个旋转方向",
        "2dscroll" => "按滑动方向分配指令",
        "dpad" | "four_buttons" => "为各个方向单独分配指令",
        "single_button" => "分别设置触摸与按下",
        _ => "从上方菜单选择输入行为",
    };
    f.text(x + 154, 144 + offset, 252, 31, &caption, 16, WHITE)
        .bold = true;
    f.text(x + 154, 176 + offset, 252, 24, hint, 12, INK);
    f.text(x + 154, 206 + offset, 248, 22, format!("正在编辑  ·  {set}"), 12, CYAN);
    if lane == 3 {
        f.btn(x + 154, 229 + offset, 249, 26, "选择行为", action, KEY);
    }
    let mut y = 259 + offset;
    if i != 0 {
        f.text(x, y, 403, 23, "请先在 Steam 中触发操作集切换，再测试此行为。", 12, DIM);
        y += 26;
    }
    if lane != 3 && (is_pad || lane == 1 || lane == 2) {
        f.text(
            x,
            y,
            403,
            27,
            if is_pad {
                "触控板指令"
            } else {
                "方向指令"
            },
            13,
            WHITE,
        )
        .bold = true;
        y += 31;
        for (text, button) in inputs(g, &mode) {
            let value = p.sets[i]
                .rows
                .iter()
                .find(|r| r.source == button)
                .map(|r| mapping_keys::translated_mapping(output_mode(u), &r.output))
                .unwrap_or_else(|| crate::i18n::tr("选择指令"));
            let label = match text {
                "↑" => "↑    向上",
                "↓" => "↓    向下",
                "←" => "←    向左",
                "→" => "→    向右",
                _ => text,
            };
            f.text(x + 6, y, 110, 30, label, 13, INK);
            f.btn(
                x + 121,
                y,
                282,
                30,
                format!("{value}    ›"),
                format!("qbind:{button}"),
                if input.as_str() == button {
                    0x225578
                } else {
                    KEY
                },
            ).verbatim = true;
            y += 35;
        }
    }
    if !is_pad {
        f.text(
            x,
            y,
            405,
            26,
            "点击手柄图中的 L3 / R3 可单独设置摇杆按压。",
            12,
            DIM,
        );
        y += 35;
    }
    desk.draw_inline(f, u, first, top, y);
    true
}

pub(super) fn draw_option(f: &mut Frame, x: i32, y: i32, width: i32, h: i32, text: &str, id: &str) {
    let selected = text.starts_with('✓');
    let caption = text
        .trim_start_matches('✓')
        .trim_start();
    let icon = match caption {
        "无" => "\u{e711}",
        "摇杆鼠标" | "作鼠标用" | "快速转向摇杆" | "鼠标区域" | "滚轮" => {
            "\u{e962}"
        }
        "摇杆" | "作摇杆用" | "十字键" | "按键板" => "\u{e7fc}",
        "单一按键" | "方向性滑动" => "\u{e815}",
        _ if id == "qnew:1" => "\u{e80a}",
        _ if id == "qnew:2" => "\u{e8fd}",
        _ => "\u{e8bc}",
    };
    if id == "qnew:0" {
        f.tile(x + 7, y, width - 14, 1, 0x384452);
    }
    let a = f.btn(
        x + 3,
        y + 1,
        width - 6,
        h - 2,
        format!("        {caption}"),
        id,
        if selected { 0x244966 } else { SURF },
    );
    a.align = 0;
    if selected {
        a.ink = col(WHITE);
    }
    if id == "qnew:0" {
        // Keep the radial icon visible on older Windows icon fonts.
        let cx = x + 18;
        let cy = y + h / 2;
        for (dx, dy) in [
            (0, -6),
            (4, -4),
            (6, 0),
            (4, 4),
            (0, 6),
            (-4, 4),
            (-6, 0),
            (-4, -4),
        ] {
            f.tile(cx + dx - 1, cy + dy - 1, 3, 3, INK).radius = 1;
        }
    } else {
        f.icon(x + 7, y, 22, h, icon, "", if selected { CYAN } else { INK });
    }
    if selected {
        f.icon(x + width - 30, y, 22, h, "\u{e73e}", "", CYAN);
    }
}

pub(super) fn options(
    p: &Profile,
    u: &Studio,
    g: &str,
    kind: &str,
) -> Vec<(String, String)> {
    let i = u.get_set_index() as usize;
    let mut list = vec![];
    match kind {
        "qdevice" if button_group(g) => {
            let keys=if g=="dpad"{["方向上","方向下","方向左","方向右"]}else{["上方键","下方键","左方键","右方键"]};
            for key in keys{
                list.push((input_title(input_mode(u),key),format!("qinput:{key}")));
            }
        }
        "qdevice" => {
            for key in ["左摇杆", "右摇杆"] {
                let mode = p.quick_mode(i, key).unwrap_or_default();
                let target = selection(key, &mode, &u.get_input_name());
                list.push((key.into(), format!("qinput:{target}")));
            }
            if input_mode(u) == 1 || g.contains("触控板") {
                for (key, _) in PADS {
                    let label = if key == "中触控板" {
                        "中触控板（整板）"
                    } else {
                        title(key)
                    };
                    list.push((label.into(), format!("qinput:{key}")));
                }
            }
        }
        "qlink" => {
            for (n, name) in compatible(p,g) {
                list.push((name, format!("qlinkto:{n}")));
            }
        }
        _ => {
            let current = if button_group(g){button_mode(p,i,g)}else{p.quick_mode(i,g)}.unwrap_or_default();
            let modes=if button_group(g){layout::modes(g)}else{advanced::quick_modes(g).to_vec()};
            for (n, (key, name)) in modes.iter().enumerate() {
                list.push((
                    format!("{}  {name}", if *key == current { "✓" } else { "　" }),
                    format!("qvalue:{n}"),
                ));
            }
            if advanced::quick_modes(g).is_empty() && p.linked_menu(i,g).is_some() {
                list.push(("编辑菜单".into(),"layoutedit:linked".into()));
                if !button_group(g){list.push(("解除关联".into(),"qunlink".into()));}
            }
            for (n, t) in VIRTUAL.iter().enumerate() {
                if !layout::menu_source(g,layout::MENU_TYPES[n]) {continue;}
                list.push((format!("创建{t}…"), format!("qnew:{n}")));
            }
            if !compatible(p,g).is_empty() {
                list.push(("使用现有虚拟菜单  ›".into(), "qlink".into()));
            }
        }
    }
    list
}

impl Desk {
    fn change_behavior(
        &mut self,
        u: &Studio,
        state: &State,
        i: usize,
        g: &str,
        edit: impl FnOnce(&Profile) -> Result<Profile, String>,
    ) -> Result<(), String> {
        let input = u.get_input_name();
        if advanced::quick_modes(g).is_empty() {
            let selection = layout_editor::Selection::read(u);
            apply_change(u, state, i, edit)?;
            selection.restore(u);
            return Ok(());
        }
        apply_change(u, state, i, edit)?;
        let mode = state.borrow().profile.quick_mode(i, g).unwrap_or_default();
        let target = selection(g, &mode, &input);
        if u.get_input_name().as_str() != target {
            u.invoke_hot(target.into());
        }
        Ok(())
    }
    pub(super) fn behavior_action(
        &mut self,
        u: &Studio,
        state: &State,
        k: &str,
        v: &str,
        j: usize,
        menu: &mut String,
    ) -> Result<(), String> {
        let input = u.get_input_name();
        let i = u.get_set_index() as usize;
        let g = menu_input(&input).ok_or("此输入不支持虚拟菜单")?;
        let linked = || {
            state
                .borrow()
                .profile
                .linked_menu(i, g)
                .ok_or("请先绑定虚拟菜单")
        };
        match k {
            "qbehavior" | "qdevice" | "qlink" => {
                self.group = g.into();
                *menu = k.into();
            }
            "qinput" => u.invoke_hot(v.into()),
            "qbind" => {
                if source(v) != Some(g) {
                    return Err("输入区域已切换，请重新选择指令".into());
                }
                // The tile shows the first binding for this input. The general
                // hot-key handler cycles through rows, which would silently edit
                // a different command if this source also has a release action.
                let row = state.borrow().profile.sets[i]
                    .rows
                    .iter()
                    .position(|r| r.source == v);
                if let Some(row) = row {
                    u.invoke_select_row(row as i32);
                } else {
                    u.invoke_hot(v.into());
                }
                self.key_mode = 0;
                if !matches!(
                    state.borrow().profile.quick_mode(i, g).as_deref(),
                    Some("dpad" | "four_buttons")
                ) {
                    *menu = "picker".into();
                }
            }
            "qvalue" if button_group(g) => {
                let (mode,_)=layout::modes(g).get(j).copied().ok_or("无法识别输入行为")?;
                if button_mode(&state.borrow().profile,i,g).as_deref()!=Some(mode) {
                    self.change_behavior(u,state,i,g,|p|layout::Zone::source(g).select(p,i,mode))?;
                }
            }
            "qvalue" => {
                let (key, _) = advanced::quick_modes(g).get(j).ok_or("无法识别输入行为")?;
                self.change_behavior(u, state, i, g, |p| p.set_quick_mode(i, g, key))?;
            }
            "qnew" => {
                let name = VIRTUAL.get(j).ok_or("菜单类型无效")?;
                self.group = g.into();
                self.active = j;
                self.prompt(
                    u,
                    "qnew",
                    &format!("创建{name}"),
                    &format!("{} · {name}", title(g)),
                );
            }
            "qunlink" => {
                let idx = linked()?;
                self.change_behavior(u,state,i,g,|p|p.virtual_edit(i,idx,0,"vmunlink",g))?;
            }
            "qlinkto" => self.change_behavior(u, state, i, g, |p| p.link_menu(i, g, j))?,
            "qslot" => {
                self.selected_menu = linked()?;
                self.selected_item = j;
                self.key_mode = 3;
                *menu = "picker".into();
            }
            "qadd" | "qremove" => {
                let idx = linked()?;
                self.change_behavior(u, state, i, g, |p| {
                    p.virtual_edit(
                        i,
                        idx,
                        j,
                        if k == "qadd" { "vmadd" } else { "vmremove" },
                        "",
                    )
                })?;
            }
            _ => return Err("未知输入操作".into()),
        }
        Ok(())
    }
    pub(super) fn quick_menu(
        &mut self,
        u: &Studio,
        state: &State,
        i: usize,
        value: &str,
    ) -> Result<(), String> {
        let group = self.group.clone();
        let n = self.active;
        self.change_behavior(u, state, i, &group, |p| {
            p.create_linked_menu(i, &group, n, value)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stick_clicks_never_enter_movement_controls() {
        for (side, group) in ["左摇杆", "右摇杆"].into_iter().enumerate() {
            let center = NAMES[7 + side];
            assert_eq!(source(center), None);
            let directions = &stick::DIRECTIONS[side * 4..side * 4 + 4];
            for (mode, _) in advanced::quick_modes(group) {
                let buttons = inputs(group, mode);
                assert!(buttons.iter().all(|(_, key)| source(key) == Some(group)));
                if *mode == "scrollwheel" {
                    assert_eq!(buttons.len(), 2);
                    assert_eq!(selection(group, mode, center), format!("{group}逆时针"));
                } else {
                    assert_eq!(buttons.len(), 4);
                    assert_eq!(selection(group, mode, center), directions[0]);
                    for &dir in directions {
                        assert_eq!(selection(group, mode, dir), dir);
                    }
                }
            }
        }
    }

    #[test]
    fn pad_inputs_always_return_to_their_own_behavior_panel() {
        for (pad, _) in PADS {
            for (mode, _) in advanced::quick_modes(pad) {
                let buttons = inputs(pad, mode);
                assert_eq!(buttons[0].1, pad);
                assert_eq!(buttons[1].1, format!("{}触摸", title(pad)));
                for (_, key) in &buttons {
                    assert_eq!(source(key), Some(pad));
                    assert_eq!(selection(pad, mode, key), *key);
                }
                assert_eq!(
                    buttons.len(),
                    match *mode {
                        "dpad" | "four_buttons" | "2dscroll" => 6,
                        "scrollwheel" => 4,
                        _ => 2,
                    }
                );
            }
        }
    }

    #[test]
    fn mode_changes_select_a_visible_input() {
        assert_eq!(
            selection("左摇杆", "scrollwheel", "左摇杆下"),
            "左摇杆逆时针"
        );
        assert_eq!(
            selection("右摇杆", "scrollwheel", "右摇杆顺时针"),
            "右摇杆顺时针"
        );
        assert_eq!(selection("右摇杆", "dpad", "右摇杆顺时针"), "右摇杆上");
        assert_eq!(
            selection("触控板", "single_button", "右触控板触摸"),
            "右触控板触摸"
        );
        assert_eq!(
            selection("左触控板", "single_button", "左触控板左"),
            "左触控板"
        );
    }
}

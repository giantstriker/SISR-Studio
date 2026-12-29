//! Compact source selector and Steam behavior controls for the simple layout.
use super::*;

const VIRTUAL: [&str; 3] = ["径向菜单", "触摸菜单", "热键栏菜单"];
// Steam source 11 covers the entire PS touchpad. Keep source 2's historical
// click name so existing saved selections and the physical pad index still match.
const PADS: [(&str, &str); 3] = [
    ("左触控板", "左"),
    ("中触控板", "中 · 整板"),
    ("触控板", "右"),
];
const MODIFIERS: [&str; 16] = [
    "左肩键",
    "右肩键",
    "下方键",
    "右方键",
    "左方键",
    "上方键",
    "左摇杆按下",
    "右摇杆按下",
    "左扳机",
    "右扳机",
    "菜单",
    "返回",
    "方向上",
    "方向下",
    "方向左",
    "方向右",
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
    if g == "触控板" { "右触控板" } else { g }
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
fn label(g: &str, mode: &str) -> &'static str {
    advanced::quick_modes(g)
        .iter()
        .find(|(key, _)| *key == mode)
        .map(|(_, s)| *s)
        .unwrap_or("自定义行为")
}
pub(super) fn header(f: &mut Frame, u: &Studio, p: &Profile, x: i32, g: &str) -> bool {
    let i = u.get_set_index() as usize;
    let is_pad = g.contains("触控板");
    let name = title(g);
    let input = u.get_input_name();
    let mode = p.quick_mode(i, g).unwrap_or_default();
    let linked = p.linked_menu(i, g);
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
    let mode_title = if p.mode_shift(i, g).is_some() {
        "行为 ＋ 切换"
    } else {
        "行为"
    };
    f.btn(
        x + 115,
        103,
        189,
        28,
        format!("{mode_title}  ·  {caption}    ▼"),
        "qbehavior",
        KEY,
    )
    .ink = col(CYAN);
    f.icon(
        x + 307,
        103,
        32,
        28,
        "\u{e713}",
        if linked.is_some() {
            "native"
        } else {
            "qsettings"
        },
        DIM,
    );
    if linked.is_none() && motion::supported(&mode) {
        f.icon(x + 343, 103, 32, 28, "\u{e713}", "qadvanced", CYAN);
    }
    f.icon(x + 381, 103, 30, 28, "\u{e711}", "closequick", DIM)
        .font = 10;
    if is_pad {
        for (index, (key, text)) in PADS.iter().copied().enumerate() {
            let tab = f.btn(
                x + 136 * index as i32,
                138,
                131,
                27,
                text,
                format!("qinput:{key}"),
                if key == g { BLUE } else { ROW },
            );
            tab.bold = key == g;
        }
    }
    let offset = if is_pad { 31 } else { 0 };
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
        f.btn(x + 315, 144 + offset, 88, 27, "Steam 编辑", "native", KEY);
        let count = ((f.h - 288 - offset) / 36).max(1) as usize;
        for (j, item) in items.iter().enumerate().take(count) {
            let y = 182 + offset + j as i32 * 36;
            f.btn(x, y, 360, 32, item, format!("qslot:{j}"), KEY);
            f.btn(x + 364, y, 39, 32, "−", format!("qremove:{j}"), ROW);
        }
        let y = 188 + offset + items.len().min(count) as i32 * 36;
        if items.len() > count {
            f.btn(x, y, 403, 30, "在 Steam 中查看全部菜单项  ↗", "native", KEY);
        } else {
            f.btn(x, y, 403, 30, "＋ 添加菜单项", "qadd", KEY);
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
    let action = if lane == 3 {
        "qbehavior"
    } else if linked.is_none() && motion::supported(&mode) {
        "qadvanced"
    } else {
        "qsettings"
    };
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
    if linked.is_none() && motion::supported(&mode) {
        f.btn(
            x + 154,
            214 + offset,
            249,
            31,
            "    高级设置",
            "qadvanced",
            KEY,
        );
        f.icon(x + 228, 214 + offset, 24, 31, "\u{e713}", "qadvanced", CYAN);
    } else {
        f.btn(
            x + 154,
            214 + offset,
            249,
            31,
            if lane == 3 {
                "选择行为"
            } else if is_pad {
                "触控板设置"
            } else {
                "摇杆设置"
            },
            action,
            KEY,
        );
    }
    f.text(
        x,
        262 + offset,
        404,
        24,
        format!("正在编辑  ·  {set}"),
        12,
        CYAN,
    );
    f.text(
        x,
        287 + offset,
        406,
        23,
        if i == 0 {
            "编辑时不会自动切换 Steam 当前使用的操作集。"
        } else {
            "请先在 Steam 中触发操作集切换，再测试此行为。"
        },
        12,
        DIM,
    );
    let mut y = 321 + offset;
    if matches!(mode.as_str(), "joystick_mouse" | "absolute_mouse") {
        let value = sensitivity(p, i, g);
        f.text(x, y, 150, 32, "鼠标灵敏度", 13, WHITE);
        f.btn(x + 152, y, 38, 32, "−", "qsens:0", KEY);
        f.btn(x + 194, y, 86, 32, value, "", INPUT);
        f.btn(x + 284, y, 38, 32, "＋", "qsens:1", KEY);
        f.btn(x + 326, y, 77, 32, "设为 100", "qsens:2", ROW);
        y += 45;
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
    f.btn(
        x,
        y + 5,
        403,
        30,
        "在 Steam 中打开进阶布局  ↗",
        "native",
        KEY,
    );
    true
}

fn sensitivity(p: &Profile, i: usize, g: &str) -> i32 {
    p.read_setting(i, 0, g, "sensitivity")
        .and_then(|v| v.parse().ok())
        .unwrap_or(100)
}

pub(super) fn draw_option(f: &mut Frame, x: i32, y: i32, width: i32, h: i32, text: &str, id: &str) {
    let selected = text.starts_with('✓');
    let caption = text
        .trim_start_matches('✓')
        .trim_start()
        .trim_start_matches('＋')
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
        _ if id == "qshift" => "\u{e8ab}",
        _ => "\u{e8bc}",
    };
    if matches!(id, "qnew:0" | "qshift") {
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
    modifier: usize,
) -> Vec<(String, String)> {
    let i = u.get_set_index() as usize;
    let mut list = vec![];
    match kind {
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
        "qshift" => {
            let shift = p.mode_shift(i, g);
            if shift.is_some() {
                list.push(("移除模式切换".into(), "qclearshift".into()));
            }
            for (n, b) in MODIFIERS.iter().enumerate() {
                let mark = if shift.as_ref().is_some_and(|(button, _)| button == *b) {
                    "✓  "
                } else {
                    ""
                };
                list.push((
                    format!("{mark}按住 {} 时  ›", input_title(input_mode(u), b)),
                    format!("qmod:{n}"),
                ));
            }
        }
        "qlink" => {
            for (n, (name, _)) in p.menus().iter().enumerate() {
                list.push((name.clone(), format!("qlinkto:{n}")));
            }
        }
        _ => {
            let alt = kind == "qalt";
            let current = p.quick_mode(i, g).unwrap_or_default();
            let shift = p.mode_shift(i, g);
            for (n, (key, name)) in advanced::quick_modes(g).iter().enumerate() {
                let active = if alt {
                    shift.as_ref().is_some_and(|(button, v)| {
                        MODIFIERS.get(modifier).copied() == Some(button.as_str()) && v == key
                    })
                } else {
                    *key == current
                };
                list.push((
                    format!("{}  {name}", if active { "✓" } else { "　" }),
                    format!("{}:{n}", if alt { "qaltvalue" } else { "qvalue" }),
                ));
            }
            if !alt {
                for (n, t) in VIRTUAL.iter().enumerate() {
                    list.push((format!("＋  创建{t}…"), format!("qnew:{n}")));
                }
                if !p.menus().is_empty() {
                    list.push(("使用现有虚拟菜单  ›".into(), "qlink".into()));
                }
                list.push((
                    if let Some((b, m)) = shift {
                        format!(
                            "模式切换 · {} / {}  ›",
                            input_title(input_mode(u), &b),
                            label(g, &m)
                        )
                    } else {
                        "创建模式切换  ›".into()
                    },
                    "qshift".into(),
                ));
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
        let g = source(&input).ok_or("请先选择摇杆或触控板")?;
        let linked = || {
            state
                .borrow()
                .profile
                .linked_menu(i, g)
                .ok_or("请先绑定虚拟菜单")
        };
        match k {
            "qbehavior" | "qdevice" | "qshift" | "qlink" => {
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
            "qsens" => {
                self.change_behavior(u, state, i, g, |p| {
                    if !matches!(
                        p.quick_mode(i, g).as_deref(),
                        Some("joystick_mouse" | "absolute_mouse")
                    ) {
                        return Err("请先选择鼠标行为".into());
                    }
                    let current = sensitivity(p, i, g);
                    let value = match j {
                        0 => current.saturating_sub(5),
                        1 => current.saturating_add(5),
                        _ => 100,
                    }
                    .clamp(1, 1000);
                    p.write_setting(i, 0, g, "sensitivity", &value.to_string())
                })?;
            }
            "qsettings" | "qadvanced" => {
                self.motion_advanced = k == "qadvanced";
                if state.borrow().profile.describe_group(i, g).is_none() {
                    return Err("请先选择输入行为".into());
                }
                self.group = g.into();
                *menu = "group".into()
            }
            "qvalue" | "qaltvalue" => {
                let (key, _) = advanced::quick_modes(g).get(j).ok_or("无法识别输入行为")?;
                let trigger = MODIFIERS
                    .get(self.quick_modifier)
                    .copied()
                    .unwrap_or("左肩键");
                self.change_behavior(u, state, i, g, |p| {
                    if k == "qvalue" {
                        p.set_quick_mode(i, g, key)
                    } else {
                        p.set_mode_shift(i, g, trigger, key)
                    }
                })?;
            }
            "qclearshift" => {
                self.change_behavior(u, state, i, g, |p| p.set_mode_shift(i, g, "", ""))?
            }
            "qmod" => {
                self.quick_modifier = j;
                *menu = "qalt".into();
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

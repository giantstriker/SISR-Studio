use crate::vdf::{self, Entry};
use std::{collections::HashMap, ops::Range};

#[derive(Clone)]
pub struct Binding {
    pub source: String,
    pub trigger: String,
    // Read from this activator when parsing, not from the last open menu.
    pub chord_button: Option<Box<str>>,
    pub chord_mask: Option<i64>,
    pub output: String,
    pub preset: Option<u32>,
    pub span: Range<usize>,
}
// Index the extra active modeshift links once per document. Never parse a
// whole profile for each of the alternate controls on every frame.
#[derive(Clone)]
pub(crate) struct Shift {
    pub source: String,
    pub id: String,
    pub modifiers: Vec<String>,
    pub mode: String,
    pub menu: Option<String>,
}

#[derive(Clone)]
pub struct Set {
    pub id: String,
    pub title: String,
    pub rows: Vec<Binding>,
    pub(crate) shifts: Vec<Shift>,
}
#[derive(Clone)]
pub struct Profile {
    pub layer: Option<String>,
    pub sets: Vec<Set>,
    pub controller: String,
    pub text: String,
}
// Steam stores physical mode-shift modifiers independently of the
// behavior currently assigned to the same control.
const SHIFT_KEYS: &[(&str, &str)] = &[
    ("方向左", "dpad_west"), ("方向右", "dpad_east"),
    ("方向上", "dpad_north"), ("方向下", "dpad_south"),
    ("下方键", "button_a"), ("右方键", "button_b"),
    ("左方键", "button_x"), ("上方键", "button_y"),
    ("左摇杆按下", "left_stick_click"), ("右摇杆按下", "right_stick_click"),
    ("左扳机", "left_trigger"), ("右扳机", "right_trigger"),
    ("左扳机软拉", "left_trigger_threshold"), ("右扳机软拉", "right_trigger_threshold"),
    ("左触控板", "left_click"), ("触控板", "right_click"),
    ("左触控板触摸", "left_trackpad_touch"), ("右触控板触摸", "right_trackpad_touch"),
];

pub(crate) fn shift_key(name: &str) -> Option<&'static str> {
    SHIFT_KEYS.iter().find(|&&(label, _)| label == name).map(|&(_, key)| key)
}

pub(crate) fn source(group: &str, key: &str) -> String {
    let k = key.to_ascii_lowercase();
    if group == "gyro" {
        if let Some(d) = gyro_direction(&k) {
            return format!("陀螺仪{d}");
        }
    }
    let stick_key=match k.as_str(){
        "button_y"=>"dpad_north","button_a"=>"dpad_south",
        "button_x"=>"dpad_west","button_b"=>"dpad_east",_=>&k
    };
    if let Some(n) = crate::stick::name(group, stick_key) {
        return n.to_owned();
    }
    let prefix = match group {
        "left_trackpad" => "左触控板",
        "right_trackpad" => "右触控板",
        "center_trackpad" => "中触控板",
        "joystick" => "左摇杆",
        "right_joystick" => "右摇杆",
        _ => "",
    };
    if !prefix.is_empty() {
        let suffix = match k.as_str() {
            "scroll_clockwise" => Some("顺时针"),
            "scroll_counterclockwise" => Some("逆时针"),
            "dpad_north" | "button_y" if group.ends_with("trackpad") => Some("上"),
            "dpad_south" | "button_a" if group.ends_with("trackpad") => Some("下"),
            "dpad_west" | "button_x" if group.ends_with("trackpad") => Some("左"),
            "dpad_east" | "button_b" if group.ends_with("trackpad") => Some("右"),
            _ => None,
        };
        if let Some(suffix) = suffix {
            return format!("{prefix}{suffix}");
        }
    }
    match k.as_str() {
        "touch" if group == "left_trackpad" => "左触控板触摸",
        "touch" if group == "right_trackpad" => "右触控板触摸",
        "touch" if group == "center_trackpad" => "中触控板触摸",
        "click" if group == "left_trackpad" => "左触控板",
        "click" if group == "center_trackpad" => "中触控板",
        "button_guide" if group=="switch" => "PS / HOME",
        "button_back_left" => "左背键",
        "button_back_right" => "右背键",
        "button_capture" if group == "switch" => "截屏键",
        "click" if group == "right_trackpad" => "触控板",
        "button_escape" => "菜单",
        "button_menu" => "返回",
        "click" | "full_pull" if group == "left_trigger" => "左扳机",
        "click" | "full_pull" if group == "right_trigger" => "右扳机",
        "edge" | "soft_pull" if group == "left_trigger" => "左扳机软拉",
        "edge" | "soft_pull" if group == "right_trigger" => "右扳机软拉",
        "button_y" if group == "dpad" => "方向上",
        "button_a" if group == "dpad" => "方向下",
        "button_x" if group == "dpad" => "方向左",
        "button_b" if group == "dpad" => "方向右",
        "dpad_north" if group == "button_diamond" => "上方键",
        "dpad_south" if group == "button_diamond" => "下方键",
        "dpad_west" if group == "button_diamond" => "左方键",
        "dpad_east" if group == "button_diamond" => "右方键",
        "button_a" => "下方键",
        "button_b" => "右方键",
        "button_x" => "左方键",
        "button_y" => "上方键",
        "button_shoulder_left" if group == "switch" => "左肩键",
        "button_shoulder_right" if group == "switch" => "右肩键",
        "left_bumper" => "左肩键",
        "right_bumper" => "右肩键",
        "button_start" => "菜单",
        "button_back" => "返回",
        "dpad_north" if group == "dpad" => "方向上",
        "dpad_south" if group == "dpad" => "方向下",
        "dpad_west" if group == "dpad" => "方向左",
        "dpad_east" if group == "dpad" => "方向右",
        "click" if group == "joystick" => "左摇杆按下",
        "click" if group == "right_joystick" => "右摇杆按下",
        _ => return format!("{group} · {key}"),
    }
    .to_owned()
}
// Preserve dormant bindings in the text, but never pick the old dpad input
// when editing the same position on the trackpad's four-button layout.
fn gyro_direction(key: &str) -> Option<&'static str> {
    match key {
        "dpad_north" => Some("上"),
        "dpad_south" => Some("下"),
        "dpad_west" => Some("左"),
        "dpad_east" => Some("右"),
        _ => None,
    }
}
pub(crate) fn active_key(group: &str, mode: &str, key: &str) -> bool {
    if matches!(group, "button_diamond" | "dpad") && matches!(mode,"four_buttons" | "buttons" | "dpad") {
        if gyro_direction(key).is_some() { return mode == "dpad"; }
        if matches!(key,"button_a" | "button_b" | "button_x" | "button_y") { return mode != "dpad"; }
    }
    if group == "gyro" && gyro_direction(key).is_some() {
        return matches!(mode,"dpad" | "2dscroll");
    }
    if crate::stick::SOURCES.contains(&group) && matches!(key,"button_a"|"button_b"|"button_x"|"button_y"){
        return mode=="four_buttons";
    }
    if crate::stick::name(group, key).is_some() {
        // A previous WASD layout can remain in inputs while an analog
        // behavior is selected. Only the center click is shared by both.
        return matches!(mode,"dpad" | "2dscroll");
    }
    if group.ends_with("trackpad") {
        match key {
            "button_a" | "button_b" | "button_y" | "button_x" => return mode == "four_buttons",
            "dpad_north" | "dpad_south" | "dpad_west" | "dpad_east" => {
                return matches!(mode, "dpad" | "2dscroll");
            }
            _ => {}
        }
    }
    if matches!(key, "scroll_clockwise" | "scroll_counterclockwise") {
        return mode == "scrollwheel";
    }
    true
}
fn trigger(s: &str) -> String {
    match s.to_ascii_lowercase().as_str() {
        "full_press" => "普通按压",
        "start_press" => "开始按压",
        "release" | "release_press" => "释放按压",
        "long_press" | "hold_press" => "长按",
        "double_press" => "双击",
        "chord" => "组合键",
        _ => s,
    }
    .to_owned()
}
pub(crate) fn preset_id(raw: &str) -> Option<u32> {
    let mut fields = raw.split(',').next()?.split_whitespace();
    if !fields.next()?.eq_ignore_ascii_case("controller_action")
        || !fields.next()?.eq_ignore_ascii_case("change_preset")
    {
        return None;
    }
    fields.next()?.parse::<u32>().ok()?.checked_sub(1)
}
// Steam serializes the unused "Add command" slot beside real bindings.
pub(crate) fn placeholder(raw: &str) -> bool {
    raw.split(',')
        .next()
        .unwrap_or("")
        .trim()
        .eq_ignore_ascii_case("controller_action empty_sub_command")
}
pub(crate) fn real_bindings(list: &crate::vdf::Entry) -> impl Iterator<Item = &crate::vdf::Entry> {
    let populated = list
        .all("binding")
        .any(|b| b.value.as_deref().is_some_and(|raw| !placeholder(raw)));
    list.all("binding")
        .filter(move |b| !populated || !b.value.as_deref().is_some_and(placeholder))
}
fn output(raw: &str, titles: &HashMap<u32, String>) -> String {
    let mut fields = raw.split(',');
    let command = fields.next().unwrap_or("").trim();
    let mut cmd = command.split_whitespace();
    let kind = cmd.next().unwrap_or("").to_ascii_lowercase();
    let arg = cmd.next().unwrap_or("");
    if kind == "controller_action" && arg.eq_ignore_ascii_case("change_preset") {
        return preset_id(raw)
            .and_then(|id| titles.get(&id))
            .map(|s| format!("切换到「{s}」"))
            .unwrap_or("切换操作集".to_owned());
    }
    let name = fields.next().unwrap_or("").trim();
    let label = match kind.as_str() {
        "controller_action" => crate::picker::mouse_caption(command).unwrap_or_else(|| {
            crate::picker::system_view_label(command).unwrap_or("进阶指令").to_owned()
        }),
        "key_press" => crate::picker::system_view_label(command)
            .map(str::to_owned).unwrap_or_else(|| format!("键盘 · {arg}")),
        "mouse_button" | "mouse_wheel" => format!("鼠标 · {arg}"),
        "xinput_button" => format!("手柄 · {arg}"),
        "xinput_trigger" => format!("扳机 · {arg}"),
        "mode_shift" => format!(
            "模式切换 · {}",
            match arg {
                "joystick" => "左摇杆",
                "right_joystick" => "右摇杆",
                "left_trackpad" => "左触控板",
                "right_trackpad" => "右触控板",
                "center_trackpad" => "中触控板（整板）",
                "button_diamond" => "正面按键",
                "dpad" => "方向键",
                "left_trigger" => "左扳机",
                "right_trigger" => "右扳机",
                "gyro" => "陀螺仪",
                "left_gyro" => "左侧陀螺仪",
                _ => arg,
            }
        ),
        _ => "进阶指令".into(),
    };
    if name.is_empty() {
        label
    } else {
        format!("{name}  /  {label}")
    }
}
fn title(root: &Entry, p: &Entry) -> String {
    let name = p.text("name");
    let t = root
        .get(if p.text("parent_preset").is_empty() {
            "actions"
        } else {
            "action_layers"
        })
        .and_then(|a| a.get(name))
        .map(|a| a.text("title"))
        .unwrap_or("");
    let shown = if t.is_empty() || t.starts_with('#') {
        name
    } else {
        t
    };
    if shown.eq_ignore_ascii_case("default") || shown.is_empty() {
        "默认操作集".into()
    } else {
        shown.to_owned()
    }
}
impl Profile {
    pub fn parse(text: String) -> Result<Self, String> {
        Self::parse_selected(text, None)
    }
    pub fn parse_selected(text: String, layer: Option<&str>) -> Result<Self, String> {
        let root = vdf::read(&text)?;
        let groups: HashMap<_, _> = root.all("group").map(|g| (g.text("id"), g)).collect();
        let mut presets: Vec<_> = root
            .all("preset")
            .filter(|p| {
                p.text("layer") != "1"
                    && p.text("is_layer") != "1"
                    && p.text("actionset_layer") != "1"
                    && [
                        "parent_preset",
                        "parent_preset_id",
                        "parent_set",
                        "parent_id",
                    ]
                    .iter()
                    .all(|k| p.text(k).is_empty())
                    && root
                        .get("action_layers")
                        .and_then(|m| m.get(p.text("name")))
                        .is_none()
            })
            .collect();
        if let Some(id) = layer {
            let extra = root
                .all("preset")
                .find(|p| p.text("id") == id && !p.text("parent_preset").is_empty())
                .ok_or("找不到此操作集层")?;
            presets.push(extra);
        }
        let titles: HashMap<u32, String> = presets
            .iter()
            .filter_map(|p| Some((p.text("id").parse().ok()?, title(&root, p))))
            .collect();
        let mut sets = vec![];
        for p in presets {
            let mut rows = vec![];
            if let Some(links) = p.get("group_source_bindings") {
                for link in &links.children {
                    let mut words = link.value.as_deref().unwrap_or("").split_whitespace();
                    let group = words.next().unwrap_or("");
                    if words.next() != Some("active") || words.any(|w| w == "modeshift") {
                        continue;
                    }
                    let Some(g) = groups.get(link.name.as_str()) else {
                        continue;
                    };
                    let Some(inputs) = g.get("inputs") else {
                        continue;
                    };
                    for input in &inputs.children {
                        if !active_key(group, g.text("mode"), &input.name) {
                            continue;
                        }
                        let Some(acts) = input.get("activators") else {
                            continue;
                        };
                        for act in &acts.children {
                            let Some(list) = act.get("bindings") else {
                                continue;
                            };
                            for b in real_bindings(list) {
                                if let Some(raw) = &b.value {
                                    rows.push(Binding {
                                        source: if group == "switch" && raw.starts_with("mode_shift ") {
                                            SHIFT_KEYS.iter().find(|&&(_, key)| key.eq_ignore_ascii_case(&input.name))
                                                .map(|&(label, _)| label.to_owned())
                                                .unwrap_or_else(|| source(group, &input.name))
                                        } else {
                                            source(group, &input.name)
                                        },
                                        trigger: trigger(&act.name),
                                        chord_button: act.get("settings")
                                            .and_then(|s| s.get("chord_button"))
                                            .and_then(|s| s.value.as_deref())
                                            .filter(|v| !v.is_empty())
                                            .map(Box::from),
                                        chord_mask: act.get("settings")
                                            .and_then(|s| s.text("gyro_ratchet_button_mask").parse().ok()),
                                        output: output(raw, &titles),
                                        preset: preset_id(raw),
                                        span: b.span.clone(),
                                    });
                                }
                            }
                        }
                    }
                }
            }
            let mut shifts = Vec::new();
            for link in p.get("group_source_bindings").into_iter().flat_map(|s| &s.children) {
                let mut words = link.value.as_deref().unwrap_or("").split_whitespace();
                let Some(src) = words.next() else { continue };
                if words.next()!=Some("active") || !words.any(|w|w=="modeshift")
                    || !crate::advanced::layout::shiftable(src) { continue; }
                let Some(g) = groups.get(link.name.as_str()) else {continue};
                let modifiers = rows.iter().filter_map(|b|{
                    let mut tokens = text[b.span.clone()].trim_matches('"').split(',').next()?.split_whitespace();
                    (tokens.next()==Some("mode_shift") && tokens.next()==Some(src)
                        && tokens.next()==Some(link.name.as_str()) && tokens.next().is_none()).then(||b.source.clone())
                }).collect();
                let menu=crate::advanced::menus::resolve(&root,g);
                shifts.push(Shift {
                    source:src.into(),id:link.name.clone(),modifiers,
                    mode:menu.unwrap_or(g).text("mode").to_owned(),
                    menu:menu.map(|m|crate::advanced::menus::title(m).to_owned()),
                });
            }
            sets.push(Set {
                shifts,
                id: p.text("id").to_owned(),
                title: title(&root, p),
                rows,
            });
        }
        if sets.is_empty() {
            return Err("没有可读取的独立操作集".into());
        }
        Ok(Self {
            layer: layer.map(str::to_owned),
            sets,
            controller: root.text("controller_type").into(),
            text,
        })
    }
    pub fn switch_target(&self, set: usize, source: &str, down: bool) -> Option<(usize, usize)> {
        let trigger = if down { "开始按压" } else { "释放按压" };
        self.sets
            .get(set)?
            .rows
            .iter()
            .enumerate()
            .find_map(|(row, b)| {
                if b.source != source || b.trigger != trigger {
                    return None;
                }
                let id = b.preset?;
                self.sets
                    .iter()
                    .position(|s| s.id.parse::<u32>().ok() == Some(id))
                    .map(|target| (row, target))
            })
    }
    pub fn held_switch(&self, set: usize, key: &str) -> Option<(usize, usize, usize)> {
        let (row, target) = self.switch_target(set, key, true)?;
        let (back, origin) = self.switch_target(target, key, false)?;
        (origin == set && target != set).then_some((row, target, back))
    }
    pub fn replace(&self, set: usize, row: usize, command: &str) -> Result<Self, String> {
        let binding = self
            .sets
            .get(set)
            .and_then(|s| s.rows.get(row))
            .ok_or("请先选择指令")?;
        if self
            .sets
            .iter()
            .enumerate()
            .any(|(i, s)| i != set && s.rows.iter().any(|b| b.span == binding.span))
        {
            return Err("此按键组被多个操作集共享，暂不修改".into());
        }
        let mut next = self.text.clone();
        let token = retarget(&next[binding.span.clone()], command);
        next.replace_range(binding.span.clone(), &token);
        Self::parse_selected(next, self.layer.as_deref())
    }
}
#[test]
fn legacy_shoulder_names_edit_the_same_control_and_preserve_steam_keys() {
    let fixture = include_str!("../examples/controller-test.vdf");
    let canonical = fixture.replace("button_shoulder_left","left_bumper")
        .replace("button_shoulder_right","right_bumper");
    for original in [fixture, canonical.as_str()] {
        let p = Profile::parse(original.to_owned()).unwrap();
        for (name, command) in [
            ("左肩键", "xinput_button SHOULDER_LEFT"),
            ("右肩键", "xinput_button SHOULDER_RIGHT"),
        ] {
            let row = p.sets[0].rows.iter().position(|r|r.source == name).unwrap();
            let next = p.replace(0,row,"key_press F9").unwrap();
            assert_eq!(next.text, original.replacen(command,"key_press F9",1));
            assert_eq!(next.sets[0].rows.iter().filter(|r|r.source == name).count(),1);
            let double = p.add(0,name,1,"key_press TAB").unwrap();
            assert_eq!(double.text.matches("left_bumper").count(), original.matches("left_bumper").count());
            assert_eq!(double.text.matches("right_bumper").count(), original.matches("right_bumper").count());
            assert_eq!(double.sets[0].rows.iter().filter(|r|r.source == name).count(),2);
        }
    }
}

#[test]
fn edits_one_binding() {
    let s = include_str!("../examples/demo.vdf");
    let p = Profile::parse(s.into()).unwrap();
    assert_eq!(p.sets.len(), 2);
    assert_eq!(p.sets[0].rows[1].output, "切换到「背包」");
    let q = p.replace(0, 0, "key_press W").unwrap();
    assert_eq!(
        q.text,
        s.replacen("xinput_button A, , ", "key_press W, , ", 1)
    );
    assert_eq!(q.sets[1].rows[1].output, "切换到「默认操作集」");
}

pub(crate) fn binding_token(cmd: &str) -> String {
    if cmd.starts_with("mode_shift ") { vdf::quote(cmd) }
    else { vdf::quote(&format!("{cmd}, , ")) }
}

pub(crate) fn retarget(token: &str, cmd: &str) -> String {
    if cmd.starts_with("mode_shift ") && (!token.contains(',') || token.ends_with(", , \"")) {
        return binding_token(cmd);
    }
    let mut head = vdf::quote(cmd);
    if let Some((_, suffix)) = token
        .split_once(',')
        .filter(|_| token.starts_with('"') && token.ends_with('"'))
    {
        head.pop();
        head.push(',');
        head.push_str(suffix);
        head
    } else {
        vdf::quote(&format!("{cmd}, , "))
    }
}
#[test]
fn retains_binding_metadata() {
    let s = include_str!("../examples/demo.vdf").replacen(
        "xinput_button A, , ",
        r#"xinput_button A, 跳跃 \"test\", unknown, more"#,
        1,
    );
    let p = Profile::parse(s.clone()).unwrap();
    assert_eq!(
        p.replace(0, 0, "key_press W").unwrap().text,
        s.replacen("xinput_button A", "key_press W", 1)
    )
}

#[test]
fn same_name_switch_uses_stable_preset_ids() {
    let mut p = Profile::parse(include_str!("../examples/demo.vdf").into()).unwrap();
    p.sets[1].title = p.sets[0].title.clone();
    let (row, target, back) = p.held_switch(0, "上方键").unwrap();
    assert_eq!((row, target, back), (1, 1, 1));
    assert_eq!(p.switch_target(target, "上方键", false), Some((back, 0)));
    let q = p.unpair(0, "上方键").unwrap();
    assert!(q.held_switch(0, "上方键").is_none());
    for (i, old) in p.sets.iter().enumerate() {
        let keep = old
            .rows
            .iter()
            .filter(|r| r.source != "上方键")
            .map(|r| (&r.source, &r.trigger, &r.output))
            .collect::<Vec<_>>();
        assert_eq!(
            q.sets[i]
                .rows
                .iter()
                .map(|r| (&r.source, &r.trigger, &r.output))
                .collect::<Vec<_>>(),
            keep
        );
    }
}

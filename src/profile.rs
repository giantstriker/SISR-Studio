use crate::vdf::{self, Entry};
use std::{collections::HashMap, ops::Range};

pub struct Binding {
    pub source: String,
    pub trigger: String,
    pub output: String,
    pub preset: Option<u32>,
    pub span: Range<usize>,
}
pub struct Set {
    pub id: String,
    pub title: String,
    pub rows: Vec<Binding>,
}
pub struct Profile {
    pub layer: Option<String>,
    pub sets: Vec<Set>,
    pub controller: String,
    pub text: String,
}
pub(crate) fn source(group: &str, key: &str) -> String {
    let k = key.to_ascii_lowercase();
    if let Some(n) = crate::stick::name(group, &k) {
        return n.to_owned();
    }
    match k.as_str() {
        "touch" if group == "left_trackpad" => "左触控板触摸",
        "touch" if matches!(group, "right_trackpad" | "center_trackpad") => "右触控板触摸",
        "click" if group == "left_trackpad" => "左触控板",
        "button_back_left" => "左背键",
        "button_back_right" => "右背键",
        "click" if group.contains("trackpad") => "触控板",
        "button_escape" => "菜单",
        "button_menu" => "返回",
        "click" | "soft_pull" if group == "left_trigger" => "左扳机",
        "click" | "soft_pull" if group == "right_trigger" => "右扳机",
        "button_a" => "下方键",
        "button_b" => "右方键",
        "button_x" => "左方键",
        "button_y" => "上方键",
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
fn preset_id(raw: &str) -> Option<u32> {
    let mut fields = raw.split(',').next()?.split_whitespace();
    if !fields.next()?.eq_ignore_ascii_case("controller_action")
        || !fields.next()?.eq_ignore_ascii_case("change_preset")
    {
        return None;
    }
    fields.next()?.parse::<u32>().ok()?.checked_sub(1)
}
fn output(raw: &str, titles: &HashMap<u32, String>) -> String {
    let mut fields = raw.split(',');
    let mut cmd = fields.next().unwrap_or("").split_whitespace();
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
        "key_press" => format!("键盘 · {arg}"),
        "mouse_button" | "mouse_wheel" => format!("鼠标 · {arg}"),
        "xinput_button" => format!("手柄 · {arg}"),
        "xinput_trigger" => format!("扳机 · {arg}"),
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
                    if words.next() != Some("active") {
                        continue;
                    }
                    let Some(inputs) = groups.get(link.name.as_str()).and_then(|g| g.get("inputs"))
                    else {
                        continue;
                    };
                    for input in &inputs.children {
                        let Some(acts) = input.get("activators") else {
                            continue;
                        };
                        for act in &acts.children {
                            let Some(list) = act.get("bindings") else {
                                continue;
                            };
                            for b in list.all("binding") {
                                if let Some(raw) = &b.value {
                                    rows.push(Binding {
                                        source: source(group, &input.name),
                                        trigger: trigger(&act.name),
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
            sets.push(Set {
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

pub(crate) fn retarget(token: &str, cmd: &str) -> String {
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

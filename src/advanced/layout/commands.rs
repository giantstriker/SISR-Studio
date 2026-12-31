use super::*;

// Native activator masks use Steam button bits, not the indices of the
// on-screen buttons. Unknown device bits survive a visit to the quick view.
pub(crate) fn modifier_mask(name: &str) -> Option<i64> {
    let bit = match name.to_ascii_lowercase().as_str() {
        // Older Steam presets used a numeric enum. Translate only the
        // entries whose mapping is known and leave other values intact.
        "9" => 22,
        "10" => 7,
        "11" => 5,
        "12" => 6,
        "13" => 4,
        "left_bumper" => 3,
        "right_bumper" => 2,
        "left_trigger" => 1,
        "right_trigger" => 0,
        "left_stick_click" => 22,
        "right_stick_click" => 26,
        "button_a" => 7,
        "button_b" => 5,
        "button_x" => 6,
        "button_y" => 4,
        "dpad_north" => 8,
        "dpad_south" => 11,
        "dpad_west" => 10,
        "dpad_east" => 9,
        "button_back" | "button_escape" => 12,
        "button_start" | "button_menu" => 14,
        "button_guide" => 13,
        "button_capture" => 29,
        "button_back_left" => 15,
        "button_back_right" => 16,
        "button_back_left_upper" => 41,
        "button_back_right_upper" => 42,
        _ => return None,
    };
    Some(1i64 << bit)
}

pub(crate) const ACTS: &[(&str, &str)] = &[
    ("Full_Press", "普通按压"),
    ("Double_Press", "双击"),
    ("Long_Press", "长按"),
    ("Start_Press", "开始按压"),
    ("release", "释放按压"),
    ("chord", "组合键"),
    ("Soft_Press", "软按压"),
    ("Analog", "模拟输入"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Fire {
    New(Node, String),
    Extra(Node),
    Replace(Node),
    Legacy(Node),
}

impl Fire {
    // Resolve before binding. Insertions append unless an empty binding can be reused.
    pub(crate) fn replacement_target(&self, root: &Entry, pre: &Entry) -> Self {
        match self {
            Self::New(input, kind) => {
                let acts = input.child("activators");
                let pos = acts.get(root, pre).map_or(0, |a| a.all(kind).count());
                Self::Replace(acts.at(kind, pos).child("bindings").child("binding"))
            }
            Self::Extra(act) => {
                let list = act.child("bindings");
                let pos = list.get(root, pre).map_or(0, |b| {
                    b.all("binding")
                        .position(|e| e.value.as_deref().is_some_and(crate::profile::placeholder))
                        .unwrap_or_else(|| b.all("binding").count())
                });
                Self::Replace(list.at("binding", pos))
            }
            _ => self.clone(),
        }
    }

    pub(crate) fn original<'a>(&self, root: &'a Entry, pre: &'a Entry) -> Option<&'a str> {
        match self {
            Self::Replace(n) | Self::Legacy(n) => n.value(root, pre),
            _ => None,
        }
    }
    pub(crate) fn bind(
        &self,
        p: &Profile,
        i: usize,
        command: &str,
        label: &str,
    ) -> Result<Profile> {
        let command = command.trim();
        validate_text(command)?;
        validate_text(label)?;
        if command.is_empty() || command.contains(',') || label.contains(',') {
            return Err("指令和显示名不能包含英文逗号".into());
        }
        let value = quote(&format!("{command}, {label}, "));
        match self {
            Self::New(input, kind) => {
                if !ACTS.iter().any(|a| a.0 == kind) {
                    return Err("请选择触发方式".into());
                }
                let modifier = if kind == "chord" {
                    r#""settings" { "gyro_ratchet_button_mask" "8" }"#
                } else {
                    ""
                };
                let body = format!("{{ \"bindings\" {{ \"binding\" {value} }} {modifier} }}");
                input
                    .child("activators")
                    .child(kind)
                    .patch(p, i, Some(&body), true)
            }
            Self::Extra(act) => {
                let list = act.child("bindings");
                let root = read(&p.text)?;
                let pre = preset(&root, p, i)?;
                let target = self.replacement_target(&root, pre);
                if target.original(&root, pre).is_some() {
                    return target.bind(p, i, command, label);
                }
                list.child("binding").patch(p, i, Some(&value), true)
            }
            Self::Replace(node) | Self::Legacy(node) => {
                let root = read(&p.text)?;
                let pre = preset(&root, p, i)?;
                let old = node.get(&root, pre).ok_or("目标已变化，请重新选择")?;
                let raw = old.value.as_deref().ok_or("未找到绑定")?;
                if raw.split_whitespace().next() == Some("mode_shift") {
                    return Err("请在模式切换中更改切换按键".into());
                }
                let next =
                    if matches!(self, Self::Legacy(_)) && !raw.contains(',') && label.is_empty() {
                        quote(command)
                    } else if label.is_empty() {
                        retarget(&p.text[old.span.clone()], command)
                    } else {
                        quote(&component(raw, 1, label)?.replacen(
                            raw.split(',').next().unwrap_or_default(),
                            command,
                            1,
                        ))
                    };
                node.patch(p, i, Some(&next), false)
            }
        }
    }
}

// Metadata is positional. Keep further fields, including unknown icon or
// future client data, when the user changes just one component.
pub(crate) fn component(raw: &str, pos: usize, value: &str) -> Result<String> {
    validate_text(value)?;
    if value.contains(',') || !(1..=3).contains(&pos) {
        return Err("显示名不能包含英文逗号".into());
    }
    let mut parts = raw.split(',').map(str::to_owned).collect::<Vec<_>>();
    if parts.len() <= pos {
        parts.resize(pos + 1, " ".into());
    }
    parts[pos] = format!(" {value}");
    Ok(parts.join(","))
}

impl Node {
    pub(crate) fn retime(&self, p: &Profile, i: usize, kind: &str) -> Result<Profile> {
        if !ACTS.iter().any(|a| a.0 == kind)
            || !self
                .path
                .iter()
                .rev()
                .nth(1)
                .is_some_and(|(k, _)| k == "activators")
        {
            return Err("请选择触发方式".into());
        }
        let root = read(&p.text)?;
        let pre = preset(&root, p, i)?;
        self.check_path(&root, pre)?;
        let current = self.get(&root, pre).ok_or("没有触发器")?;
        if current.name.eq_ignore_ascii_case(kind) {
            return Ok(p.clone());
        }
        let private = self.zone.prepare(p, i, &root, pre)?;
        let p = private.as_ref().unwrap_or(p);
        let root = read(&p.text)?;
        let a = self.get(&root, preset(&root, p, i)?).ok_or("没有触发器")?;
        if a.value.is_some() {
            return Err("没有触发器".into());
        }
        let mut edits = vec![(a.key_start..a.span.start, format!("{} ", quote(kind)))];
        if kind == "chord" {
            if let Some(s) = unique(a, "settings")? {
                if s.value.is_some() {
                    return Err("行为分组格式错误".into());
                }
                if s.get("chord_button").is_none() && s.get("gyro_ratchet_button_mask").is_none() {
                    edits.push(set(s, "gyro_ratchet_button_mask", "8"));
                }
            } else {
                edits.push(append(
                    a,
                    r#""settings" { "gyro_ratchet_button_mask" "8" }"#.into(),
                ));
            }
        }
        change(p, edits)
    }

    pub(crate) fn swap(&self, p: &Profile, i: usize, other: &Self) -> Result<Profile> {
        if self.zone != other.zone
            || self.path.len() != other.path.len()
            || self.path.is_empty()
            || self.path[..self.path.len() - 1] != other.path[..other.path.len() - 1]
        {
            return Err("只能移动同一分组内的指令".into());
        }
        let root = read(&p.text)?;
        let pre = preset(&root, p, i)?;
        self.check_path(&root, pre)?;
        other.check_path(&root, pre)?;
        let private = self.zone.prepare(p, i, &root, pre)?;
        let p = private.as_ref().unwrap_or(p);
        let root = read(&p.text)?;
        let pre = preset(&root, p, i)?;
        let a = self.get(&root, pre).ok_or("未找到指令")?;
        let b = other.get(&root, pre).ok_or("未找到指令")?;
        let x = a.key_start..a.span.end;
        let y = b.key_start..b.span.end;
        if x == y {
            return Ok(p.clone());
        }
        change(
            p,
            vec![(x.clone(), p.text[y.clone()].into()), (y, p.text[x].into())],
        )
    }

    pub(crate) fn enable(&self, p: &Profile, i: usize, enabled: bool) -> Result<Profile> {
        let mut target = self.clone();
        let Some((kind, _)) = target.path.pop() else {
            return Err("没有触发器".into());
        };
        let Some((container, _)) = target.path.pop() else {
            return Err("没有触发器".into());
        };
        let (from, to) = if enabled {
            ("disabled_activators", "activators")
        } else {
            ("activators", "disabled_activators")
        };
        if container != from {
            return Err("目标已变化，请重新选择".into());
        }
        let root = read(&p.text)?;
        let act = self.get(&root, preset(&root, p, i)?).ok_or("没有触发器")?;
        let body = &p.text[act.span.clone()];
        let moved = target
            .child(to)
            .child(&kind)
            .patch(p, i, Some(body), true)?;
        self.remove(&moved, i)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GameAction {
    pub kind: String,
    pub set: String,
    pub key: String,
    pub label: String,
    pub mode: String,
}

fn localized(root: &Entry, key: &str) -> String {
    let Some(name) = key.strip_prefix('#') else {
        return key.into();
    };
    let Some(loc) = root.get("localization") else {
        return key.into();
    };
    let language = if crate::i18n::tr("手柄") == "手柄" {
        "schinese"
    } else {
        "english"
    };
    [language, "english"]
        .into_iter()
        .filter_map(|lang| loc.get(lang))
        .map(|d| d.text(name))
        .find(|v| !v.is_empty())
        .unwrap_or(key)
        .to_owned()
}

/// Only offer actions declared by the game for this preset. An action name
/// is the stable command identifier, not its localized display string.
pub(crate) fn game_actions(root: &Entry, pre: &Entry) -> Vec<GameAction> {
    let mut out = vec![];
    let Some(actions) = root.get("actions").and_then(|a| a.get(pre.text("name"))) else {
        return out;
    };
    let valid = |s: &str| {
        !s.is_empty()
            && !s
                .chars()
                .any(|c| c.is_whitespace() || c == ',' || c.is_control())
    };
    if !valid(&actions.name) {
        return out;
    }
    for kind in ["Button", "AnalogTrigger", "StickPadGyro"] {
        if let Some(section) = actions.get(kind) {
            for key in &section.children {
                if !valid(&key.name) {
                    continue;
                }
                let label = key.value.as_deref().unwrap_or_else(|| key.text("title"));
                out.push(GameAction {
                    kind: kind.into(),
                    set: actions.name.clone(),
                    key: key.name.clone(),
                    label: if label.is_empty() {
                        key.name.clone()
                    } else {
                        localized(root, label)
                    },
                    mode: key.text("input_mode").into(),
                });
            }
        }
    }
    out
}

impl GameAction {
    pub(crate) fn command(&self) -> String {
        let kind = if self.kind == "Button" {
            "game_action"
        } else {
            "game_action_analog"
        };
        format!("{kind} {} {}", self.set, self.key)
    }
    pub(crate) fn route(&self, p: &Profile, i: usize, zone: &Zone) -> Result<Profile> {
        let root = read(&p.text)?;
        let pre = preset(&root, p, i)?;
        let Zone::Source(source, _) = zone else {
            return Err("请选择输入组".into());
        };
        if !game_actions(&root, pre).contains(self)
            || self.kind == "Button"
            || (self.kind == "AnalogTrigger") != source.ends_with("_trigger")
        {
            return Err("此游戏动作不适用于所选输入".into());
        }
        let routed = zone
            .node()
            .child("gameactions")
            .child(&self.set)
            .put(p, i, &self.key)?;
        zone.node()
            .child("settings")
            .child("virtual_mode")
            .put(&routed, i, "1")
    }
}

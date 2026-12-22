use crate::{
    profile::Profile,
    vdf::{self, Entry, quote},
};
fn put(text: &str, section: &Entry, key: &str, value: &str) -> Result<Profile, String> {
    let mut out = text.to_owned();
    if let Some(e) = section.get(key) {
        if e.value.is_none() {
            return Err("目标字段格式不兼容".into());
        }
        out.replace_range(e.span.clone(), &quote(value))
    } else if section.value.is_none() {
        out.insert_str(
            section.span.end - 1,
            &format!("\n{} {}\n", quote(key), quote(value)),
        )
    } else {
        return Err("无法写入此节点".into());
    }
    Profile::parse(out)
}
const CURSOR: [&str; 2] = [
    "action_set_trigger_cursor_show",
    "action_set_trigger_cursor_hide",
];
// Steam stores a switch/cursor destination as the preset ID plus one, not
// the position in the editor's list. Deleting a preset must leave gaps intact.
fn preset_ref(value: &str) -> Option<u32> {
    value.trim().parse::<u32>().ok()?.checked_sub(1)
}
fn switches_to(raw: &str, id: u32) -> bool {
    let mut fields = raw.split(',').next().unwrap_or_default().split_whitespace();
    fields
        .next()
        .is_some_and(|v| v.eq_ignore_ascii_case("controller_action"))
        && fields
            .next()
            .is_some_and(|v| v.eq_ignore_ascii_case("change_preset"))
        && fields.next().and_then(preset_ref) == Some(id)
}

fn child_of(node: &Entry, id: u32, name: &str) -> bool {
    node.children.iter().any(|e| {
        let Some(value) = e.value.as_deref() else {
            return false;
        };
        let by_name = !name.is_empty() && value.eq_ignore_ascii_case(name);
        match e.name.to_ascii_lowercase().as_str() {
            "parent_set_name" => by_name,
            "parent_preset" | "parent_preset_id" | "parent_set" | "parent_id" => {
                by_name || value.parse::<u32>().ok() == Some(id)
            }
            _ => false,
        }
    })
}

type SetEdit = (std::ops::Range<usize>, &'static str);
fn remove_switches(node: &Entry, id: u32, edits: &mut Vec<SetEdit>) {
    if node.name.eq_ignore_ascii_case("bindings") {
        for b in node.all("binding") {
            if b.value.as_deref().is_some_and(|raw| switches_to(raw, id)) {
                edits.push((b.key_start..b.span.end, ""));
            }
        }
    }
    for child in &node.children {
        if child.value.is_none() {
            remove_switches(child, id, edits);
        }
    }
}

impl Profile {
    pub fn cursor(&self) -> [i32; 2] {
        let Ok(root) = vdf::read(&self.text) else {
            return [0, 0];
        };
        CURSOR.map(|key| {
            root.get("settings")
                .and_then(|s| preset_ref(s.text(key)))
                .and_then(|id| {
                    self.sets
                        .iter()
                        .position(|s| s.id.parse::<u32>().ok() == Some(id))
                })
                .map_or(0, |i| i as i32 + 1)
        })
    }
    pub fn set_cursor(&self, kind: usize, index: usize) -> Result<Self, String> {
        let key = CURSOR.get(kind).ok_or("光标状态错误")?;
        let value = if index == 0 {
            0
        } else {
            self.sets
                .get(index - 1)
                .and_then(|s| s.id.parse::<u32>().ok())
                .and_then(|n| n.checked_add(1))
                .ok_or("无效的操作集")?
        }
        .to_string();
        let root = vdf::read(&self.text)?;
        if let Some(s) = root.get("settings") {
            put(&self.text, s, key, &value)
        } else {
            let mut out = self.text.clone();
            out.insert_str(
                root.span.end - 1,
                &format!("\n\"settings\" {{ \"{key}\" \"{value}\" }}\n"),
            );
            Self::parse(out)
        }
    }
    fn delete_set(&self, root: &Entry, preset: &Entry) -> Result<Self, String> {
        let key = preset.text("id");
        let id = key.parse::<u32>().map_err(|_| "操作集编号无效")?;
        if id == 0 {
            return Err("不能删除默认操作集".into());
        }
        if self.layer.as_deref() == Some(key) {
            return Err("请在进阶布局中管理操作集层".into());
        }
        if self.sets.len() <= 1 + usize::from(self.layer.is_some()) {
            return Err("至少保留一个操作集".into());
        }
        if root.all("preset").any(|p| {
            p.key_start != preset.key_start && p.text("id").parse::<u32>().ok() == Some(id)
        }) {
            return Err("操作集编号重复，无法安全删除".into());
        }
        let name = preset.text("name");
        if root.all("preset").any(|p| child_of(p, id, name))
            || root
                .all("action_layers")
                .any(|layers| layers.children.iter().any(|l| child_of(l, id, name)))
        {
            return Err("此操作集含有操作集层。请先移除关联的操作集层，再删除此操作集。".into());
        }
        let mut edits: Vec<SetEdit> = vec![(preset.key_start..preset.span.end, "")];
        if !name.is_empty()
            && !root.all("preset").any(|p| {
                p.key_start != preset.key_start && p.text("name").eq_ignore_ascii_case(name)
            })
        {
            for actions in root.all("actions") {
                for a in actions.all(name) {
                    edits.push((a.key_start..a.span.end, ""));
                }
            }
        }
        for settings in root.all("settings") {
            for field in CURSOR {
                for rule in settings.all(field) {
                    if rule.value.as_deref().and_then(preset_ref) == Some(id) {
                        edits.push((rule.span.clone(), "\"0\""));
                    }
                }
            }
        }
        // Count inactive links and layers too, including repeated sections.
        // A shared group survives, but a switch to the removed set cannot.
        for group in root.all("group") {
            let gid = group.text("id");
            let linked = |p: &Entry| {
                p.all("group_source_bindings")
                    .any(|links| links.get(gid).is_some())
            };
            if !gid.is_empty()
                && linked(preset)
                && !root
                    .all("preset")
                    .any(|p| p.key_start != preset.key_start && linked(p))
            {
                edits.push((group.key_start..group.span.end, ""));
            } else {
                remove_switches(group, id, &mut edits);
            }
        }
        edits.sort_by_key(|(range, _)| range.start);
        let mut text = self.text.clone();
        for (range, replacement) in edits.into_iter().rev() {
            text.replace_range(range, replacement);
        }
        Self::parse_selected(text, self.layer.as_deref())
    }
    pub fn manage_set(&self, idx: usize, op: i32, title: &str) -> Result<Self, String> {
        let title = title.trim();
        if op < 2
            && (title.is_empty()
                || title.len() > 160
                || title.contains(['\n', '\r', '\0'])
                || title.starts_with('#')
                || self
                    .sets
                    .iter()
                    .any(|s| s.title.eq_ignore_ascii_case(title)))
        {
            return Err("请使用未重复的操作集名称".into());
        }
        let root = vdf::read(&self.text)?;
        let set = self.sets.get(idx).ok_or("操作集无效")?;
        let p = root
            .all("preset")
            .find(|p| p.text("id") == set.id)
            .ok_or("操作集不存在")?;
        if op == 2 {
            return self.delete_set(&root, p);
        }
        let name = p.text("name");
        if root.get("actions").is_none() {
            let mut s = self.text.clone();
            s.insert_str(root.span.end - 1, "\n\"actions\" {}\n");
            return Profile::parse(s)?.manage_set(idx, op, title);
        }
        let actions = root
            .get("actions")
            .filter(|a| a.value.is_none())
            .ok_or("缺少操作集元数据")?;
        let mut text = self.text.clone();
        if op == 0 {
            if let Some(node) = actions.get(name) {
                return put(&text, node, "title", title);
            }
            text.insert_str(
                actions.span.end - 1,
                &format!(
                    "\n{} {{ \"title\" {} \"legacy_set\" \"1\" }}\n",
                    quote(name),
                    quote(title)
                ),
            );
        } else if op == 1 {
            let next = |k: &str| {
                root.children
                    .iter()
                    .filter(|e| e.name.eq_ignore_ascii_case(k))
                    .filter_map(|a| a.text("id").parse::<u32>().ok())
                    .max()
                    .unwrap_or(0)
                    .checked_add(1)
                    .ok_or("编号溢出")
            };
            let id = next("preset")?;
            let key = format!("StudioSet{id}");
            if actions.get(&key).is_some() {
                return Err("操作集名称冲突".into());
            }
            let (groups, links) = self.cloned_groups(idx)?;
            text.insert_str(root.span.end-1,&format!("{groups}\n\"preset\" {{ \"id\" \"{id}\" \"name\" \"{key}\" \"group_source_bindings\" {{ {links} }} }}\n"));
            text.insert_str(
                actions.span.end - 1,
                &format!(
                    "\n\"{key}\" {{ \"title\" {} \"legacy_set\" \"1\" }}\n",
                    quote(title)
                ),
            );
        } else {
            return Err("不支持此操作".into());
        }
        Self::parse(text)
    }
}
#[test]
fn independent() {
    let p = Profile::parse(include_str!("../examples/demo.vdf").into())
        .unwrap()
        .manage_set(0, 1, "副本")
        .unwrap();
    let p = p
        .replace(2, 0, "key_press W")
        .unwrap()
        .manage_set(2, 0, "新名字")
        .unwrap();
    assert_ne!(p.sets[0].rows[0].output, p.sets[2].rows[0].output);
    assert_eq!(p.sets[2].title, "新名字");
    let p = p.set_cursor(0, 3).unwrap();
    assert_eq!(p.cursor(), [3, 0]);
    let reduced = p.manage_set(2, 2, "").unwrap();
    assert_eq!(reduced.cursor(), [0, 0]);
    assert_eq!(reduced.sets.len(), 2);
    assert!(reduced.held_switch(0, "上方键").is_some());
}

#[test]
fn delete_middle_set_keeps_sparse_ids_shared_groups_and_other_layer() {
    let source = r#"controller_mappings {
        actions { Default { title "默认" } Bag { title "背包" } Other { title "瞄准" } }
        action_layers { Zoom { title "放大" parent_set_name Other } }
        settings { action_set_trigger_cursor_show 5 action_set_trigger_cursor_hide 10 extra 5 }
        settings { action_set_trigger_cursor_hide 5 action_set_trigger_cursor_show 5 }
        group { id 7 inputs {
            button_y { activators {
                Start_Press { bindings {
                    binding "controller_action CHANGE_PRESET 5 1 1, 进背包, "
                    binding "key_press W, CHANGE_PRESET 5 0 0, "
                    binding "controller_action CHANGE_PRESET 10 0 0, , "
                    unknown "controller_action CHANGE_PRESET 5 0 0"
                } settings { mystery "保留原文" } }
                release { bindings {
                    binding "Controller_Action   change_preset   5, 返回背包, "
                    binding "controller_action CHANGE_PRESET 50 0 0, , "
                } }
            } }
        } }
        group { id 8 mode joystick_move }
        group { id 9 mode gyro_to_mouse }
        group { id 11 inputs { click { activators { Full_Press { bindings {
            binding "controller_action CHANGE_PRESET 5 0 0, 层内, "
            binding "key_press Q, 其他, "
        } } } } } }
        preset { id 0 name Default group_source_bindings { 7 "button_diamond active" } }
        preset { id 4 name Bag group_source_bindings { 7 "button_diamond active" 8 "joystick active" 9 "gyro active" } }
        preset { id 9 name Other group_source_bindings { } }
        preset { id 13 name Zoom parent_preset 9 group_source_bindings { 9 "gyro inactive" 11 "joystick active" } }
    }"#;
    let before = Profile::parse(source.to_owned()).unwrap();
    assert_eq!(before.cursor(), [2, 3]);
    let after = before.manage_set(1, 2, "").unwrap();
    assert_eq!(after.sets.len(), 2);
    assert_eq!(after.sets[1].id, "9");
    assert_eq!(after.sets[1].title, "瞄准");
    assert_eq!(after.cursor(), [0, 2]);
    assert_eq!(after.switch_target(0, "上方键", true), Some((1, 1)));
    assert_eq!(after.sets[0].rows[2].preset, Some(49));
    let root = vdf::read(&after.text).unwrap();
    assert!(root.get("actions").unwrap().get("Bag").is_none());
    assert_eq!(
        root.all("group").map(|g| g.text("id")).collect::<Vec<_>>(),
        ["7", "9", "11"]
    );
    assert_eq!(root.get("settings").unwrap().text("extra"), "5");
    assert_eq!(root.all("settings").last().unwrap().text(CURSOR[1]), "0");
    for removed in ["进背包", "返回背包", "层内"] {
        assert!(!after.text.contains(removed));
    }
    for kept in [
        r#"binding "key_press W, CHANGE_PRESET 5 0 0, ""#,
        r#"unknown "controller_action CHANGE_PRESET 5 0 0""#,
        r#"settings { mystery "保留原文" }"#,
        r#"binding "key_press Q, 其他, ""#,
        r#"parent_preset 9 group_source_bindings { 9 "gyro inactive" 11 "joystick active" }"#,
    ] {
        assert!(after.text.contains(kept), "missing {kept}");
    }
    let next = after.manage_set(0, 1, "新集").unwrap();
    assert_eq!(next.sets.last().unwrap().id, "14");
}

#[test]
fn deleting_set_protects_default_only_set_and_children() {
    let p = Profile::parse(
        "controller_mappings { preset { id 7 name Other } preset { id 0 name Default } }".into(),
    )
    .unwrap();
    assert!(p.manage_set(1, 2, "").is_err());
    let first = p.manage_set(0, 2, "").unwrap();
    assert_eq!(first.sets[0].id, "0");
    assert!(!first.text.contains("actions"));
    let single =
        Profile::parse("controller_mappings { preset { id 7 name Only } }".into()).unwrap();
    assert!(single.manage_set(0, 2, "").is_err());
    let sample = Profile::parse(include_str!("../examples/demo.vdf").into()).unwrap();
    let layered = sample.add_layer(1, "覆盖层").unwrap();
    assert!(
        layered
            .manage_set(1, 2, "")
            .err()
            .unwrap()
            .contains("操作集层")
    );
    let selected = Profile::parse_selected(layered.text.clone(), Some("2")).unwrap();
    assert!(selected.manage_set(2, 2, "").is_err());
    let duplicated = Profile::parse(
        "controller_mappings { preset { id 0 } preset { id 4 } preset { id 4 } }".into(),
    )
    .unwrap();
    assert!(duplicated.manage_set(1, 2, "").is_err());
}
const GYRO: [&str; 8] = [
    "",
    "gyro_to_mouse",
    "gyro_to_joystick",
    "gyro_to_camera_angles",
    "mouse_region",
    "gyro_to_joystick_deflection",
    "dpad",
    "2dscroll",
];
impl Profile {
    pub fn gyro(&self, idx: usize) -> i32 {
        let Ok(tree) = vdf::read(&self.text) else {
            return 0;
        };
        let Some(link) = tree
            .all("preset")
            .find(|p| p.text("id") == self.sets[idx].id)
            .and_then(|p| p.get("group_source_bindings"))
            .and_then(|l| {
                l.children
                    .iter()
                    .find(|c| c.value.as_deref() == Some("gyro active"))
            })
        else {
            return 0;
        };
        let mode = tree
            .all("group")
            .find(|g| g.text("id") == link.name)
            .map(|g| g.text("mode"))
            .unwrap_or("");
        GYRO.iter().position(|m| *m == mode).map_or(8, |i| i as i32)
    }
    pub fn select_gyro(&self, idx: usize, mode: usize) -> Result<Self, String> {
        let target = GYRO.get(mode).ok_or("特殊模式保留原值")?;
        let tree = vdf::read(&self.text)?;
        let links = tree
            .all("preset")
            .find(|p| p.text("id") == self.sets[idx].id)
            .and_then(|p| p.get("group_source_bindings"))
            .filter(|l| l.value.is_none())
            .ok_or("无输入组")?;
        let mut out = self.text.clone();
        let selected = links.children.iter().find(|l| {
            matches!(l.value.as_deref(), Some("gyro active" | "gyro inactive"))
                && tree
                    .all("group")
                    .any(|g| g.text("id") == l.name && g.text("mode") == *target)
        });
        if mode != 0 && selected.is_none() {
            let id = tree
                .all("group")
                .filter_map(|g| g.text("id").parse::<u32>().ok())
                .max()
                .unwrap_or(0)
                .checked_add(1)
                .ok_or("编号溢出")?;
            out.insert_str(tree.span.end-1,&format!("\n\"group\" {{ \"id\" \"{id}\" \"mode\" \"{target}\" \"inputs\" {{}} \"settings\" {{}} }}\n"));
            out.insert_str(links.span.end - 1, &format!(" \"{id}\" \"gyro active\" "));
        }
        for l in links.children.iter().rev() {
            if mode != 0 && selected.is_some_and(|s| s.name == l.name) {
                out.replace_range(l.span.clone(), "\"gyro active\"")
            } else if l.value.as_deref() == Some("gyro active") {
                out.replace_range(l.span.clone(), "\"gyro inactive\"")
            }
        }
        Self::parse(out)
    }
}
#[test]
fn gyro_reuse() {
    let mut p = Profile::parse(include_str!("../examples/demo.vdf").into()).unwrap();
    for i in [1, 2, 0, 1] {
        p = p.select_gyro(0, i).unwrap();
        assert_eq!(p.gyro(0), i as i32);
        assert_eq!(p.gyro(1), 0)
    }
    assert_eq!(vdf::read(&p.text).unwrap().all("group").count(), 4)
}

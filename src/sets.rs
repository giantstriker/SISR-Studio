use crate::{
    profile::Profile,
    vdf::{self, Entry, quote},
};
fn put_selected(
    text: &str,
    layer: Option<&str>,
    section: &Entry,
    key: &str,
    value: &str,
) -> Result<Profile, String> {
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
    Profile::parse_selected(out, layer)
}
fn put(text: &str, section: &Entry, key: &str, value: &str) -> Result<Profile, String> {
    put_selected(text, None, section, key, value)
}
const CURSOR: [&str; 2] = [
    "action_set_trigger_cursor_show",
    "action_set_trigger_cursor_hide",
];
// Steam EControllerPresetType: 32765 (0x7ffd) = PrevActionSet, 32767 (0x7fff) = None.
const CURSOR_PREVIOUS: &str = "32765";
const CURSOR_NONE_STEAM: &str = "32767";
// Steam stores CHANGE_PRESET destinations as preset.id + 1, whereas global
// cursor triggers (action_set_trigger_cursor_show / _hide) index 1-based into
// the "actions" block declaration order (followed by "action_layers").
fn preset_ref(value: &str) -> Option<u32> {
    value.trim().parse::<u32>().ok()?.checked_sub(1)
}
fn cursor_trigger_id(root: &Entry, base: &[crate::profile::Set], base_idx: usize) -> Option<u32> {
    let set = base.get(base_idx)?;
    let preset = root.all("preset").find(|p| p.text("id") == set.id)?;
    if let Some(actions) = root.get("actions").filter(|a| !a.children.is_empty()) {
        let name = preset.text("name");
        return actions
            .children
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case(name))
            .and_then(|ord| (ord as u32).checked_add(1));
    }
    set.id.parse::<u32>().ok()?.checked_add(1)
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

type SetEdit = (std::ops::Range<usize>, String);
fn remove_switches(node: &Entry, id: u32, edits: &mut Vec<SetEdit>) {
    if node.name.eq_ignore_ascii_case("bindings") {
        for b in node.all("binding") {
            if b.value.as_deref().is_some_and(|raw| switches_to(raw, id)) {
                edits.push((b.key_start..b.span.end, String::new()));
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
    pub fn base_set_count(&self) -> usize {
        self.sets
            .len()
            .saturating_sub(usize::from(self.layer.is_some()))
    }
    pub fn cursor(&self) -> [i32; 2] {
        let Ok(root) = vdf::read(&self.text) else {
            return [0, 0];
        };
        let base = &self.sets[..self.base_set_count()];
        CURSOR.map(|key| {
            let Some(raw) = root.get("settings").map(|s| s.text(key).trim()) else {
                return 0;
            };
            if raw.is_empty() || raw == "0" || raw == CURSOR_NONE_STEAM {
                return 0;
            }
            if raw == CURSOR_PREVIOUS {
                return 1;
            }
            raw.parse::<u32>()
                .ok()
                .and_then(|n| {
                    (0..base.len()).find(|&i| cursor_trigger_id(&root, base, i) == Some(n))
                })
                .map_or(0, |i| i as i32 + 2)
        })
    }
    pub fn set_cursor(&self, kind: usize, index: usize) -> Result<Self, String> {
        let key = CURSOR.get(kind).ok_or("光标状态错误")?;
        let root = vdf::read(&self.text)?;
        let value = if index == 0 {
            CURSOR_NONE_STEAM.to_owned()
        } else if index == 1 {
            CURSOR_PREVIOUS.to_owned()
        } else {
            let base = &self.sets[..self.base_set_count()];
            cursor_trigger_id(&root, base, index - 2)
                .ok_or("无效的操作集")?
                .to_string()
        };
        if let Some(s) = root.get("settings") {
            put_selected(&self.text, self.layer.as_deref(), s, key, &value)
        } else {
            let mut out = self.text.clone();
            out.insert_str(
                root.span.end - 1,
                &format!("\n\"settings\" {{ \"{key}\" \"{value}\" }}\n"),
            );
            Self::parse_selected(out, self.layer.as_deref())
        }
    }
    fn delete_set(&self, root: &Entry, preset: &Entry) -> Result<Self, String> {
        let key = preset.text("id");
        let id = key.parse::<u32>().map_err(|_| "操作集编号无效")?;
        if id == 0 {
            return Err("不能删除默认操作集".into());
        }
        if self.layer.as_deref() == Some(key) {
            return Err("此操作集有关联层，已保留原配置".into());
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
        let mut edits: Vec<SetEdit> = vec![(preset.key_start..preset.span.end, String::new())];
        let removed_from_actions = !name.is_empty()
            && !root.all("preset").any(|p| {
                p.key_start != preset.key_start && p.text("name").eq_ignore_ascii_case(name)
            });
        if removed_from_actions {
            for actions in root.all("actions") {
                for a in actions.all(name) {
                    edits.push((a.key_start..a.span.end, String::new()));
                }
            }
        }
        let base = &self.sets[..self.base_set_count()];
        let deleted_trig = base
            .iter()
            .position(|s| s.id == key)
            .and_then(|idx| cursor_trigger_id(root, base, idx));
        let actions_count = root.get("actions").map_or(0, |a| a.children.len() as u32);
        for settings in root.all("settings") {
            for field in CURSOR {
                for rule in settings.all(field) {
                    if let (Some(target), Some(val)) = (
                        deleted_trig,
                        rule.value
                            .as_deref()
                            .and_then(|v| v.trim().parse::<u32>().ok()),
                    ) {
                        if val == target {
                            edits.push((rule.span.clone(), quote(CURSOR_NONE_STEAM)));
                        } else if removed_from_actions
                            && actions_count > 0
                            && val > target
                            && val <= actions_count
                        {
                            edits.push((rule.span.clone(), quote(&(val - 1).to_string())));
                        }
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
                edits.push((group.key_start..group.span.end, String::new()));
            } else {
                remove_switches(group, id, &mut edits);
            }
        }
        edits.sort_by_key(|(range, _)| range.start);
        let mut text = self.text.clone();
        for (range, replacement) in edits.into_iter().rev() {
            text.replace_range(range, &replacement);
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
            let mut seed = String::new();
            for base_set in &self.sets[..self.base_set_count()] {
                if let Some(bp) = root.all("preset").find(|bp| bp.text("id") == base_set.id) {
                    let bname = bp.text("name");
                    if !bname.is_empty() {
                        let btitle = if bname.eq_ignore_ascii_case("Default") {
                            "Default"
                        } else {
                            base_set.title.as_str()
                        };
                        seed.push_str(&format!(
                            " {} {{ \"title\" {} \"legacy_set\" \"1\" }}",
                            quote(bname),
                            quote(btitle)
                        ));
                    }
                }
            }
            let mut s = self.text.clone();
            s.insert_str(root.span.end - 1, &format!("\n\"actions\" {{{seed} }}\n"));
            return Profile::parse_selected(s, self.layer.as_deref())?.manage_set(idx, op, title);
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
    let p = p.set_cursor(0, 4).unwrap().set_cursor(1, 1).unwrap();
    assert_eq!(p.cursor(), [4, 1]);
    let reduced = p.manage_set(2, 2, "").unwrap();
    assert_eq!(reduced.cursor(), [0, 1]);
    assert_eq!(reduced.sets.len(), 2);
    assert!(reduced.held_switch(0, "上方键").is_some());
}

#[test]
fn delete_middle_set_keeps_sparse_ids_shared_groups_and_other_layer() {
    let source = r#"controller_mappings {
        actions { Default { title "默认" } Bag { title "背包" } Other { title "瞄准" } }
        action_layers { Zoom { title "放大" parent_set_name Other } }
        settings { action_set_trigger_cursor_show 2 action_set_trigger_cursor_hide 3 extra 5 }
        settings { action_set_trigger_cursor_hide 2 action_set_trigger_cursor_show 2 }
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
    assert_eq!(before.cursor(), [3, 4]);
    let after = before.manage_set(1, 2, "").unwrap();
    assert_eq!(after.sets.len(), 2);
    assert_eq!(after.sets[1].id, "9");
    assert_eq!(after.sets[1].title, "瞄准");
    assert_eq!(after.cursor(), [0, 3]);
    assert_eq!(after.switch_target(0, "上方键", true), Some((1, 1)));
    assert_eq!(after.sets[0].rows[2].preset, Some(49));
    let root = vdf::read(&after.text).unwrap();
    assert!(root.get("actions").unwrap().get("Bag").is_none());
    assert_eq!(
        root.all("group").map(|g| g.text("id")).collect::<Vec<_>>(),
        ["7", "9", "11"]
    );
    assert_eq!(root.get("settings").unwrap().text("extra"), "5");
    assert_eq!(
        root.get("settings").unwrap().text(CURSOR[0]),
        CURSOR_NONE_STEAM
    );
    assert_eq!(root.get("settings").unwrap().text(CURSOR[1]), "2");
    assert_eq!(
        root.all("settings").last().unwrap().text(CURSOR[1]),
        CURSOR_NONE_STEAM
    );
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

#[test]
fn cursor_encoding_matches_steam_preset_types_sparse_ids_and_active_layers() {
    // Verify "0", absent, and Steam's "32767" (k_EControllerPresetType_None) all read as 0 ("无"),
    // while "32765" (k_EControllerPresetType_PreviousSet) reads/writes as 1 ("上一操作集").
    let none_zero = Profile::parse(
        r#"controller_mappings {
            settings { action_set_trigger_cursor_show "0" action_set_trigger_cursor_hide "32767" }
            preset { id 0 name Default }
        }"#
        .into(),
    )
    .unwrap();
    assert_eq!(none_zero.cursor(), [0, 0]);

    let prev = none_zero
        .set_cursor(0, 1)
        .unwrap()
        .set_cursor(1, 2)
        .unwrap();
    assert_eq!(prev.cursor(), [1, 2]);
    let root = vdf::read(&prev.text).unwrap();
    assert_eq!(root.get("settings").unwrap().text(CURSOR[0]), "32765");
    assert_eq!(root.get("settings").unwrap().text(CURSOR[1]), "1");

    let cleared = prev.set_cursor(0, 0).unwrap().set_cursor(1, 0).unwrap();
    assert_eq!(cleared.cursor(), [0, 0]);
    let root = vdf::read(&cleared.text).unwrap();
    assert_eq!(root.get("settings").unwrap().text(CURSOR[0]), "32767");
    assert_eq!(root.get("settings").unwrap().text(CURSOR[1]), "32767");

    // Sparse base preset IDs (0, 5, 6) interleaved with action layers (1..=4),
    // matching real Steam layouts such as 三角洲标准123_0 - 副本.vdf.
    let sparse_vdf = r#"controller_mappings {
        actions {
            Default { title "Default" legacy_set "1" }
            StudioSet5 { title "33" legacy_set "1" }
            StudioSet6 { title "44" legacy_set "1" }
        }
        action_layers {
            Preset_1000001 { title "HEAL" legacy_set "1" set_layer "1" parent_set_name "Default" }
            Preset_1000002 { title "SKILL" legacy_set "1" set_layer "1" parent_set_name "Default" }
            Preset_1000003 { title "gun2" legacy_set "1" set_layer "1" parent_set_name "Default" }
            Preset_1000004 { title "gun3" legacy_set "1" set_layer "1" parent_set_name "Default" }
        }
        preset { id "0" name "Default" group_source_bindings {} }
        preset { id "1" name "Preset_1000001" parent_preset "0" group_source_bindings {} }
        preset { id "2" name "Preset_1000002" parent_preset "0" group_source_bindings {} }
        preset { id "3" name "Preset_1000003" parent_preset "0" group_source_bindings {} }
        preset { id "4" name "Preset_1000004" parent_preset "0" group_source_bindings {} }
        preset { id "5" name "StudioSet5" group_source_bindings {} }
        preset { id "6" name "StudioSet6" group_source_bindings {} }
    }"#;
    let layered = Profile::parse_selected(sparse_vdf.into(), Some("1")).unwrap();
    assert_eq!(layered.sets.len(), 4);
    assert_eq!(layered.base_set_count(), 3);
    assert_eq!(layered.cursor(), [0, 0]);

    // Appended action layer (index 3 -> UI target 5) must be rejected as a cursor target.
    assert!(layered.set_cursor(0, 5).is_err());

    // Chaining set_cursor(0, ...)?.set_cursor(1, ...) while editing a layer must preserve self.layer
    // and map UI indices [2, 3, 4] -> 1-based "actions" ordinals ["1", "2", "3"] (matching Steam C++).
    for (ui_idx, expected_vdf) in [(2, "1"), (3, "2"), (4, "3")] {
        let updated = layered
            .set_cursor(0, 1)
            .unwrap()
            .set_cursor(1, ui_idx)
            .unwrap();
        assert_eq!(updated.layer.as_deref(), Some("1"));
        assert_eq!(updated.sets.len(), 4);
        assert_eq!(updated.base_set_count(), 3);
        assert_eq!(updated.cursor(), [1, ui_idx as i32]);
        let parsed = vdf::read(&updated.text).unwrap();
        assert_eq!(parsed.get("settings").unwrap().text(CURSOR[0]), "32765");
        assert_eq!(
            parsed.get("settings").unwrap().text(CURSOR[1]),
            expected_vdf
        );
    }

    // Ordinals 4..=7 belong to "action_layers" (Preset_1000001..4) and must never match base sets.
    for layer_ord in ["4", "5", "6", "7"] {
        let layer_ref_vdf = sparse_vdf.replace(
            "controller_mappings {",
            &format!(
                r#"controller_mappings {{ settings {{ action_set_trigger_cursor_show "{layer_ord}" }}"#
            ),
        );
        let layer_ref = Profile::parse_selected(layer_ref_vdf, Some("1")).unwrap();
        assert_eq!(layer_ref.cursor(), [0, 0]);
    }

    // Adding a set to a template without an "actions" block seeds "Default" first so ordinals 1 and 2 both work.
    let seeded = none_zero
        .manage_set(0, 1, "狙击")
        .unwrap()
        .set_cursor(0, 2)
        .unwrap()
        .set_cursor(1, 3)
        .unwrap();
    assert_eq!(seeded.cursor(), [2, 3]);
    let seeded_root = vdf::read(&seeded.text).unwrap();
    assert_eq!(seeded_root.get("settings").unwrap().text(CURSOR[0]), "1");
    assert_eq!(seeded_root.get("settings").unwrap().text(CURSOR[1]), "2");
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
        // Multiple saved groups can use the same gyro mode. Reselecting
        // the current mode must keep its activation mask and behavior.
        let selected = links.children.iter().filter(|l| {
            matches!(l.value.as_deref(), Some("gyro active" | "gyro inactive"))
                && tree
                    .all("group")
                    .any(|g| g.text("id") == l.name && g.text("mode") == *target)
        }).min_by_key(|l| l.value.as_deref() != Some("gyro active"));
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
        if mode != 0
            && crate::motion_ms::owns_steam_mapping()
            && let Ok((converted, true)) = crate::motion_ms::enforce_vdf_lossless_base(&out)
        {
            out = converted;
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

#[test]
fn gyro_direction_flags_roundtrip() {
    let mut p = Profile::parse(include_str!("../examples/demo.vdf").into())
        .unwrap()
        .select_gyro(0, 6)
        .unwrap();
    for source in ["陀螺仪上", "陀螺仪下", "陀螺仪左", "陀螺仪右"] {
        p = p.add(0, source, 0, "key_press J").unwrap();
        let row = p.sets[0]
            .rows
            .iter()
            .position(|r| r.source == source)
            .unwrap();
        for key in [
            "cycle",
            "toggle",
            "interruptable",
            crate::advanced::INVERT_INPUT,
        ] {
            let initial = p.command_flag(0, row, key);
            p = p
                .write_setting(0, row, "", key, if initial { "0" } else { "1" })
                .unwrap();
            assert_ne!(p.command_flag(0, row, key), initial);
        }
    }
    assert_eq!(
        p.select_gyro(0, 1).unwrap().select_gyro(0, 6).unwrap().sets[0]
            .rows
            .iter()
            .filter(|r| r.source.starts_with("陀螺仪"))
            .count(),
        4
    );
}

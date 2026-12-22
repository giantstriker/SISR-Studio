use crate::{
    edit::TRIGGERS,
    profile::Profile,
    vdf::{Entry, quote, read},
};
use std::ops::Range;
type Change = (Range<usize>, String);
fn change(p: &Profile, mut edits: Vec<Change>) -> Result<Profile, String> {
    let mut text = p.text.clone();
    edits.sort_by_key(|e| e.0.start);
    let mut end = text.len();
    for (range, value) in edits.into_iter().rev() {
        if range.end > end || range.start > range.end {
            return Err("配置区域重叠".into());
        }
        end = range.start;
        text.replace_range(range, &value);
    }
    Profile::parse_selected(text, p.layer.as_deref())
}
fn append(e: &Entry, s: String) -> Change {
    let pos = e.span.end - 1;
    (pos..pos, format!("\n{s}\n"))
}
fn set(e: &Entry, k: &str, v: &str) -> Change {
    if let Some(o) = e.get(k) {
        (o.span.clone(), quote(v))
    } else {
        append(e, format!("{} {}", quote(k), quote(v)))
    }
}
fn src(n: &str) -> &str {
    if let Some(source) = crate::stick::source(n) {
        return source;
    }
    match n {
        "下方键" | "上方键" | "左方键" | "右方键" => "button_diamond",
        "菜单" | "返回" | "左肩键" | "右肩键" | "左背键" | "右背键" => "switch",
        "左扳机" => "left_trigger",
        "右扳机" => "right_trigger",
        "左摇杆按下" => "joystick",
        "右摇杆按下" => "right_joystick",
        "触控板" | "右触控板触摸" => "right_trackpad",
        "左触控板" | "左触控板触摸" => "left_trackpad",
        "陀螺仪" => "gyro",
        n if n.contains("方向") => "dpad",
        _ => n.split_whitespace().next().unwrap_or(n),
    }
}
pub const MODES: [(&str, &str); 14] = [
    ("absolute_mouse", "绝对鼠标"),
    ("disabled", "禁用"),
    ("dpad", "方向键"),
    ("flickstick", "Flick Stick"),
    ("four_buttons", "四按键"),
    ("gyro_to_mouse", "陀螺仪转鼠标"),
    ("joystick_camera", "摇杆视角"),
    ("joystick_mouse", "摇杆鼠标"),
    ("joystick_move", "摇杆移动"),
    ("mouse_joystick", "鼠标摇杆"),
    ("scrollwheel", "滚轮"),
    ("single_button", "单按键"),
    ("switches", "开关"),
    ("trigger", "扳机"),
];
pub fn bounds(key: &str) -> (i32, i32, i32) {
    match key {
        "repeat_rate" => (20, 500, 90),
        "long_press_time" => (100, 3000, 325),
        "double_tap_time" => (100, 1000, 325),
        "haptic_intensity" => (0, 3, 1),
        _ => (0, 1000, 0),
    }
}
fn alias(k: &str) -> &str {
    match k {
        "hold_repeats" => "hold_repeat",
        "delay_start" => "start_delay",
        "delay_end" => "end_delay",
        _ => k,
    }
}
pub fn controls(group: &str) -> &'static [(&'static str, &'static str, i32, i32)] {
    match src(group) {
        "button_diamond" | "switch" | "left_trackpad" | "right_trackpad" => {
            &[("触觉反馈强度", "haptic_intensity", 1, 3)]
        }
        "left_trigger" | "right_trigger" => &[
            ("模拟输出", "output_trigger", 0, 2),
            ("轻按 / 快速扳机样式", "adaptive_threshold", 0, 5),
            ("腰射延迟窗口", "hip_fire_timeout", 100, 500),
            ("行程起点 (死区)", "deadzone_inner_radius", 0, 32767),
            ("行程终点 (满按)", "deadzone_outer_radius", 32767, 32767),
            ("响应曲线", "curve_exponent", 0, 4),
            ("触觉反馈强度", "haptic_intensity", 1, 3),
        ],
        "dpad" => &[
            ("方向布局", "layout", 0, 4),
            ("需要按下触发", "requires_click", 0, 1),
            ("内圈死区", "deadzone_inner_radius", 6553, 32767),
            ("斜向重叠区域", "overlap_region", 16384, 32767),
            ("外环绑定半径", "edge_binding_radius", 24995, 32767),
            ("触觉反馈强度", "haptic_intensity", 1, 3),
        ],
        "gyro" => &[
            ("启用按键", "gyro_button", 0, 32),
            ("按键行为", "gyro_button_invert", 0, 1),
            ("转向轴", "gyro_axis", 0, 2),
            ("灵敏度", "sensitivity", 100, 1000),
            ("垂直灵敏度", "sensitivity_vert_scale", 100, 200),
            ("水平反转", "invert_x", 0, 1),
            ("垂直反转", "invert_y", 0, 1),
            ("平滑", "mouse_smoothing", 20, 100),
            ("最小移动阈值", "minimum_movement_threshold", 0, 100),
        ],
        _ => &[
            ("输出摇杆", "output_joystick", 0, 2),
            ("死区形状", "deadzone_shape", 0, 2),
            ("内圈死区", "deadzone_inner_radius", 6553, 32767),
            ("外圈死区", "deadzone_outer_radius", 32767, 32767),
            ("响应曲线", "curve_exponent", 0, 5),
            ("自定义曲线指数", "custom_curve_exponent", 100, 500),
            ("反死区补偿", "anti_deadzone", 0, 32767),
            ("外环绑定半径", "edge_binding_radius", 24995, 32767),
            ("反死区缓冲", "anti_deadzone_buffer", 0, 32767),
            ("反转外环绑定", "edge_binding_invert", 0, 1),
            ("水平缩放", "sensitivity_horiz_scale", 100, 200),
            ("垂直缩放", "sensitivity_vert_scale", 100, 200),
            ("水平反转", "invert_x", 0, 1),
            ("垂直反转", "invert_y", 0, 1),
            ("触觉反馈强度", "haptic_intensity", 1, 3),
        ],
    }
}
fn menu(g: &Entry) -> bool {
    matches!(g.text("mode"), "radial_menu" | "touch_menu" | "hotbar_menu")
}
fn next(root: &Entry, kind: &str) -> Result<u32, String> {
    root.all(kind)
        .filter_map(|e| e.text("id").parse::<u32>().ok())
        .max()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or("编号不足".into())
}
fn owner(e: &Entry, at: usize) -> Option<&Entry> {
    if !e.span.contains(&at) {
        return None;
    }
    if e.get("bindings").is_some_and(|l| l.span.contains(&at)) {
        return Some(e);
    }
    e.children.iter().find_map(|c| owner(c, at))
}
impl Profile {
    // Steam's own WASD templates use a dpad group on the joystick source.
    // Inspecting the stick alone never commits a mode change.
    pub(crate) fn editable_group(&self, i: usize, name: &str) -> Result<Option<Self>, String> {
        let direction = crate::stick::index(name).is_some();
        let mut source = src(name);
        let default_mode = match source {
            "joystick" | "right_joystick" if direction => "dpad",
            "joystick" | "right_joystick" => "joystick_move",
            "switch" => "switches",
            "button_diamond" => "four_buttons",
            "left_trigger" | "right_trigger" => "trigger",
            "left_trackpad" | "right_trackpad" => "single_button",
            "dpad" => "dpad",
            _ => return Ok(None),
        };
        let root = read(&self.text)?;
        let preset_id = &self.sets.get(i).ok_or("无效操作集")?.id;
        let preset = root
            .all("preset")
            .find(|p| p.text("id") == preset_id)
            .ok_or("找不到操作集")?;
        let Some(links) = preset.get("group_source_bindings") else {
            let next = change(
                self,
                vec![append(preset, "\"group_source_bindings\" { }".into())],
            )?;
            return next.editable_group(i, name);
        };
        if links.value.is_some() {
            return Err("无效的输入组列表".into());
        }
        if source == "right_trackpad"
            && links
                .children
                .iter()
                .any(|l| l.value.as_deref() == Some("center_trackpad active"))
            && !links
                .children
                .iter()
                .any(|l| l.value.as_deref() == Some("right_trackpad active"))
        {
            source = "center_trackpad";
        }
        let mut active = links.children.iter().filter(|l| {
            let mut fields = l.value.as_deref().unwrap_or("").split_whitespace();
            fields.next() == Some(source) && fields.next() == Some("active")
        });
        let new_id = || next(&root, "group").map(|v| v.to_string());
        let mut changes = vec![];
        let mut cloned = None;
        if let Some(link) = active.next() {
            if active.next().is_some() {
                return Err("同一输入存在多个活动组，无法选定目标".into());
            }
            let group = root
                .all("group")
                .find(|g| g.text("id") == link.name)
                .ok_or("输入源指向不存在的组")?;
            let shared = root
                .all("preset")
                .filter(|a| {
                    a.get("group_source_bindings")
                        .is_some_and(|l| l.get(&link.name).is_some())
                })
                .count()
                > 1;
            if !shared {
                if !direction || group.text("mode") == "dpad" {
                    return Ok(None);
                }
                changes.push(set(group, "mode", "dpad"));
            } else {
                let id = new_id()?;
                let mut data = self.text[group.span.clone()].to_owned();
                let mut edits = vec![set(group, "id", &id)];
                if direction {
                    edits.push(set(group, "mode", "dpad"));
                }
                edits.sort_by_key(|a| std::cmp::Reverse(a.0.start));
                for (range, value) in edits {
                    data.replace_range(
                        range.start - group.span.start..range.end - group.span.start,
                        &value,
                    )
                }
                changes.push((link.key_start..link.span.start, format!("{} ", quote(&id))));
                cloned = Some(data)
            }
        } else {
            let id = new_id()?;
            changes.push(append(links, format!("{} \"{source} active\"", quote(&id))));
            cloned = Some(format!(
                "{{ \"id\" {} \"mode\" \"{default_mode}\" \"inputs\" {{ }} }}",
                quote(&id)
            ));
        }
        if let Some(data) = cloned {
            changes.push(append(&root, format!("\"group\" {data}")))
        }
        change(self, changes).map(Some)
    }

    fn links<'a>(&self, root: &'a Entry, i: usize) -> Result<&'a Entry, String> {
        let id = &self.sets.get(i).ok_or("无效操作集")?.id;
        root.all("preset")
            .find(|p| p.text("id") == id)
            .and_then(|p| p.get("group_source_bindings"))
            .ok_or("没有输入组".into())
    }
    fn target<'a>(
        &self,
        root: &'a Entry,
        i: usize,
        row: usize,
        group: &str,
    ) -> Result<&'a Entry, String> {
        if group.is_empty() {
            let b = self.sets[i].rows.get(row).ok_or("请先选择指令")?;
            owner(root, b.span.start).ok_or("没有触发器".into())
        } else {
            let links = self.links(root, i)?;
            let id = &links
                .children
                .iter()
                .find(|l| {
                    l.value
                        .as_deref()
                        .is_some_and(|v| v.trim() == format!("{} active", src(group)))
                })
                .or_else(|| {
                    if src(group) == "right_trackpad" {
                        links
                            .children
                            .iter()
                            .find(|l| l.value.as_deref() == Some("center_trackpad active"))
                    } else {
                        None
                    }
                })
                .ok_or("当前布局未启用此输入组")?
                .name;
            root.all("group")
                .find(|g| g.text("id") == id)
                .ok_or("输入组不存在".into())
        }
    }
    pub fn describe_group(&self, i: usize, g: &str) -> Option<(String, String)> {
        let root = read(&self.text).ok()?;
        let e = self.target(&root, i, 0, g).ok()?;
        Some((e.text("id").into(), e.text("mode").into()))
    }
    pub fn read_setting(&self, i: usize, row: usize, g: &str, k: &str) -> Option<String> {
        let root = read(&self.text).ok()?;
        let props = self.target(&root, i, row, g).ok()?.get("settings")?;
        props.get(k).or_else(|| props.get(alias(k)))?.value.clone()
    }
    pub fn write_setting(
        &self,
        i: usize,
        row: usize,
        g: &str,
        k: &str,
        v: &str,
    ) -> Result<Self, String> {
        if k == "mode"
            && matches!(g, "左摇杆按下" | "右摇杆按下")
            && let Some(private) = self.editable_group(i, g)?
        {
            return private.write_setting(i, row, g, k, v);
        }
        let root = read(&self.text)?;
        let e = self.target(&root, i, row, g)?;
        let group = root
            .all("group")
            .find(|a| a.span.contains(&e.span.start))
            .ok_or("输入组不存在")?;
        if root
            .all("preset")
            .filter(|a| {
                a.get("group_source_bindings")
                    .is_some_and(|l| l.get(group.text("id")).is_some())
            })
            .count()
            > 1
        {
            return Err("此组被多个操作集共享".into());
        }
        if k == "mode" && !g.is_empty() {
            if !MODES.iter().any(|a| a.0 == v) {
                return Err("未知输入组行为".into());
            }
            return change(self, vec![set(e, k, v)]);
        }
        if g.is_empty()
            && matches!(
                k,
                "long_press_time"
                    | "double_tap_time"
                    | "repeat_rate"
                    | "delay_start"
                    | "delay_end"
                    | "haptic_intensity"
            )
        {
            let (lo, hi, _) = bounds(k);
            if !v.parse::<i32>().is_ok_and(|n| (lo..=hi).contains(&n)) {
                return Err(format!("可用范围为 {lo}–{hi}"));
            }
        }
        let edit = if let Some(o) = e.get("settings") {
            set(
                o,
                if o.get(k).is_none() && o.get(alias(k)).is_some() {
                    alias(k)
                } else {
                    k
                },
                v,
            )
        } else {
            append(e, format!("\"settings\" {{ {} {} }}", quote(k), quote(v)))
        };
        change(self, vec![edit])
    }
    pub fn command_label(&self, i: usize, row: usize) -> (String, String) {
        let Some(b) = self.sets.get(i).and_then(|s| s.rows.get(row)) else {
            return Default::default();
        };
        let Ok(root) = read(&self.text) else {
            return Default::default();
        };
        let Ok(act) = self.target(&root, i, row, "") else {
            return Default::default();
        };
        let Some(raw) = act
            .get("bindings")
            .and_then(|l| l.all("binding").find(|item| item.span == b.span))
            .and_then(|x| x.value.as_deref())
        else {
            return Default::default();
        };
        let mut fields = raw.split(',');
        (
            fields.next().unwrap_or("").trim().into(),
            fields.next().unwrap_or("").trim().into(),
        )
    }
    pub fn update_cmd(&self, i: usize, row: usize, k: &str, v: &str) -> Result<Self, String> {
        self.replace(i, row, "key_press A")?;
        let root = read(&self.text)?;
        let act = self.target(&root, i, row, "")?;
        let b = &self.sets[i].rows[row];
        let edit = if k == "changeact" {
            let t = TRIGGERS
                .get(v.parse::<usize>().map_err(|_| "触发器错误")?)
                .ok_or("触发器错误")?;
            (act.key_start..act.span.start, format!("{} ", quote(t)))
        } else {
            let raw = act
                .get("bindings")
                .and_then(|l| l.all("binding").find(|item| item.span == b.span))
                .and_then(|x| x.value.as_deref())
                .ok_or("未找到绑定")?;
            if v.contains(',') {
                return Err("显示名不能包含英文逗号".into());
            }
            let mut fields = raw.splitn(3, ',');
            (
                b.span.clone(),
                quote(&format!(
                    "{}, {},{}",
                    fields.next().unwrap_or(""),
                    v,
                    fields.nth(1).unwrap_or(" ")
                )),
            )
        };
        change(self, vec![edit])
    }
    pub fn clear_set(&self, i: usize) -> Result<Self, String> {
        let root = read(&self.text)?;
        let links = self.links(&root, i)?;
        let mut edits = vec![];
        for g in root
            .all("group")
            .filter(|g| links.get(g.text("id")).is_some() && !menu(g))
        {
            if root
                .all("preset")
                .filter(|a| {
                    a.get("group_source_bindings")
                        .is_some_and(|l| l.get(g.text("id")).is_some())
                })
                .count()
                > 1
            {
                return Err("无法清空共享输入组，请先复制操作集".into());
            }
            if let Some(inputs) = g.get("inputs") {
                for button in &inputs.children {
                    if let Some(list) = button.get("activators") {
                        edits.push((list.span.clone(), "{ }".into()));
                    }
                }
            }
        }
        change(self, edits)
    }
    pub fn copy_into(&self, i: usize, j: usize) -> Result<Self, String> {
        if i == j {
            return Err("请另选操作集".into());
        }
        let root = read(&self.text)?;
        let mut n = next(&root, "group")?;
        let mut s = String::new();
        let mut links = String::from("{");
        for l in &self.links(&root, j)?.children {
            let g = root
                .all("group")
                .find(|g| g.text("id") == l.name)
                .ok_or("输入组不存在")?;
            let id = g.get("id").ok_or("无效输入组")?;
            s.push_str(&format!(
                "\n\"group\" {}{}{}",
                &self.text[g.span.start..id.span.start],
                quote(&n.to_string()),
                &self.text[id.span.end..g.span.end]
            ));
            links.push_str(&format!(
                " \"{n}\" {} ",
                quote(l.value.as_deref().ok_or("无效绑定")?)
            ));
            n = n.checked_add(1).ok_or("编号溢出")?;
        }
        links.push('}');
        change(
            self,
            vec![
                (self.links(&root, i)?.span.clone(), links),
                append(&root, s),
            ],
        )
    }
    pub fn unpair(&self, i: usize, key: &str) -> Result<Self, String> {
        let (row, target, back) = self.held_switch(i, key).ok_or("当前按键没有成对切换")?;
        self.clear_row(i, row)?.clear_row(target, back)
    }
    pub fn layers(&self, id: &str) -> Vec<(String, String)> {
        let Ok(root) = read(&self.text) else {
            return vec![];
        };
        root.all("preset")
            .filter(|p| p.text("parent_preset") == id || p.text("parent_preset_id") == id)
            .map(|p| {
                (
                    p.text("id").into(),
                    root.get("action_layers")
                        .and_then(|s| s.get(p.text("name")))
                        .map(|s| s.text("title"))
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| p.text("name"))
                        .to_owned(),
                )
            })
            .collect()
    }
    pub fn add_layer(&self, i: usize, name: &str) -> Result<Self, String> {
        let root = read(&self.text)?;
        let id = next(&root, "preset")?;
        let parent = &self.sets[i].id;
        let parent_name = root
            .all("preset")
            .find(|e| e.text("id") == parent)
            .ok_or("找不到原操作集")?
            .text("name");
        let key = format!("Preset_{}", 1_000_000u64 + id as u64);
        if root.all("preset").any(|p| p.text("name") == key) {
            return Err("操作集层编号已使用".into());
        }
        let meta = format!(
            "\"{key}\" {{ \"title\" {} \"legacy_set\" \"1\" \"set_layer\" \"1\" \"parent_set_name\" {} }}",
            quote(name),
            quote(parent_name)
        );
        let layer = if let Some(m) = root.get("action_layers") {
            append(m, meta)
        } else {
            append(&root, format!("\"action_layers\" {{ {meta} }}"))
        };
        let mut gid = next(&root, "group")?;
        let mut groups = String::new();
        let mut bindings = String::new();
        for l in &self.links(&root, i)?.children {
            let g = root
                .all("group")
                .find(|g| g.text("id") == l.name)
                .ok_or("缺失输入组")?;
            let mut buf = self.text[g.span.clone()].to_owned();
            let mut diff = vec![set(g, "id", &gid.to_string())];
            if let Some(settings) = g.get("settings") {
                diff.push(set(settings, "layer", "1"))
            } else {
                diff.push(append(g, "\"settings\" { \"layer\" \"1\" }".to_owned()))
            }
            diff.sort_by_key(|e| e.0.start);
            for (span, value) in diff.into_iter().rev() {
                buf.replace_range(span.start - g.span.start..span.end - g.span.start, &value)
            }
            groups.push_str(&format!("\"group\" {buf}\n"));
            bindings.push_str(&format!(
                " \"{gid}\" {} ",
                quote(l.value.as_deref().ok_or("分组错误")?)
            ));
            gid = gid.checked_add(1).ok_or("编号溢出")?;
        }
        let preset = format!(
            "{groups}\"preset\" {{ \"id\" \"{id}\" \"name\" \"{key}\" \"layer\" \"1\" \"parent_preset\" \"{parent}\" \"group_source_bindings\" {{ {bindings} }} }}"
        );
        change(self, vec![append(&root, preset), layer])
    }
    pub fn menus(&self) -> Vec<(String, Vec<String>)> {
        let Ok(root) = read(&self.text) else {
            return vec![];
        };
        root.all("group")
            .filter(|g| menu(g))
            .map(|g| {
                let name = g
                    .get("settings")
                    .map(|s| s.text("virtual_menu_name"))
                    .filter(|s| !s.is_empty())
                    .unwrap_or("虚拟菜单");
                let items = g
                    .get("inputs")
                    .into_iter()
                    .flat_map(|e| e.children.iter())
                    .filter(|e| e.name.starts_with("touch_menu_button_"))
                    .enumerate()
                    .map(|(i, e)| {
                        let b = e
                            .get("activators")
                            .and_then(|a| a.children.first())
                            .and_then(|a| a.get("bindings"))
                            .map(|l| l.text("binding"))
                            .unwrap_or("")
                            .split(',')
                            .next()
                            .unwrap_or("");
                        format!("{}    {}", i + 1, if b.is_empty() { "添加指令" } else { b })
                    })
                    .collect();
                (name.to_string(), items)
            })
            .collect()
    }
    pub fn virtual_edit(
        &self,
        set_idx: usize,
        idx: usize,
        j: usize,
        action: &str,
        arg: &str,
    ) -> Result<Self, String> {
        let root = read(&self.text)?;
        if action == "newmenu" {
            let kind = ["radial_menu", "touch_menu", "hotbar_menu"][idx];
            let mode = [1, 0, 2][idx];
            let id = next(&root, "group")?;
            let buttons = (0..4)
                .map(|i| format!("\"touch_menu_button_{i}\" {{ \"activators\" {{}} }} "))
                .collect::<String>();
            let raw = format!(
                "\"group\" {{ \"id\" \"{id}\" \"mode\" \"{kind}\" \"inputs\" {{ {buttons} }} \"settings\" {{ \"virtual_mode\" \"{mode}\" \"virtual_menu_name\" {} \"touch_menu_button_count\" \"4\" \"touch_menu_opacity\" \"85\" \"touch_menu_scale\" \"55\" }} }}",
                quote(arg)
            );
            return change(self, vec![append(&root, raw)]);
        }
        let g = root
            .all("group")
            .filter(|g| menu(g))
            .nth(idx)
            .ok_or("请选择虚拟菜单")?;
        let id = g.text("id");
        let settings = g.get("settings").ok_or("缺少菜单信息")?;
        let inputs = g.get("inputs").ok_or("菜单输入组不存在")?;
        let slots = inputs
            .children
            .iter()
            .filter(|e| e.name.starts_with("touch_menu_button_"))
            .collect::<Vec<_>>();
        let n = slots.len();
        let mut edits = vec![];
        match action {
            "vmrename" => edits.push(set(settings, "virtual_menu_name", arg)),
            "vmdel" => {
                edits.push((g.key_start..g.span.end, "".into()));
                for p in root.all("preset") {
                    if let Some(l) = p.get("group_source_bindings").and_then(|l| l.get(id)) {
                        edits.push((l.key_start..l.span.end, "".into()))
                    }
                }
            }
            "vmto" => {
                let links = self.links(&root, set_idx)?;
                for l in &links.children {
                    if l.name != id && l.value.as_deref() == Some(&format!("{arg} active")) {
                        edits.push((l.span.clone(), quote(&format!("{arg} inactive"))));
                    }
                }
                edits.push(set(links, id, &format!("{arg} active")))
            }
            "vmadd" => {
                edits.push(append(
                    inputs,
                    format!("\"touch_menu_button_{n}\" {{ \"activators\" {{ }} }}"),
                ));
                edits.push(set(
                    settings,
                    "touch_menu_button_count",
                    &(n + 1).to_string(),
                ))
            }
            _ => {
                let a = slots.get(j).ok_or("请选择菜单按钮")?;
                match action {
                    "vmremove" => {
                        edits.push((a.key_start..a.span.end, "".into()));
                        for (k, b) in slots.iter().enumerate().skip(j + 1) {
                            edits.push((
                                b.key_start..b.span.start,
                                format!("\"touch_menu_button_{}\" ", k - 1),
                            ))
                        }
                        edits.push(set(
                            settings,
                            "touch_menu_button_count",
                            &(n - 1).to_string(),
                        ))
                    }
                    "vmup" | "vmdown" => {
                        let k = if action == "vmup" {
                            j.saturating_sub(1)
                        } else {
                            (j + 1).min(n - 1)
                        };
                        if j != k {
                            let b = slots[k];
                            edits.extend([
                                (a.span.clone(), self.text[b.span.clone()].into()),
                                (b.span.clone(), self.text[a.span.clone()].into()),
                            ])
                        }
                    }

                    "vmpick" => {
                        let val = format!("{arg}, , ");
                        if let Some(b) = a
                            .get("activators")
                            .and_then(|x| x.get("Full_Press"))
                            .and_then(|x| x.get("bindings"))
                            .and_then(|x| x.get("binding"))
                        {
                            edits.push((b.span.clone(), quote(&val)));
                        } else {
                            let act = format!(
                                "\"Full_Press\" {{ \"bindings\" {{ \"binding\" {} }} }}",
                                quote(&val)
                            );
                            edits.push(if let Some(acts) = a.get("activators") {
                                append(acts, act)
                            } else {
                                append(a, format!("\"activators\" {{ {act} }}"))
                            })
                        }
                    }
                    _ => return Err("未知菜单操作".into()),
                }
            }
        }
        change(self, edits)
    }
}

#[cfg(test)]
mod test {
    use super::*;
    fn sample() -> Profile {
        Profile::parse(include_str!("../examples/demo.vdf").into()).unwrap()
    }
    #[test]
    fn independent_copy_and_clear() {
        let p = sample().manage_set(0, 1, "test").unwrap();
        let c = p.clear_set(2).unwrap();
        assert_eq!(c.sets[0].rows.len(), p.sets[0].rows.len());
        assert_eq!(c.sets[2].rows.len(), 0);
        let cp = c.copy_into(2, 0).unwrap();
        let q = cp.replace(2, 0, "key_press Z").unwrap();
        assert_eq!(q.sets[0].rows[0].output, p.sets[0].rows[0].output);
        assert_ne!(q.sets[0].rows[0].output, q.sets[2].rows[0].output)
    }
    #[test]
    fn menu_item_roundtrip() {
        let mut p = sample();
        for (cmd, arg) in [
            ("newmenu", "测试"),
            ("vmpick", "key_press Z"),
            ("vmdown", ""),
            ("vmadd", ""),
            ("vmrename", "更新"),
            ("vmto", "joystick"),
        ] {
            p = p.virtual_edit(0, 0, 0, cmd, arg).unwrap();
        }
        let m = p.menus();
        assert_eq!(m[0].0, "更新");
        assert_eq!(m[0].1.len(), 5);
        assert!(m[0].1[1].contains("key_press Z"));
        assert_eq!(
            p.virtual_edit(0, 0, 0, "vmdel", "").unwrap().menus().len(),
            0
        )
    }
    #[test]
    fn settings_and_pair() {
        let p = sample()
            .write_setting(0, 0, "", "toggle", "1")
            .unwrap()
            .update_cmd(0, 0, "renamecmd", "显示")
            .unwrap();
        assert!(p.sets[0].rows[0].output.contains("显示"));
        let q = p.pair(0, 1, "下方键").unwrap().unpair(0, "下方键").unwrap();
        assert_eq!(q.sets[0].rows.len(), p.sets[0].rows.len());
        assert_eq!(q.read_setting(0, 0, "", "toggle").as_deref(), Some("1"));
        assert_eq!(q.set_cursor(0, 2).unwrap().cursor()[0], 2)
    }
}

#[test]
fn layer_edits_are_independent() {
    let p = Profile::parse(include_str!("../examples/demo.vdf").into())
        .unwrap()
        .add_layer(0, "测试层")
        .unwrap();
    let id = p.layers(&p.sets[0].id)[0].0.clone();
    let idx = p.sets.len();
    let q = Profile::parse_selected(p.text, Some(&id)).unwrap();
    assert_eq!(q.sets[idx].title, "测试层");
    let q = q.replace(idx, 0, "key_press Z").unwrap();
    let q = Profile::parse_selected(q.text, Some(&id)).unwrap();
    assert_ne!(q.sets[0].rows[0].output, q.sets[idx].rows[0].output)
}

#[test]
fn layer_direction_round_trip() {
    let base = Profile::parse(include_str!("../examples/demo.vdf").into())
        .unwrap()
        .add_layer(0, "方向层")
        .unwrap();
    let id = base.layers(&base.sets[0].id)[0].0.clone();
    let idx = base.sets.len();
    let mut doc = Profile::parse_selected(base.text, Some(&id)).unwrap();
    for name in crate::stick::DIRECTIONS {
        doc = doc.add(idx, name, 0, "key_press W").unwrap();
        assert_eq!(doc.layer.as_ref(), Some(&id));
        assert!(doc.sets[idx].rows.iter().any(|r| r.source == name));
        assert!(!doc.sets[0].rows.iter().any(|r| r.source == name));
    }
}
#[test]
fn parameter_ranges_and_mode() {
    let p = Profile::parse(include_str!("../examples/demo.vdf").into()).unwrap();
    let q = p.write_setting(0, 0, "下方键", "mode", "dpad").unwrap();
    assert_eq!(q.text, p.text.replacen("four_buttons", "dpad", 1));
    let t = p
        .write_setting(0, 0, "", "long_press_time", "3000")
        .unwrap()
        .write_setting(0, 0, "", "haptic_intensity", "3")
        .unwrap();
    assert!(
        t.write_setting(0, 0, "", "double_tap_time", "1001")
            .is_err()
    );
    assert_eq!(
        t.read_setting(0, 0, "", "long_press_time").as_deref(),
        Some("3000")
    );
    let t = t
        .write_setting(0, 0, "", "start_delay", "10")
        .unwrap()
        .write_setting(0, 0, "", "delay_start", "20")
        .unwrap();
    assert!(!t.text.contains("delay_start"));
    assert_eq!(
        t.read_setting(0, 0, "", "delay_start").as_deref(),
        Some("20")
    );
}

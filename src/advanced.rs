use crate::{
    edit::TRIGGERS,
    profile::Profile,
    vdf::{Entry, quote, read},
};
use std::ops::Range;
mod quick;
pub use quick::quick_modes;
pub(crate) const GYRO_MASK: &str = "gyro_ratchet_button_mask";
pub(crate) const INVERT_INPUT: &str = "activator_invert_input";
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
        "菜单" | "返回" | "左肩键" | "右肩键" | "左背键" | "右背键" | "截屏键" => "switch",
        "左扳机" => "left_trigger",
        "右扳机" => "right_trigger",
        n if n.starts_with("左摇杆") => "joystick",
        n if n.starts_with("右摇杆") => "right_joystick",
        "触控板" => "right_trackpad",
        n if n.starts_with("右触控板") => "right_trackpad",
        n if n.starts_with("左触控板") => "left_trackpad",
        n if n.starts_with("中触控板") => "center_trackpad",
        n if n.starts_with("陀螺仪") => "gyro",
        n if n.contains("方向") => "dpad",
        _ => n.split_whitespace().next().unwrap_or(n),
    }
}
pub const MODES: [(&str, &str); 16] = [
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
    ("mouse_region", "鼠标区域"),
    ("2dscroll", "方向性滑动"),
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
        "button_diamond" | "switch" | "left_trackpad" | "right_trackpad" | "center_trackpad" => {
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
        "gyro" if crate::motion_ms::enabled() => &[
            ("启动键", GYRO_MASK, 0, 0),
            ("按键行为", "gyro_button_invert", 0, 2),
            ("陀螺仪角度灵敏度", "gyro_natural_sensitivity", 250, 3000),
        ],
        "gyro" => &[
            ("启动键", GYRO_MASK, 0, 0),
            ("按键行为", "gyro_button_invert", 0, 2),
            (
                "3 自由度运动转 2D 方式",
                "gyro_to_2d_conversion_style",
                0,
                6,
            ),
            ("陀螺仪角度灵敏度", "gyro_natural_sensitivity", 250, 3000),
            (
                "垂直/水平输出混合器",
                "gyro_vertical_horizontal_ratio",
                400,
                800,
            ),
            ("水平反转", "invert_x", 0, 1),
            ("垂直反转", "invert_y", 0, 1),
            ("陀螺仪速度死区", "gyro_speed_deadzone", 36, 100),
            ("移动临界值", "mouse_move_threshold", 0, 40),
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
    matches!(
        g.text("mode"),
        "radial_menu" | "touch_menu" | "hotbar" | "hotbar_menu"
    )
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
        let source = src(name);
        let forced_mode = quick::required_mode(name);
        let default_mode = match source {
            "joystick" | "right_joystick" => "joystick_move",
            "switch" => "switches",
            "button_diamond" => "four_buttons",
            "gyro" => "gyro_to_mouse",
            "left_trigger" | "right_trigger" => "trigger",
            "left_trackpad" | "right_trackpad" | "center_trackpad" => "single_button",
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
        let mut active = links
            .children
            .iter()
            .filter(|l| quick::bound(l, source, "active", false));
        let new_id = || next(&root, "group").map(|v| v.to_string());
        let mut changes = vec![];
        let data = if let Some(link) = active.next() {
            if active.next().is_some() {
                return Err("同一输入存在多个活动组，无法选定目标".into());
            }
            let group = root
                .all("group")
                .find(|g| g.text("id") == link.name)
                .ok_or("输入源指向不存在的组")?;
            let forced_mode = forced_mode.filter(|m| {
                !(*m == "dpad"
                    && source.ends_with("trackpad")
                    && matches!(group.text("mode"), "four_buttons" | "2dscroll"))
            });
            if let Some(mode) = forced_mode.filter(|m| *m != group.text("mode")) {
                let switched = self.activate_behavior(i, source, mode, false)?;
                return Ok(Some(
                    switched.editable_group(i, source)?.unwrap_or(switched),
                ));
            }
            let shared = root
                .all("preset")
                .filter(|a| {
                    a.get("group_source_bindings")
                        .is_some_and(|l| l.get(&link.name).is_some())
                })
                .count()
                > 1;
            if !shared {
                return Ok(None);
            }
            let id = new_id()?;
            let mut data = self.text[group.span.clone()].to_owned();
            let (range, value) = set(group, "id", &id);
            data.replace_range(
                range.start - group.span.start..range.end - group.span.start,
                &value,
            );
            changes.push((link.key_start..link.span.start, format!("{} ", quote(&id))));
            data
        } else {
            if !quick_modes(source).is_empty() {
                let mode = forced_mode.unwrap_or(default_mode);
                let switched = self.activate_behavior(i, source, mode, false)?;
                return Ok(Some(
                    switched.editable_group(i, source)?.unwrap_or(switched),
                ));
            }
            let id = new_id()?;
            let default_mode = forced_mode.unwrap_or(default_mode);
            changes.push(append(links, format!("{} \"{source} active\"", quote(&id))));
            format!(
                "{{ \"id\" {} \"mode\" \"{default_mode}\" \"inputs\" {{ }} }}",
                quote(&id)
            )
        };
        changes.push(append(&root, format!("\"group\" {data}")));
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
            let source = src(group);
            let id = &links
                .children
                .iter()
                .find(|l| quick::bound(l, source, "active", false))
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
    pub fn command_flag(&self, i: usize, row: usize, key: &str) -> bool {
        self.read_setting(i, row, "", key).is_some_and(|v| v == "1")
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
        if !g.is_empty()
            && (!quick_modes(g).is_empty()
                || (src(g) == "gyro" && self.describe_group(i, g).is_some()))
        {
            if k == "mode" && quick_modes(g).iter().any(|m| m.0 == v) {
                return self.set_quick_mode(i, g, v);
            }
            if let Some(private) = self.editable_group(i, src(g))? {
                return private.write_setting(i, row, g, k, v);
            }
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
        // Only an explicit edit of this activator may retire the old Studio key.
        if g.is_empty()
            && k == INVERT_INPUT
            && let Some(o) = e.get("settings")
        {
            if o.value.is_some()
                || o.all(k).count() > 1
                || o.get(k).is_some_and(|v| v.value.is_none())
            {
                return Err("反转输入设置格式异常，已保留原配置".into());
            }
            let mut edits = vec![set(o, k, v)];
            edits.extend(
                o.all("invert")
                    .filter(|v| v.value.is_some())
                    .map(|v| (v.key_start..v.span.end, String::new())),
            );
            return change(self, edits);
        }
        if src(g) == "gyro" && k == GYRO_MASK {
            // Steam setting 157 is long_value. The legacy gyro_button is an
            // enum, not a mask; replace it only on an explicit settings edit.
            v.parse::<i64>().map_err(|_| "陀螺仪启动键数据无效")?;
            if let Some(o) = e.get("settings") {
                if e.all("settings").count() != 1
                    || o.value.is_some()
                    || [GYRO_MASK, "gyro_button"].iter().any(|key| {
                        o.all(key).count() > 1
                            || o.get(key).is_some_and(|item| item.value.is_none())
                    })
                {
                    return Err("陀螺仪启动键设置重复或格式异常，已保留原配置".into());
                }
                let mut edits = vec![set(o, k, v)];
                if let Some(old) = o.get("gyro_button") {
                    edits.push((old.key_start..old.span.end, String::new()));
                }
                return change(self, edits);
            }
        }
        if matches!(k, "delay_start" | "delay_end") && let Some(o) = e.get("settings")
            && (e.all("settings").count() != 1 || o.value.is_some()
                || o.all(k).chain(o.all(alias(k))).count() > 1
                || o.all(k).chain(o.all(alias(k))).any(|entry| entry.value.is_none()))
        {
            return Err("延迟字段重复或格式异常，未覆盖原设置".into());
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
    pub(crate) fn cloned_groups(&self, i: usize) -> Result<(String, String), String> {
        self.clone_groups_for(i, false)
    }
    fn clone_groups_for(&self, i: usize, layer: bool) -> Result<(String, String), String> {
        if self.missing_links(i)?.is_some() {
            return Ok((String::new(), String::new()));
        }
        let root = read(&self.text)?;
        self.clone_groups_at(i, layer, next(&root, "group")?)
    }
    fn clone_groups_at(&self, i: usize, layer: bool, mut n: u32) -> Result<(String, String), String> {
        let root = read(&self.text)?;
        let mut groups = String::new();
        let mut links = String::new();
        let mut ids = std::collections::HashMap::new();
        let source = self.links(&root, i)?;
        for link in &source.children {
            if ids.insert(link.name.as_str(), n).is_some() {
                return Err("输入组编号重复".into());
            }
            n = n.checked_add(1).ok_or("编号溢出")?;
        }
        for l in &source.children {
            let gid = ids[l.name.as_str()];
            let g = root
                .all("group")
                .find(|g| g.text("id") == l.name)
                .ok_or("输入组不存在")?;
            let mut copy = self.text[g.span.clone()].to_owned();
            let mut edits = vec![set(g, "id", &gid.to_string())];
            if layer {
                edits.push(if let Some(settings) = g.get("settings") {
                    set(settings, "layer", "1")
                } else {
                    append(g, "\"settings\" { \"layer\" \"1\" }".to_owned())
                });
            }
            // A mode shift references another group in the same preset. Patch
            // only the command field, never titles, labels or unrelated IDs.
            for b in g
                .get("inputs")
                .into_iter()
                .flat_map(|inputs| &inputs.children)
                .filter_map(|input| input.get("activators"))
                .flat_map(|a| &a.children)
                .filter_map(|act| act.get("bindings"))
                .flat_map(|list| list.all("binding"))
            {
                let raw = b.value.as_deref().unwrap_or("");
                let mut cmd = raw.split(',').next().unwrap_or("").split_whitespace();
                if cmd.next() == Some("mode_shift")
                    && let (Some(source), Some(old), None) = (cmd.next(), cmd.next(), cmd.next())
                    && let Some(new_id) = ids.get(old)
                {
                    let value = crate::profile::retarget(
                        &self.text[b.span.clone()],
                        &format!("mode_shift {source} {new_id}"),
                    );
                    edits.push((b.span.clone(), value));
                }
            }
            edits.sort_by_key(|e| std::cmp::Reverse(e.0.start));
            for (range, value) in edits {
                copy.replace_range(range.start - g.span.start..range.end - g.span.start, &value);
            }
            groups.push_str(&format!("\n\"group\" {copy}\n"));
            links.push_str(&format!(
                " \"{gid}\" {} ",
                quote(l.value.as_deref().ok_or("无效绑定")?)
            ));
        }
        Ok((groups, links))
    }
    pub fn reset_bindings(&self, i: usize, fps: bool) -> Result<Self, String> {
        if self.layer.is_some() {
            return Err("请先退出操作集层编辑".into());
        }
        if let Some(p) = self.missing_links(i)? {
            return p.reset_bindings(i, fps);
        }
        let template = Self::parse(if fps {
            include_str!("../templates/keyboard-mouse-fps.vdf")
        } else {
            include_str!("../templates/gamepad.vdf")
        }.into())?;
        let root = read(&self.text)?;
        let current = self.links(&root, i)?;
        let (groups, links) = template.clone_groups_at(0, false, next(&root, "group")?)?;
        let mut edits = vec![
            (current.span.clone(), format!("{{ {links} }}")),
            append(&root, groups),
        ];
        // Keep groups referenced by any other set or layer, including inactive links.
        for group in root.all("group") {
            let id = group.text("id");
            if !id.is_empty() && current.get(id).is_some()
                && !root.all("preset").flat_map(|p| p.all("group_source_bindings"))
                    .any(|l| l.key_start != current.key_start && l.get(id).is_some())
            {
                edits.push((group.key_start..group.span.end, String::new()));
            }
        }
        change(self, edits)
    }
    pub fn copy_into(&self, i: usize, j: usize) -> Result<Self, String> {
        if i == j {
            return Err("请另选操作集".into());
        }
        if let Some(p) = self.missing_links(i)? {
            return p.copy_into(i, j);
        }
        let root = read(&self.text)?;
        let (groups, links) = self.cloned_groups(j)?;
        change(
            self,
            vec![
                (self.links(&root, i)?.span.clone(), format!("{{ {links} }}")),
                append(&root, groups),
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
        let (groups, bindings) = self.clone_groups_for(i, true)?;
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
            let kind = ["radial_menu", "touch_menu", "hotbar"]
                .get(idx)
                .ok_or("未知菜单类型")?;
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
                if !quick_modes(arg).is_empty() {
                    return self.link_menu(set_idx, arg, idx);
                }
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

#[cfg(test)]
mod reset_tests {
    use super::*;

    #[test]
    fn reset_preserves_shared_groups_layers_and_metadata() {
        let p = Profile::parse(r#"controller_mappings {
            title "Keep"
            group { id 77 mode four_buttons inputs {} }
            preset { id 0 name Default group_source_bindings { 77 "button_diamond active" } }
            preset { id 4 name Second group_source_bindings { 77 "button_diamond active" } }
            preset { id 8 name Layer parent_preset 4 group_source_bindings { 77 "button_diamond inactive" } }
        }"#.into()).unwrap();
        let fps = p.reset_bindings(1, true).unwrap();
        assert_eq!(fps.sets[1].id, "4");
        assert!(fps.text.contains("key_press W"));
        assert_eq!(fps.quick_mode(1, "right_joystick").as_deref(), Some("joystick_mouse"));
        let pad = fps.reset_bindings(1, false).unwrap();
        assert!(!pad.text.contains("key_press W"));
        assert_eq!(pad.quick_mode(1, "right_joystick").as_deref(), Some("joystick_move"));
        assert!(pad.text.contains("group { id 77"));
        assert!(pad.text.contains(r#"title "Keep""#));
        assert!(pad.text.contains("preset { id 0 name Default group_source_bindings { 77"));
        assert!(pad.text.contains("preset { id 8 name Layer parent_preset 4 group_source_bindings { 77"));
        let again = pad.reset_bindings(1, false).unwrap();
        assert_eq!(read(&pad.text).unwrap().all("group").count(), read(&again.text).unwrap().all("group").count());
    }

    #[test]
    fn reset_empty_set_and_reject_invalid_target() {
        let p = Profile::parse("controller_mappings { preset { id 0 name Default } }".into()).unwrap();
        assert!(p.reset_bindings(1, true).is_err());
        let pad = p.reset_bindings(0, false).unwrap();
        assert!(pad.quick_mode(0, "right_joystick").is_some());
    }
}

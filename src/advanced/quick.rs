//! Native Steam controller behaviors. A source can have inactive alternatives
//! and a separate "active modeshift" entry alongside its normal active group.
use super::{append, change, menu, next, set, src};
use crate::{
    profile::Profile,
    vdf::{Entry, quote, read},
};

pub fn quick_modes(source: &str) -> &'static [(&'static str, &'static str)] {
    match src(source) {
        "joystick" | "right_joystick" => &[
            ("disabled", "无"),
            ("joystick_mouse", "摇杆鼠标"),
            ("flickstick", "快速转向摇杆"),
            ("mouse_region", "鼠标区域"),
            ("joystick_move", "摇杆"),
            ("dpad", "十字键"),
            ("scrollwheel", "滚轮"),
        ],
        "left_trackpad" | "right_trackpad" | "center_trackpad" => &[
            ("disabled", "无"),
            ("absolute_mouse", "作鼠标用"),
            ("flickstick", "快速转向摇杆"),
            ("mouse_region", "鼠标区域"),
            ("joystick_move", "摇杆"),
            ("mouse_joystick", "作摇杆用"),
            ("dpad", "十字键"),
            ("four_buttons", "按键板"),
            ("single_button", "单一按键"),
            ("2dscroll", "方向性滑动"),
            ("scrollwheel", "滚轮"),
        ],
        _ => &[],
    }
}
pub(super) fn required_mode(name: &str) -> Option<&'static str> {
    if name.ends_with("时针") && !quick_modes(name).is_empty() {
        Some("scrollwheel")
    } else if crate::stick::index(name).is_some()
        || (src(name).ends_with("trackpad") && name.ends_with(['上', '下', '左', '右']))
    {
        Some("dpad")
    } else {
        None
    }
}
pub(super) fn bound(link: &Entry, source: &str, state: &str, shifted: bool) -> bool {
    let mut words = link.value.as_deref().unwrap_or("").split_whitespace();
    words.next() == Some(source)
        && words.next() == Some(state)
        && (if shifted {
            words.next() == Some("modeshift")
        } else {
            true
        })
        && words.next().is_none()
}
fn selected<'a>(
    links: &'a Entry,
    source: &str,
    shifted: bool,
) -> Result<Option<&'a Entry>, String> {
    let mut matched = links
        .children
        .iter()
        .filter(|l| bound(l, source, "active", shifted));
    let active = matched.next();
    if matched.next().is_some() {
        return Err("同一输入存在多个活动组，无法选定目标".into());
    }
    Ok(active)
}
fn group_for<'a>(root: &'a Entry, link: &Entry) -> Result<&'a Entry, String> {
    let mut groups = root.all("group").filter(|g| g.text("id") == link.name);
    let group = groups.next().ok_or("输入源指向不存在的组")?;
    if groups.next().is_some() {
        return Err("输入组编号重复".into());
    }
    Ok(group)
}
// Steam's PS4/PS5 WASD templates use joystick_move + relative mouse.
// Keep the original spelling on disk until the user changes the behavior.
fn behavior<'a>(source: &str, group: &'a Entry) -> &'a str {
    let mode = group.text("mode");
    if matches!(source, "joystick" | "right_joystick")
        && mode == "joystick_move"
        && group
            .get("settings")
            .is_some_and(|s| s.text("output_joystick") == "2")
    {
        "joystick_mouse"
    } else {
        mode
    }
}
// The desktop and basicui templates explicitly route joystick_mouse to 2.
// When leaving mouse mode do not leave a relative mouse on an analog stick.
fn output_change(source: &str, mode: &str, settings: Option<&Entry>) -> Option<&'static str> {
    let output = settings.map(|s| s.text("output_joystick")).unwrap_or("");
    match (source, mode, output) {
        ("joystick" | "right_joystick", "joystick_mouse", "2") => None,
        ("joystick" | "right_joystick", "joystick_mouse", _) => Some("2"),
        ("joystick" | "left_trackpad", "joystick_move" | "mouse_joystick", "2") => Some("0"),
        (
            "right_joystick" | "right_trackpad" | "center_trackpad",
            "joystick_move" | "mouse_joystick",
            "2",
        ) => Some("1"),
        _ => None,
    }
}
fn validate(source: &str, mode: &str) -> Result<(), String> {
    if !quick_modes(source).iter().any(|m| m.0 == mode) {
        return Err("此输入不支持所选行为".into());
    }
    Ok(())
}

// Match Steam's joystick WASD and Neptune web-browser templates. When
// switching an existing group, never replace a user's settings or commands.
const STICK_DPAD: &[(&str, &str)] = &[("requires_click", "0"), ("edge_binding_radius", "24995")];
fn defaults(source: &str, mode: &str) -> &'static [(&'static str, &'static str)] {
    match (source, mode) {
        ("joystick" | "right_joystick", "dpad") => STICK_DPAD,
        _ => &[],
    }
}
fn wheel_inputs() -> String {
    [("scroll_clockwise", "SCROLL_UP"), ("scroll_counterclockwise", "SCROLL_DOWN")]
        .into_iter()
        .map(|(input, direction)| format!(
            r#""{input}" {{ "activators" {{ "Full_Press" {{ "bindings" {{ "binding" "mouse_wheel {direction}, , " }} "settings" {{ "interruptable" "0" }} }} }} }} "#
        ))
        .collect()
}
fn click(group: &Entry) -> Option<&Entry> {
    group.get("inputs")?.get("click")
}
impl Profile {
    pub(super) fn missing_links(&self, i: usize) -> Result<Option<Self>, String> {
        let root = read(&self.text)?;
        let id = &self.sets.get(i).ok_or("无效操作集")?.id;
        let preset = root
            .all("preset")
            .find(|p| p.text("id") == id)
            .ok_or("找不到操作集")?;
        match preset.get("group_source_bindings") {
            None => change(
                self,
                vec![append(preset, "\"group_source_bindings\" { }".into())],
            )
            .map(Some),
            Some(links) if links.value.is_some() => Err("无效的输入组列表".into()),
            _ => Ok(None),
        }
    }
    pub fn quick_mode(&self, i: usize, source: &str) -> Option<String> {
        if quick_modes(source).is_empty() {
            return None;
        }
        let root = read(&self.text).ok()?;
        let id = &self.sets.get(i)?.id;
        let preset = root.all("preset").find(|p| p.text("id") == id)?;
        let Some(links) = preset.get("group_source_bindings") else {
            return Some("disabled".into());
        };
        let source = src(source);
        let Some(link) = selected(links, source, false).ok()? else {
            return Some("disabled".into());
        };
        let group = group_for(&root, link).ok()?;
        Some(behavior(source, super::menus::resolve(&root, group).unwrap_or(group)).to_owned())
    }
    pub fn set_quick_mode(&self, i: usize, source: &str, mode: &str) -> Result<Self, String> {
        self.activate_behavior(i, source, mode, true)
    }
    pub(super) fn activate_behavior(
        &self,
        i: usize,
        source: &str,
        mode: &str,
        seed_wheel: bool,
    ) -> Result<Self, String> {
        validate(source, mode)?;
        if let Some(p) = self.missing_links(i)? {
            return p.activate_behavior(i, source, mode, seed_wheel);
        }
        let root = read(&self.text)?;
        let links = self.links(&root, i)?;
        let source = src(source);
        let active = selected(links, source, false)?;
        if mode == "disabled" {
            let mut edits = vec![];
            if let Some(link) = active {
                edits.push((link.span.clone(), quote(&format!("{source} inactive"))));
            }
            return change(self, edits);
        }
        let previous = active.map(|link| group_for(&root, link)).transpose()?;
        if previous.is_some_and(|g| behavior(source, g) == mode) {
            let current = change(self, vec![])?;
            if previous.is_some_and(|g| output_change(source, mode, g.get("settings")).is_some()) {
                return current.finish_behavior(i, source, mode, String::new(), false, false);
            }
            return Ok(current);
        }
        // Steam ships several groups for the same control (for example a
        // dormant flickstick group). Prefer its own bindings and sensitivity.
        let current_click = previous.filter(|g| !menu(g) && g.text("mode")!="reference").and_then(click);
        let alternative = links
            .children
            .iter()
            .filter(|l| bound(l, source, "inactive", false))
            .filter_map(|link| Some((link, group_for(&root, link).ok()?)))
            .filter(|(_, group)| behavior(source, group) == mode)
            .min_by_key(|(_, group)| match (current_click, click(group)) {
                (Some(old), Some(new))
                    if self.text[old.span.clone()] != self.text[new.span.clone()] =>
                {
                    2
                }
                (Some(_), None) => 1,
                _ => 0,
            });
        let mut edits = vec![];
        if alternative.is_some() || previous.is_none_or(|g| menu(g) || g.text("mode") == "reference") {
            if let Some(link) = active {
                edits.push((link.span.clone(), quote(&format!("{source} inactive"))));
            }
            if let Some((link, target)) = alternative {
                if let (Some(old), Some(new)) = (current_click, click(target))
                    && self.text[old.span.clone()] != self.text[new.span.clone()]
                {
                    // Steam can ship a different L3/R3 in each alternative.
                    // Leave that original inactive and reuse a matching copy
                    // on the next switch, without losing the current click.
                    let id = next(&root, "group")?.to_string();
                    let mut data = self.text[target.span.clone()].to_owned();
                    let mut replacements = [
                        set(target, "id", &id),
                        (new.span.clone(), self.text[old.span.clone()].to_owned()),
                    ];
                    replacements.sort_by_key(|e| std::cmp::Reverse(e.0.start));
                    for (range, value) in replacements {
                        data.replace_range(
                            range.start - target.span.start..range.end - target.span.start,
                            &value,
                        );
                    }
                    edits.push(append(links, format!("\"{id}\" \"{source} active\"")));
                    edits.push(append(&root, format!("\"group\" {data}")));
                } else {
                    edits.push((link.span.clone(), quote(&format!("{source} active"))));
                }
            } else {
                let id = next(&root, "group")?;
                edits.push(append(links, format!("\"{id}\" \"{source} active\"")));
                edits.push(append(
                    &root,
                    format!("\"group\" {{ \"id\" \"{id}\" \"mode\" \"{mode}\" \"inputs\" {{ }} }}"),
                ));
            }
        }
        let switched = change(self, edits)?;
        let tree = read(&switched.text)?;
        let group = switched.target(&tree, i, 0, source)?;
        let mut inputs = String::new();
        let existing = group.get("inputs");
        // If a dormant behavior has no center mapping, carry over the entire
        // activator tree, including its press/release timing and extensions.
        if let Some(old) = previous.filter(|g| !menu(g) && g.text("mode")!="reference").and_then(|g| g.get("inputs")) {
            for key in ["click", "touch"] {
                if existing.and_then(|e| e.get(key)).is_none() {
                    for item in old.all(key) {
                        inputs.push_str(&self.text[item.key_start..item.span.end]);
                        inputs.push('\n');
                    }
                }
            }
        }
        switched.finish_behavior(i, source, mode, inputs, seed_wheel, false)
    }

    pub(super) fn finish_behavior(
        self,
        i: usize,
        source: &str,
        mode: &str,
        mut inputs: String,
        seed_wheel: bool,
        shifted: bool,
    ) -> Result<Self, String> {
        let tree = read(&self.text)?;
        let link = selected(self.links(&tree, i)?, source, shifted)?.ok_or("找不到所选输入行为")?;
        let group = group_for(&tree, link)?;
        if seed_wheel
            && mode == "scrollwheel"
            && !group.get("inputs").is_some_and(|e| {
                e.get("scroll_clockwise").is_some() || e.get("scroll_counterclockwise").is_some()
            })
        {
            inputs.push_str(&wheel_inputs());
        }
        let mut settings = defaults(source, mode).to_vec();
        if self.layer.as_ref() == Some(&self.sets[i].id) {
            settings.push(("layer", "1"));
        }
        let props = group.get("settings");
        let mut edits = vec![];
        if let Some(dest) = output_change(source, mode, props) {
            if let Some(field) = props.and_then(|s| s.get("output_joystick")) {
                if field.value.is_none() {
                    return Err("摇杆输出设置格式错误".into());
                }
                edits.push((field.span.clone(), quote(dest)));
            } else {
                settings.push(("output_joystick", dest));
            }
        }
        let settings: String = settings
            .into_iter()
            .filter(|(k, _)| props.and_then(|s| s.get(k)).is_none())
            .map(|(k, v)| format!("\"{k}\" \"{v}\" "))
            .collect();
        if group.text("mode") == mode
            && inputs.is_empty()
            && settings.is_empty()
            && edits.is_empty()
        {
            return Ok(self);
        }
        // Clone only when the underlying group must change. The preset link
        // itself is always private, including links shared by inactive sets.
        if !shifted && let Some(private) = self.editable_group(i, source)? {
            return private.finish_behavior(i, source, mode, inputs, false, false);
        }
        if group.text("mode") != mode {
            edits.push(set(group, "mode", mode));
        }
        for (key, body) in [("inputs", inputs), ("settings", settings)] {
            if !body.is_empty() {
                edits.push(match group.get(key) {
                    Some(section) if section.value.is_none() => append(section, body),
                    Some(_) => return Err("行为分组格式错误".into()),
                    None => append(group, format!("\"{key}\" {{ {body} }}")),
                });
            }
        }
        change(&self, edits)
    }
    pub fn linked_menu(&self, i: usize, source: &str) -> Option<usize> {
        let root = read(&self.text).ok()?;
        let links = self.links(&root, i).ok()?;
        let active = selected(links, src(source), false).ok()??;
        let target = super::menus::resolve(&root,group_for(&root,active).ok()?)?;
        root.all("group")
            .filter(|g| menu(g))
            .position(|g| g.text("id") == target.text("id"))
    }
    pub fn link_menu(&self, i: usize, source: &str, index: usize) -> Result<Self, String> {
        if let Some(p) = self.missing_links(i)? {
            return p.link_menu(i, source, index);
        }
        let root = read(&self.text)?;
        let links = self.links(&root, i)?;
        let source = src(source);
        let group = root
            .all("group")
            .filter(|g| menu(g))
            .nth(index)
            .ok_or("请选择虚拟菜单")?;
        if !super::layout::menu_source(source,group.text("mode")) {
            return Err("此输入不支持该菜单类型".into());
        }
        let id = group.text("id");
        if id.is_empty() {
            return Err("虚拟菜单缺少编号".into());
        }
        super::layout::by_id(&root,id)?;
        let mut edits = vec![];
        let refers = |link: &Entry| {
            group_for(&root,link).ok().and_then(|g|super::menus::resolve(&root,g))
                .is_some_and(|g|g.text("id")==id)
        };
        if let Some(link) = selected(links, source, false)? {
            if refers(link) { return Ok(self.clone()); }
            edits.push((link.span.clone(), quote(&format!("{source} inactive"))));
        }
        if let Some(link) = links.children.iter().find(|l|bound(l,source,"inactive",false) && refers(l)) {
            edits.push((link.span.clone(),quote(&format!("{source} active"))));
        } else {
            // Current Steam layouts link a named shared menu through a private
            // reference. Keep existing direct assignments when reconnecting.
            let rid=next(&root,"group")?;
            edits.push(append(&root,format!("\"group\" {{ \"id\" \"{rid}\" \"mode\" \"reference\" \"settings\" {{ \"referenced_mode\" {} }} }}",quote(id))));
            edits.push(append(links,format!("\"{rid}\" \"{source} active\"")));
        }
        change(self, edits)
    }
    pub fn create_linked_menu(
        &self,
        i: usize,
        source: &str,
        kind: usize,
        title: &str,
    ) -> Result<Self, String> {
        let name = if title.trim().is_empty() {
            "新虚拟菜单"
        } else {
            title.trim()
        };
        let menu_index = self.menus().len();
        self.virtual_edit(i, kind, 0, "newmenu", name)?
            .link_menu(i, source, menu_index)
    }

    fn shift_rows(&self, i: usize, source: &str, group_id: &str) -> Vec<usize> {
        self.sets[i]
            .rows
            .iter()
            .enumerate()
            .filter_map(|(row, b)| {
                let token = self.text[b.span.clone()].trim_matches('"');
                let mut parts = token.split(',').next()?.split_whitespace();
                (parts.next() == Some("mode_shift")
                    && parts.next() == Some(source)
                    && parts.next() == Some(group_id)
                    && parts.next().is_none())
                .then_some(row)
            })
            .collect()
    }
    pub fn mode_shift(&self, i: usize, source: &str) -> Option<(String, String)> {
        let root = read(&self.text).ok()?;
        let links = self.links(&root, i).ok()?;
        let source = src(source);
        let link = selected(links, source, true).ok()??;
        let group = group_for(&root, link).ok()?;
        let row = *self.shift_rows(i, source, &link.name).first()?;
        Some((
            self.sets[i].rows[row].source.clone(),
            super::menus::resolve(&root,group).map(super::menus::title).unwrap_or_else(||behavior(source, group)).into(),
        ))
    }

    // An alternate group is owned by one source. Never point its modifier at
    // the menu group itself: unlinking a shift must leave the shared menu intact.
    pub(crate) fn shift_to_menu(&self,i:usize,source:&str,button:&str,menu_id:&str)->Result<Self,String>{
        let root=read(&self.text)?;
        let pre=super::layout::preset(&root,self,i)?;
        let target=super::layout::by_id(&root,menu_id)?;
        if !menu(target) || !super::layout::menu_source(source,target.text("mode")){return Err("请选择可用的菜单".into());}
        let shifted=super::layout::Zone::Source(src(source).into(),true);
        if let Some(previous)=shifted.find(&root,pre)?{
            if super::menus::resolve(&root,previous).is_some_and(|m|m.text("id")==menu_id)
                && self.mode_shift(i,source).is_some_and(|(b,_)|b==button){
                return Ok(self.clone());
            }
            return Err("请先移除原有切换行为".into());
        }
        // Use the existing binding logic to isolate the modifier and assign
        // an unused group ID. The intermediate profile never reaches disk.
        let q=self.set_mode_shift(i,source,button,"dpad")?;
        let tree=read(&q.text)?;
        let pre=super::layout::preset(&tree,&q,i)?;
        let link=shifted.find(&tree,pre)?.ok_or("没有输入组")?;
        let body=format!(r#"{{ "id" {} "mode" "reference" "settings" {{ "referenced_mode" {} }} }}"#,
            quote(link.text("id")),quote(menu_id));
        change(&q,vec![(link.span.clone(),body)])
    }

    fn shift_owner<'a>(&'a self, root: &Entry, i: usize, row: usize) -> Result<&'a str, String> {
        let b = &self.sets[i].rows[row];
        if let Some(link) = selected(self.links(root, i)?, "switch", false)?
            && group_for(root, link)?.span.contains(&b.span.start)
        {
            return Ok("switch");
        }
        Ok(&b.source)
    }

    fn without_shift_key(&self, root:&Entry,i:usize,row:usize) -> Result<Self,String> {
        // Only this one binding is removed. Other bindings and activator
        // settings on the switching button keep their original bytes.
        let act = self.target(root, i, row, "")?;
        let only_shift = act.name.eq_ignore_ascii_case("Full_Press")
            && act.children.len() == 2
            && act
                .get("bindings")
                .is_some_and(|list| list.children.len() == 1)
            && act
                .get("settings")
                .is_some_and(|s| s.children.len() == 1 && s.text("interruptable") == "0");
        if only_shift {
            change(self, vec![(act.key_start..act.span.end, String::new())])
        } else {
            self.clear_row(i,row)
        }
    }

    // Repoint the trigger only. Recreating the alternate would discard
    // custom settings or unlink a shared virtual menu.
    pub(crate) fn rebind_shift(&self, i:usize, source:&str, button:&str) -> Result<Self,String> {
        use super::layout::{self,Zone};
        if !layout::shiftable(source) || !layout::MODIFIERS.contains(&button) {
            return Err("请选择有效的模式切换按键".into());
        }
        let root=read(&self.text)?;
        let pre=layout::preset(&root,self,i)?;
        let zone=Zone::Source(source.into(),true);
        let id=zone.find(&root,pre)?.ok_or("请先选择切换按键")?.text("id");
        let old=self.shift_rows(i,source,id);
        let p=match old.as_slice(){
            []=>self.clone(),
            &[row]=>{
                let name = self.shift_owner(&root, i, row)?;
                if self.sets[i].rows[row].source == button
                    && (name == "switch" || crate::profile::shift_key(button).is_none())
                { return Ok(self.clone()); }
                if let Some(private)=self.editable_group(i,name)? {
                    return private.rebind_shift(i,source,button);
                }
                self.without_shift_key(&root,i,row)?
            }
            _=>return Err("多个按键关联此模式切换，请在输入设置中检查对应指令".into()),
        };
        let next=p.add(i,button,0,&format!("mode_shift {source} {id}"))?;
        if !next.sets[i].shifts.iter().any(|s|s.source==source && s.id==id &&
            s.modifiers.len()==1 && s.modifiers[0]==button){
            return Err("激活键未生效，已保留原有映射".into());
        }
        Ok(next)
    }

    // Steam's controller_base/basicui.vdf uses an extra group link ending in
    // "active modeshift" and a "mode_shift <source> <group id>" binding.
    pub fn set_mode_shift(
        &self,
        i: usize,
        source: &str,
        button: &str,
        mode: &str,
    ) -> Result<Self, String> {
        if !super::layout::shiftable(source) {
            return Err("此输入不支持模式切换".into());
        }
        if !button.is_empty() {
            if mode=="disabled" || !super::layout::modes(src(source)).iter().any(|m|m.0==mode) {
                return Err("此输入不支持所选行为".into());
            }
            if !super::layout::MODIFIERS.contains(&button) {
                return Err("请选择有效的模式切换按键".into());
            }
        }
        if let Some(p) = self.missing_links(i)? {
            if button.is_empty() {
                return change(self, vec![]);
            }
            return p.set_mode_shift(i, source, button, mode);
        }
        let root = read(&self.text)?;
        let links = self.links(&root, i)?;
        let source = src(source);
        if !button.is_empty() && selected(links, source, false)?.is_none() {
            // Steam keeps the shifted group alongside a normal group. If
            // there was no normal group, use a fresh empty digital mapping.
            // Selecting a saved behavior could wake a dormant binding, or
            // enable a mouse/axis even when the modifier isn't held.
            let neutral = match source {
                "button_diamond" => "four_buttons",
                "left_trigger" | "right_trigger" => "trigger",
                s if s.ends_with("trackpad") => "single_button",
                _ => "dpad",
            };
            let base = next(&root, "group")?;
            let group = format!("\"group\" {{ \"id\" \"{base}\" \"mode\" \"{neutral}\" \"inputs\" {{}} }}");
            return change(self, vec![
                append(links, format!("\"{base}\" \"{source} active\"")),
                append(&root, group),
            ])?.set_mode_shift(i, source, button, mode);
        }
        let mut edits = vec![];
        let mut id = next(&root, "group")?.to_string();
        if let Some(link) = selected(links, source, true)? {
            let old_group = group_for(&root, link)?;
            let rows = self.shift_rows(i, source, &link.name);
            if rows.len() > 1 {
                return Err("多个按键关联此模式切换，请在输入设置中检查对应指令".into());
            }
            let shared = root
                .all("preset")
                .filter_map(|p| p.get("group_source_bindings"))
                .flat_map(|l| &l.children)
                .filter(|l| l.name == link.name)
                .count()
                > 1;
            let keep_button = rows
                .first()
                .is_some_and(|&row| self.sets[i].rows[row].source == button
                    && (crate::profile::shift_key(button).is_none()
                        || self.shift_owner(&root, i, row).ok() == Some("switch")));
            if !button.is_empty()
                && keep_button
                && behavior(source, old_group) == mode
                && output_change(source, mode, old_group.get("settings")).is_none()
            {
                return change(self, edits);
            }
            if let Some(&row) = rows.first()
                && (!keep_button || shared || button.is_empty())
            {
                let name = self.shift_owner(&root, i, row)?;
                if let Some(private) = self.editable_group(i, name)? {
                    return private.set_mode_shift(i, source, button, mode);
                }
                let removed = self.without_shift_key(&root,i,row)?;
                return removed.set_mode_shift(i, source, button, mode);
            }
            if button.is_empty() {
                edits.push((link.key_start..link.span.end, String::new()));
                if !shared && !menu(old_group) {
                    edits.push((old_group.key_start..old_group.span.end, String::new()));
                }
                return change(self, edits);
            }
            if menu(old_group) || old_group.text("mode")=="reference"{
                return Err("请先解除此模式切换".into());
            }
            if shared {
                let mut data = self.text[old_group.span.clone()].to_owned();
                let mut fields = [set(old_group, "id", &id), set(old_group, "mode", mode)];
                fields.sort_by_key(|e| std::cmp::Reverse(e.0.start));
                for (range, val) in fields {
                    data.replace_range(
                        range.start - old_group.span.start..range.end - old_group.span.start,
                        &val,
                    );
                }
                edits.push((link.key_start..link.span.start, format!("{} ", quote(&id))));
                edits.push(append(&root, format!("\"group\" {data}")));
            } else {
                id = link.name.clone();
                edits.push(set(old_group, "mode", mode));
                if keep_button {
                    return change(self, edits)?.finish_behavior(
                        i,
                        source,
                        mode,
                        String::new(),
                        true,
                        true,
                    );
                }
            }
        } else {
            if button.is_empty() {
                return change(self, edits);
            }
            edits.push(append(
                links,
                format!("\"{id}\" \"{source} active modeshift\""),
            ));
            edits.push(append(
                &root,
                format!("\"group\" {{ \"id\" \"{id}\" \"mode\" \"{mode}\" \"inputs\" {{ }} }}"),
            ));
        }
        change(self, edits)?
            .finish_behavior(i, source, mode, String::new(), true, true)?
            .add(i, button, 0, &format!("mode_shift {source} {id}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty() -> Profile {
        Profile::parse(r#""controller_mappings" { "preset" { "id" "0" "name" "Default" } }"#.into())
            .unwrap()
    }
    fn shared() -> Profile {
        Profile::parse(
            r#""controller_mappings" {
            "group" { "id" "10" "mode" "absolute_mouse"
                "settings" { "unknown" "preserve-value" }
                "inputs" { "click" { "activators" { "Full_Press" {
                    "bindings" { "binding" "key_press SPACE, click, " }
                } } } }
            }
            "group" { "id" "11" "mode" "switches"
                "inputs" { "left_bumper" { "activators" { "Full_Press" {
                    "bindings" { "binding" "key_press P, untouched, " }
                    "settings" { "delay_start" "80" }
                } } } }
            }
            "preset" { "id" "0" "name" "Default" "group_source_bindings" {
                "10" "center_trackpad active" "11" "switch active"
            } }
            "preset" { "id" "1" "name" "Shift" "group_source_bindings" {
                "10" "center_trackpad active" "11" "switch active"
            } }
        }"#
            .into(),
        )
        .unwrap()
    }
    #[test]
    fn joystick_mouse_routes_both_sticks_and_restores_analog_output() {
        for (name, axis, side) in [
            ("左摇杆", "joystick", "0"),
            ("右摇杆", "right_joystick", "1"),
        ] {
            let p = Profile::parse(format!(r#"controller_mappings {{
                group {{ id 7 mode joystick_move settings {{ output_joystick {side} sensitivity 175 }}
                    inputs {{ click {{ activators {{ Full_Press {{
                        bindings {{ binding "key_press Q, , " }}
                    }} }} }} }}
                }}
                preset {{ id 0 group_source_bindings {{ 7 "{axis} active" }} }}
                preset {{ id 1 group_source_bindings {{ 7 "{axis} active" }} }}
            }}"#)).unwrap();
            let p = p.set_quick_mode(0, name, "joystick_mouse").unwrap();
            assert_eq!(p.describe_group(0, name).unwrap().1, "joystick_mouse");
            assert_eq!(
                p.read_setting(0, 0, name, "output_joystick").as_deref(),
                Some("2")
            );
            assert_eq!(
                p.read_setting(1, 0, name, "output_joystick").as_deref(),
                Some(side)
            );
            assert_eq!(p.quick_mode(1, name).as_deref(), Some("joystick_move"));
            let p = p.set_quick_mode(0, name, "joystick_move").unwrap();
            assert_eq!(
                p.read_setting(0, 0, name, "output_joystick").as_deref(),
                Some(side)
            );
            assert_eq!(
                p.read_setting(0, 0, name, "sensitivity").as_deref(),
                Some("175")
            );
            assert_eq!(p.sets[0].rows[0].source, format!("{name}按下"));
        }
    }

    #[test]
    fn wasd_mouse_and_inactive_groups_respect_the_selected_source_and_shift() {
        let p = Profile::parse(
            r#"controller_mappings {
            group { id 8 mode joystick_move settings { output_joystick 2 sensitivity 149 } }
            group { id 9 mode joystick_move }
            group { id 10 mode joystick_mouse settings { output_joystick 0 } }
            group { id 11 mode dpad }
            preset { id 0 group_source_bindings {
                8 "right_joystick active" 9 "right_joystick inactive"
                10 "joystick inactive" 11 "joystick active modeshift"
            } }
        }"#
            .into(),
        )
        .unwrap();
        assert_eq!(p.quick_mode(0, "右摇杆").as_deref(), Some("joystick_mouse"));
        assert_eq!(p.describe_group(0, "右摇杆").unwrap().1, "joystick_move");
        let p = p.set_quick_mode(0, "右摇杆", "joystick_move").unwrap();
        assert_eq!(p.describe_group(0, "右摇杆").unwrap().0, "9");
        let p = p.set_quick_mode(0, "左摇杆", "joystick_mouse").unwrap();
        assert_eq!(p.describe_group(0, "左摇杆").unwrap().0, "10");
        assert_eq!(
            p.read_setting(0, 0, "左摇杆", "output_joystick").as_deref(),
            Some("2")
        );
        assert!(p.text.contains("joystick active modeshift"));
        let p = p.set_quick_mode(0, "右摇杆", "joystick_mouse").unwrap();
        assert_eq!(p.describe_group(0, "右摇杆").unwrap().0, "8");
        assert_eq!(
            p.read_setting(0, 0, "右摇杆", "sensitivity").as_deref(),
            Some("149")
        );
        let p = empty()
            .set_quick_mode(0, "左摇杆", "joystick_mouse")
            .unwrap();
        assert_eq!(
            p.read_setting(0, 0, "左摇杆", "output_joystick").as_deref(),
            Some("2")
        );
    }

    #[test]
    fn native_alternatives_keep_settings_and_click_separate_from_axes() {
        let p = Profile::parse(
            r#"controller_mappings {
            group { id 3 mode joystick_move settings { output_joystick 1 }
                inputs { click { activators { Full_Press {
                    bindings { binding "key_press Q, 保留按下, " } settings { delay_start 24 }
                } } } }
            }
            group { id 8 mode flickstick inputs {} settings { flickstick_rotation_sensitivity 17 } }
            group { id 12 mode dpad inputs {} }
            group { id 15 mode scrollwheel inputs {} }
            preset { id 0 name Default group_source_bindings {
                3 "right_joystick active" 8 "right_joystick inactive"
                12 "right_joystick inactive" 15 "right_joystick active modeshift"
            } }
        }"#
            .into(),
        )
        .unwrap();
        let p = p.set_quick_mode(0, "右摇杆", "flickstick").unwrap();
        assert_eq!(p.describe_group(0, "右摇杆按下").unwrap().0, "8");
        assert_eq!(
            p.read_setting(0, 0, "", "delay_start").as_deref(),
            Some("24")
        );
        assert_eq!(
            p.read_setting(0, 0, "右摇杆", "flickstick_rotation_sensitivity")
                .as_deref(),
            Some("17")
        );
        let p = p.add(0, "右摇杆上", 0, "key_press W").unwrap();
        assert_eq!(p.describe_group(0, "右摇杆按下").unwrap().0, "12");
        assert_eq!(
            p.read_setting(0, 0, "右摇杆", "requires_click").as_deref(),
            Some("0")
        );
        let p = p.set_quick_mode(0, "右摇杆", "joystick_move").unwrap();
        assert_eq!(p.describe_group(0, "右摇杆").unwrap().0, "3");
        assert_eq!(p.sets[0].rows.len(), 1);
        assert_eq!(p.sets[0].rows[0].source, "右摇杆按下");
        assert!(p.text.contains("right_joystick active modeshift"));
        assert!(p.text.contains("key_press W"));
        let p = p.set_quick_mode(0, "右摇杆", "dpad").unwrap();
        assert!(p.sets[0].rows.iter().any(|b| b.source == "右摇杆上"));
    }

    #[test]
    fn dormant_stick_directions_do_not_override_analog_or_center() {
        let p = empty()
            .add(0, "左摇杆左", 0, "key_press A")
            .unwrap()
            .set_quick_mode(0, "左摇杆按下", "joystick_mouse")
            .unwrap()
            .add(0, "左摇杆", 0, "key_press Q")
            .unwrap();
        assert_eq!(p.quick_mode(0, "左摇杆").as_deref(), Some("joystick_mouse"));
        assert_eq!(p.sets[0].rows.len(), 1);
        assert_eq!(p.sets[0].rows[0].source, "左摇杆按下");
        let p = p.set_quick_mode(0, "左摇杆", "dpad").unwrap();
        assert_eq!(p.sets[0].rows.len(), 2);
        assert_eq!(p.text.matches("key_press A").count(), 1);
    }

    #[test]
    fn switching_to_a_conflicting_template_keeps_the_custom_click_and_original() {
        let mut p = Profile::parse(
            r#"controller_mappings {
            group { id 1 mode joystick_move inputs { click { activators {
                Full_Press { bindings { binding "key_press W, 自定义, " } }
            } } } }
            group { id 8 mode flickstick settings { sensitivity 187 }
                inputs { click { activators {
                    Full_Press { bindings { binding "xinput_button JOYSTICK_RIGHT, 预设, " } }
                } } }
            }
            preset { id 0 name Default group_source_bindings {
                1 "right_joystick active" 8 "right_joystick inactive"
            } }
        }"#
            .into(),
        )
        .unwrap();
        for mode in ["flickstick", "joystick_move", "flickstick"] {
            p = p.set_quick_mode(0, "右摇杆按下", mode).unwrap();
            assert_eq!(p.sets[0].rows.len(), 1);
            assert!(p.sets[0].rows[0].output.contains("自定义"));
            assert_eq!(p.text.matches("预设").count(), 1);
            assert_eq!(read(&p.text).unwrap().all("group").count(), 3);
        }
        assert_eq!(
            p.read_setting(0, 0, "右摇杆", "sensitivity").as_deref(),
            Some("187")
        );
    }

    #[test]
    fn scrollwheel_defaults_are_once_only_and_preserve_custom_actions() {
        let p = shared()
            .set_quick_mode(0, "中触控板", "scrollwheel")
            .unwrap();
        assert_eq!(p.text.matches("mouse_wheel SCROLL_UP").count(), 1);
        assert_eq!(p.text.matches("mouse_wheel SCROLL_DOWN").count(), 1);
        assert!(!p.text.contains("right_trackpad active"));
        let row = p.sets[0]
            .rows
            .iter()
            .position(|b| b.source == "中触控板顺时针")
            .unwrap();
        let p = p
            .replace(0, row, "key_press F")
            .unwrap()
            .set_quick_mode(0, "中触控板", "single_button")
            .unwrap();
        assert!(!p.sets[0].rows.iter().any(|b| b.source.ends_with("时针")));
        let p = p.set_quick_mode(0, "中触控板", "scrollwheel").unwrap();
        assert_eq!(p.text.matches("mouse_wheel SCROLL_DOWN").count(), 1);
        assert!(!p.text.contains("mouse_wheel SCROLL_UP"));
        assert_eq!(p.text.matches("key_press F").count(), 1);
        assert!(
            p.sets
                .iter()
                .all(|s| s.rows.iter().any(|r| r.source == "中触控板"))
        );
        assert_eq!(
            p.quick_mode(1, "中触控板").as_deref(),
            Some("absolute_mouse")
        );
    }

    #[test]
    fn native_modifier_is_separate_from_regular_dpad() {
        let p = empty().add(0, "方向左", 0, "key_press M").unwrap();
        for (button, key) in [("方向左", "dpad_west"), ("右触控板触摸", "right_trackpad_touch")] {
            let q = p.set_mode_shift(0, "右摇杆", button, "dpad").unwrap();
            let root = read(&q.text).unwrap();
            let link = selected(q.links(&root, 0).unwrap(), "switch", false).unwrap().unwrap();
            let input = group_for(&root, link).unwrap().get("inputs").unwrap().get(key).unwrap();
            assert!(q.text[input.span.clone()].contains("mode_shift right_joystick "));
            assert!(!q.text[input.span.clone()].contains("key_press M"));
            assert_eq!(q.rebind_shift(0, "right_joystick", button).unwrap().text, q.text);
            let cleared = q.set_mode_shift(0, "右摇杆", "", "").unwrap();
            assert!(cleared.text.contains("key_press M"));
            assert!(!cleared.text.contains("mode_shift right_joystick "));
        }
    }

    #[test]
    fn center_press_does_not_inherit_mode_shift_timing() {
        let p = empty()
            .set_mode_shift(0, "左摇杆", "右摇杆按下", "dpad")
            .unwrap()
            .add(0, "右摇杆按下", 0, "key_press K")
            .unwrap();
        let row = p.sets[0]
            .rows
            .iter()
            .position(|b| b.output.ends_with('K'))
            .unwrap();
        assert_eq!(p.read_setting(0, row, "", "interruptable"), None);
        let p = p.set_mode_shift(0, "左摇杆", "", "").unwrap();
        assert_eq!(p.sets[0].rows.len(), 1);
        assert!(p.text.contains("key_press K"));
        assert_eq!(p.quick_mode(0, "右摇杆").as_deref(), Some("joystick_move"));
    }
    #[test]
    fn quick_choices_round_trip_without_initial_groups() {
        let mut p = empty();
        for source in ["左摇杆按下", "右摇杆按下", "触控板", "左触控板", "中触控板"]
        {
            let modes = quick_modes(source);
            assert_eq!(modes.len(), if source.contains("触控板") { 11 } else { 7 });
            assert_eq!(p.quick_mode(0, source).as_deref(), Some("disabled"));
            for &(mode, _) in modes {
                p = p.set_quick_mode(0, source, mode).unwrap();
                assert_eq!(p.quick_mode(0, source).as_deref(), Some(mode));
            }
        }
        assert!(p.set_quick_mode(0, "左摇杆按下", "absolute_mouse").is_err());
        assert!(p.set_quick_mode(0, "右肩键", "dpad").is_err());
        assert_eq!(p.text.matches("\"group\"").count(), 5);
    }

    #[test]
    fn pad_directions_and_wheel_never_bind_face_buttons() {
        let mut p = empty().add(0, "下方键", 0, "key_press Z").unwrap();
        for prefix in ["左触控板", "右触控板", "中触控板"] {
            for mode in ["four_buttons", "dpad", "2dscroll"] {
                p = p.set_quick_mode(0, prefix, mode).unwrap();
                for (side, cmd) in [("上", "W"), ("下", "S"), ("左", "A"), ("右", "D")] {
                    let input = format!("{prefix}{side}");
                    if mode != "2dscroll" {
                        p = p.add(0, &input, 0, &format!("key_press {cmd}")).unwrap();
                    }
                    assert_eq!(
                        p.sets[0].rows.iter().filter(|r| r.source == input).count(),
                        1
                    );
                    assert_eq!(p.quick_mode(0, prefix).as_deref(), Some(mode));
                }
            }
        }
        for prefix in ["左触控板", "右触控板", "中触控板", "左摇杆", "右摇杆"] {
            for side in ["顺时针", "逆时针"] {
                let name = format!("{prefix}{side}");
                p = p.add(0, &name, 0, "key_press Q").unwrap();
                assert!(p.sets[0].rows.iter().any(|r| r.source == name));
                assert_eq!(p.quick_mode(0, prefix).as_deref(), Some("scrollwheel"));
            }
        }
        assert_eq!(p.text.matches("\"scroll_counterclockwise\"").count(), 5);
        assert_eq!(p.text.matches("\"button_a\"").count(), 4);
        assert_eq!(p.text.matches("\"dpad_south\"").count(), 3);
        let regular = p.sets[0]
            .rows
            .iter()
            .filter(|r| r.source == "下方键")
            .collect::<Vec<_>>();
        assert_eq!(regular.len(), 1);
        assert!(regular[0].output.ends_with('Z'));
    }

    #[test]
    fn ps_touchpad_click_touch_and_settings_target_their_exact_sources() {
        // The embedded Steam FPS layout starts with an active whole pad,
        // plus a dormant left dpad and a dormant right mouse.
        let mut p =
            Profile::parse(include_str!("../../templates/keyboard-mouse-fps.vdf").into()).unwrap();
        assert_eq!(p.quick_mode(0, "触控板").as_deref(), Some("disabled"));
        let (center_id, center_mode) = p.describe_group(0, "中触控板").unwrap();
        assert_eq!(center_mode, "absolute_mouse");
        let regions = [
            (
                "左触控板",
                "左触控板触摸",
                "left_trackpad",
                "dpad",
                "L",
                "1",
            ),
            (
                "触控板",
                "右触控板触摸",
                "right_trackpad",
                "absolute_mouse",
                "R",
                "2",
            ),
            (
                "中触控板",
                "中触控板触摸",
                "center_trackpad",
                "absolute_mouse",
                "C",
                "3",
            ),
        ];
        for (press, touch, _, mode, key, intensity) in regions {
            p = p
                .set_quick_mode(0, press, mode)
                .unwrap()
                .add(0, press, 3, &format!("key_press {key}"))
                .unwrap()
                .add(0, touch, 4, &format!("key_press {intensity}"))
                .unwrap()
                .write_setting(0, 0, touch, "haptic_intensity", intensity)
                .unwrap();
        }
        let p = Profile::parse(p.text).unwrap();
        let root = read(&p.text).unwrap();
        assert_eq!(p.describe_group(0, "中触控板").unwrap().0, center_id);
        for (press, touch, raw, mode, key, intensity) in regions {
            assert_eq!(p.quick_mode(0, press).as_deref(), Some(mode));
            let link = selected(p.links(&root, 0).unwrap(), raw, false)
                .unwrap()
                .unwrap();
            let group = group_for(&root, link).unwrap();
            assert_eq!(
                group.get("settings").unwrap().text("haptic_intensity"),
                intensity
            );
            let inputs = group.get("inputs").unwrap();
            for (source, name, command, trigger) in [
                (press, "click", key, "开始按压"),
                (touch, "touch", intensity, "释放按压"),
            ] {
                let span = &inputs.get(name).unwrap().span;
                assert!(p.sets[0].rows.iter().any(|b| {
                    b.source == source
                        && b.trigger == trigger
                        && b.output == format!("键盘 · {command}")
                        && span.contains(&b.span.start)
                }));
            }
        }
    }

    #[test]
    fn split_template_creates_a_whole_pad_without_reusing_either_side() {
        let split = Profile::parse(include_str!("../../templates/gamepad.vdf").into()).unwrap();
        let p = split
            .add(0, "中触控板", 0, "key_press Q")
            .unwrap()
            .set_mode_shift(0, "中触控板", "右肩键", "scrollwheel")
            .unwrap();
        assert_eq!(
            p.quick_mode(0, "中触控板").as_deref(),
            Some("single_button")
        );
        assert_eq!(
            p.mode_shift(0, "中触控板"),
            Some(("右肩键".into(), "scrollwheel".into()))
        );
        for side in ["左触控板", "触控板"] {
            assert_eq!(p.describe_group(0, side), split.describe_group(0, side));
            assert!(p.mode_shift(0, side).is_none());
            let rows = |profile: &Profile| {
                profile.sets[0]
                    .rows
                    .iter()
                    .filter(|r| r.source == side)
                    .map(|r| r.output.clone())
                    .collect::<Vec<_>>()
            };
            assert!(!rows(&p).is_empty());
            assert_eq!(rows(&p), rows(&split));
        }
    }

    #[test]
    fn center_pad_private_change_preserves_other_sets_and_original_settings() {
        let p = shared()
            .set_quick_mode(0, "中触控板", "four_buttons")
            .unwrap()
            .add(0, "中触控板上", 0, "key_press Y")
            .unwrap()
            .write_setting(0, 0, "中触控板上", "haptic_intensity", "2")
            .unwrap();
        assert!(!p.text.contains("right_trackpad active"));
        assert_eq!(
            p.quick_mode(0, "center_trackpad").as_deref(),
            Some("four_buttons")
        );
        assert_eq!(
            p.quick_mode(1, "中触控板").as_deref(),
            Some("absolute_mouse")
        );
        assert_eq!(p.text.matches("preserve-value").count(), 2);
        assert!(
            p.sets
                .iter()
                .all(|s| s.rows.iter().any(|r| r.source == "中触控板"))
        );
        assert!(!p.sets[1].rows.iter().any(|r| r.source == "中触控板上"));
    }

    #[test]
    fn menus_have_stable_ids_when_switching_back_to_normal_modes() {
        let mut p = shared();
        for (index, mode) in ["radial_menu", "touch_menu", "hotbar"].iter().enumerate() {
            p = p
                .create_linked_menu(0, "中触控板", index, &format!("菜单{index}"))
                .unwrap();
            assert_eq!(p.quick_mode(0, "中触控板").as_deref(), Some(*mode));
            assert_eq!(p.linked_menu(0, "中触控板"), Some(index));
            assert_eq!(p.menus()[index].0, format!("菜单{index}"));
            let multi = p.link_menu(0, "左摇杆按下", index).unwrap();
            assert_eq!(multi.linked_menu(0, "左摇杆按下"), Some(index));
            assert_eq!(multi.linked_menu(0, "中触控板"), Some(index));
            assert!(multi.virtual_edit(0,index,0,"vmdel","").is_err());
        }
        p = p.link_menu(0, "中触控板", 0).unwrap();
        assert_eq!(p.linked_menu(0, "中触控板"), Some(0));
        p = p.set_quick_mode(0, "中触控板", "absolute_mouse").unwrap();
        assert_eq!(p.linked_menu(0, "中触控板"), None);
        assert_eq!(p.menus().len(), 3);
        assert!(!p.text.contains("right_trackpad active"));
        assert!(
            p.sets
                .iter()
                .all(|s| s.rows.iter().any(|b| b.source == "中触控板"))
        );
        assert!(p.create_linked_menu(0, "左摇杆按下", 3, "error").is_err());
        let p = empty()
            .create_linked_menu(0, "左摇杆按下", 1, "menu")
            .unwrap();
        assert_eq!(p.linked_menu(0, "joystick"), Some(0));
        let p = p.add(0, "左摇杆左", 0, "key_press A").unwrap();
        assert_eq!(p.quick_mode(0, "joystick").as_deref(), Some("dpad"));
        assert_eq!(p.menus()[0].0, "menu");
    }
    #[test]
    fn mode_shift_rebind_keeps_existing_commands_and_other_set() {
        let p = shared()
            .set_mode_shift(0, "中触控板", "左肩键", "dpad")
            .unwrap();
        assert_eq!(
            p.mode_shift(0, "中触控板"),
            Some(("左肩键".into(), "dpad".into()))
        );
        assert_eq!(p.mode_shift(1, "中触控板"), None);
        assert!(p.text.contains("center_trackpad active modeshift"));
        assert!(p.text.split("mode_shift center_trackpad ").nth(1).unwrap()
            .split('"').next().unwrap().parse::<u32>().is_ok());
        assert_eq!(p.text.matches("\"interruptable\" \"0\"").count(), 1);
        let trigger = p.sets[0]
            .rows
            .iter()
            .position(|r| r.output.starts_with("模式切换"))
            .unwrap();
        assert_eq!(p.read_setting(0, trigger, "", "delay_start"), None);
        assert_eq!(p.text.matches("key_press P, untouched, ").count(), 2);
        let p = p
            .set_quick_mode(0, "中触控板", "scrollwheel")
            .unwrap()
            .add(0, "中触控板顺时针", 0, "mouse_wheel SCROLL_UP")
            .unwrap()
            .set_mode_shift(0, "中触控板", "右肩键", "mouse_joystick")
            .unwrap();
        assert_eq!(
            p.mode_shift(0, "中触控板"),
            Some(("右肩键".into(), "mouse_joystick".into()))
        );
        assert_eq!(p.text.matches("mode_shift center_trackpad").count(), 1);
        assert_eq!(p.quick_mode(0, "中触控板").as_deref(), Some("scrollwheel"));
        let p = p.set_mode_shift(0, "中触控板", "", "").unwrap();
        assert_eq!(p.mode_shift(0, "中触控板"), None);
        assert!(!p.text.contains("modeshift"));
        assert!(!p.text.contains("mode_shift"));
        let tree = read(&p.text).unwrap();
        let trigger_group = p.target(&tree, 0, 0, "左肩键").unwrap();
        assert!(!p.text[trigger_group.span.clone()].contains("interruptable"));
        assert_eq!(p.text.matches("key_press P, untouched, ").count(), 2);
        assert_eq!(p.text.matches("\"delay_start\" \"80\"").count(), 2);
        assert_eq!(
            p.quick_mode(1, "中触控板").as_deref(),
            Some("absolute_mouse")
        );
    }
    #[test]
    fn mode_shift_on_empty_source_and_same_button_two_sources() {
        let p = empty()
            .set_mode_shift(0, "左摇杆按下", "下方键", "joystick_mouse")
            .unwrap()
            .set_mode_shift(0, "右摇杆按下", "下方键", "scrollwheel")
            .unwrap();
        assert_eq!(p.text.matches("mode_shift ").count(), 2);
        assert_eq!(p.text.matches("mouse_wheel SCROLL_UP").count(), 1);
        assert_eq!(p.text.matches("mouse_wheel SCROLL_DOWN").count(), 1);
        assert!(!p.sets[0].rows.iter().any(|r| r.source.ends_with("时针")));
        let p = p.set_mode_shift(0, "左摇杆按下", "", "").unwrap();
        assert_eq!(p.mode_shift(0, "左摇杆按下"), None);
        assert_eq!(
            p.mode_shift(0, "右摇杆按下"),
            Some(("下方键".into(), "scrollwheel".into()))
        );
        assert_eq!(p.text.matches("mode_shift ").count(), 1);
    }
    #[test]
    fn copying_sets_and_layers_retargets_shift_to_private_alternate_group() {
        let p = Profile::parse(include_str!("../../examples/demo.vdf").into())
            .unwrap()
            .set_mode_shift(0, "右摇杆按下", "下方键", "joystick_mouse")
            .unwrap();
        let p = p
            .manage_set(0, 1, "副本")
            .unwrap()
            .copy_into(1, 0)
            .unwrap()
            .add_layer(0, "临时层")
            .unwrap();
        let layer = p.layers("0")[0].0.clone();
        let p = Profile::parse_selected(p.text, Some(&layer)).unwrap();
        let root = read(&p.text).unwrap();
        let mut ids = std::collections::HashSet::new();
        for i in 0..4 {
            let slot = selected(p.links(&root, i).unwrap(), "right_joystick", true)
                .unwrap()
                .unwrap();
            assert!(ids.insert(&slot.name));
            assert_eq!(
                p.mode_shift(i, "右摇杆按下"),
                Some(("下方键".into(), "joystick_mouse".into()))
            );
        }
        let p = p.set_mode_shift(2, "右摇杆按下", "左肩键", "dpad").unwrap();
        assert_eq!(
            p.mode_shift(2, "右摇杆按下"),
            Some(("左肩键".into(), "dpad".into()))
        );
        for i in [0, 1, 3] {
            assert_eq!(
                p.mode_shift(i, "右摇杆按下"),
                Some(("下方键".into(), "joystick_mouse".into()))
            );
        }
    }
}

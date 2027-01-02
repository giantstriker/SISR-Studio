//! Virtual menus use a shared group. A source can link directly (older
//! layouts) or via a private "reference" with its own activation settings.
use super::{append, change, layout, menu, next, set, src};
use crate::{
    profile::{Profile, retarget},
    vdf::{Entry, quote, read},
};

pub(crate) const TOUCH_SIZES: &[usize] = &[2, 4, 7, 9, 12, 13, 16];

fn grid_size(n: usize) -> usize {
    TOUCH_SIZES
        .iter()
        .copied()
        .find(|&size| size >= n)
        .unwrap_or(n)
}
fn slot_text(n: usize) -> String {
    format!("\"touch_menu_button_{n}\" {{ \"activators\" {{ }} }}")
}
fn empty_slot(slot: &Entry) -> bool {
    // Keep unknown children and disabled commands even when there is no
    // visible button label in the compact view.
    slot.value.is_none()
        && slot.children.iter().all(|c| {
            c.name.eq_ignore_ascii_case("activators") && c.value.is_none() && c.children.is_empty()
        })
}
pub(crate) fn title(g: &Entry) -> &str {
    let name = g.text("name");
    if !name.is_empty() {
        return name;
    }
    g.get("settings")
        .map(|s| s.text("virtual_menu_name"))
        .filter(|s| !s.is_empty())
        .unwrap_or("虚拟菜单")
}

pub(crate) fn resolve<'a>(root: &'a Entry, g: &'a Entry) -> Option<&'a Entry> {
    if menu(g) {
        return Some(g);
    }
    if g.text("mode") != "reference" {
        return None;
    }
    let id = g.get("settings")?.text("referenced_mode");
    layout::by_id(root, id).ok().filter(|m| menu(m))
}

// Older Studio layouts use the original scale and opacity as part of
// their format fingerprint. Preserve slot identities before changing either.
pub(crate) fn before_appearance(p:&Profile,g:&Entry)->Result<Option<Profile>,String>{
    if g.text("mode")!="radial_menu" || native_ring(g){return Ok(None)}
    let rows=slots(g);
    if rows.windows(2).any(|w| w[0].0==w[1].0) || rows.iter().any(|(k,_)|*k>20){
        return Err("菜单项编号重复或超出范围".into());
    }
    let edits=rows.into_iter().map(|(k,e)|(e.key_start..e.span.start,
        format!(r#""touch_menu_button_{}" "#,wire_index(true,k)))).collect();
    change(p,edits).map(Some)
}
fn native_ring(g: &Entry) -> bool {
    if g.text("mode") != "radial_menu" { return false; }
    let Some(inputs) = g.get("inputs") else { return true; };
    if inputs.get("touch_menu_button_0").is_none() { return true; }
    let Some(settings) = g.get("settings") else { return true; };
    let Ok(n) = settings.text("touch_menu_button_count").parse::<usize>() else { return true; };
    // Old Studio generated 0..count-1, optionally followed by 20.
    !((1..=20).contains(&n) && settings.text("touch_menu_scale") == "55"
        && settings.text("touch_menu_opacity") == "85"
        && (0..n).all(|i|inputs.get(&format!("touch_menu_button_{i}")).is_some())
        && inputs.get(&format!("touch_menu_button_{n}")).is_none()
        && (settings.text("virtualmenu_center_bound") != "1" ||
            (n < 20 && inputs.get("touch_menu_button_20").is_some())))
}

fn wire_index(native: bool, slot: usize) -> usize {
    if native { (slot+1)%21 } else { slot }
}

pub(crate) fn slots(g: &Entry) -> Vec<(usize, &Entry)> {
    let mut slots: Vec<_> = g
        .get("inputs")
        .into_iter()
        .flat_map(|inputs| &inputs.children)
        .filter_map(|e| {
            Some((
                e.name
                    .strip_prefix("touch_menu_button_")?
                    .parse::<usize>()
                    .ok()?,
                e,
            ))
        })
        .collect();
    // Steam reserves radial slot zero for the centre. The editor keeps
    // zero-based outer rows and a trailing centre row for all row operations.
    if native_ring(g) {
        for (i, _) in &mut slots {
            *i = match *i { 0 => 20, 1..=20 => *i-1, other => other };
        }
    }
    slots.sort_by_key(|(i, _)| *i);
    slots
}

pub(crate) fn command(e: &Entry) -> Option<&str> {
    e.get("activators")?
        .children
        .iter()
        .filter_map(|a| a.get("bindings"))
        .flat_map(|l| l.all("binding"))
        .filter_map(|b| b.value.as_deref())
        .find(|raw| !crate::profile::placeholder(raw))
}

fn targets(e: &Entry, id: &str) -> bool {
    let value = e.value.as_deref().unwrap_or("");
    if e.name.eq_ignore_ascii_case("referenced_mode") && value == id {
        return true;
    }
    if e.name.eq_ignore_ascii_case("binding") {
        let mut parts = value.split(',').next().unwrap_or("").split_whitespace();
        let kind = parts.next().unwrap_or("");
        if (kind.eq_ignore_ascii_case("mode_shift") && parts.nth(1) == Some(id))
            || (kind.eq_ignore_ascii_case("controller_action")
                && parts
                    .next()
                    .is_some_and(|k| k.to_ascii_lowercase().contains("menu"))
                && parts.next() == Some(id))
        {
            return true;
        }
    }
    e.children.iter().any(|c| targets(c, id))
}

fn remove_menu(p: &Profile, root: &Entry, g: &Entry) -> Result<Profile, String> {
    let id = g.text("id");
    let mut edits = vec![(g.key_start..g.span.end, String::new())];
    let mut ids = vec![id];
    for other in root.all("group").filter(|e| e.text("id") != id) {
        if targets(other, id) {
            if other.text("mode") != "reference"
                || other
                    .get("settings")
                    .is_none_or(|s| s.text("referenced_mode") != id)
            {
                return Err("菜单仍被其他指令引用，请先解除关联".into());
            }
            let rid = other.text("id");
            layout::by_id(root, rid)?;
            if root.all("group").any(|s| targets(s, rid)) {
                return Err("菜单仍被其他指令引用，请先解除关联".into());
            }
            ids.push(rid);
            edits.push((other.key_start..other.span.end, String::new()));
        }
    }
    for pre in root.all("preset") {
        for link in pre.all("group_source_bindings").flat_map(|l| &l.children) {
            if !ids.contains(&link.name.as_str()) {
                continue;
            }
            // Never disconnect an active assignment, a mode shift, a layer or
            // an unknown link type as a side effect of deleting a menu.
            if !p
                .sets
                .iter()
                .any(|s| s.id == pre.text("id") && Some(&s.id) != p.layer.as_ref())
                || !link
                    .value
                    .as_deref()
                    .is_some_and(|s| s.split_whitespace().skip(1).eq(["inactive"]))
            {
                return Err("菜单仍在使用，请先解除所有输入关联".into());
            }
            edits.push((link.key_start..link.span.end, String::new()));
        }
    }
    change(p, edits)
}

impl Profile {
    pub fn menus(&self) -> Vec<(String, Vec<String>)> {
        let Ok(root) = read(&self.text) else {
            return vec![];
        };
        root.all("group")
            .filter(|g| menu(g))
            .map(|g| {
                let items = slots(g)
                    .into_iter()
                    .map(|(n, e)| {
                        let b = command(e)
                            .and_then(|s| s.split(',').next())
                            .filter(|s| !s.is_empty())
                            .unwrap_or("添加指令");
                        let number = if n == 20 {
                            "◎".to_owned()
                        } else {
                            n.saturating_add(1).to_string()
                        };
                        format!("{number}    {b}")
                    })
                    .collect();
                (title(g).into(), items)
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
        layout::preset(&root, self, set_idx)?;
        if matches!(action, "newmenu" | "vmrename")
            && (arg.trim().is_empty() || arg.len() > 512 || arg.chars().any(char::is_control))
        {
            return Err("请输入有效的菜单名称".into());
        }
        if action == "newmenu" {
            let kind = ["radial_menu", "touch_menu", "hotbar"]
                .get(idx)
                .ok_or("未知菜单类型")?;
            let id = next(&root, "group")?;
            let buttons = (0..4).map(|i| wire_index(idx==0,i))
                .map(|i| format!("\"touch_menu_button_{i}\" {{ \"activators\" {{}} }} "))
                .collect::<String>();
            let raw = format!(
                r#""group" {{ "id" "{id}" "mode" "{kind}" "name" {} "inputs" {{ {buttons} }} "settings" {{ "touch_menu_button_count" "4" "touch_menu_opacity" "85" "touch_menu_scale" "55" }} }}"#,
                quote(arg.trim())
            );
            return change(self, vec![append(&root, raw)]);
        }
        let g = root
            .all("group")
            .filter(|g| menu(g))
            .nth(idx)
            .ok_or("请选择虚拟菜单")?;
        let id = g.text("id");
        layout::by_id(&root, id)?;
        match action {
            "vmrename" => {
                let edit = if g.get("name").is_none()
                    && let Some(s) = g
                        .get("settings")
                        .filter(|s| s.get("virtual_menu_name").is_some())
                {
                    set(s, "virtual_menu_name", arg.trim())
                } else {
                    set(g, "name", arg.trim())
                };
                return change(self, vec![edit]);
            }
            "vmdel" => return remove_menu(self, &root, g),
            "vmto" => return self.link_menu(set_idx, arg, idx),
            "vmunlink" => {
                if self.linked_menu(set_idx, arg) != Some(idx) {
                    return Err("目标已变化，请重新选择".into());
                }
                return layout::Zone::source(src(arg)).select(self, set_idx, "disabled");
            }
            _ => {}
        }
        if g.all("inputs").count() > 1 || g.all("settings").count() > 1 {
            return Err("同名分组不唯一，已保留原布局".into());
        }
        let slots = slots(g);
        if slots.windows(2).any(|a| a[0].0 == a[1].0)
            || slots.iter().any(|(k, e)| *k > 20 || e.value.is_some())
        {
            return Err("菜单项编号不唯一或超出范围".into());
        }
        let mut edits = vec![];
        let setting = |key: &str, value: &str| -> Result<_, String> {
            match g.get("settings") {
                Some(s) if s.value.is_none() => Ok(set(s, key, value)),
                Some(_) => Err("缺少菜单信息".into()),
                None => Ok(append(
                    g,
                    format!("\"settings\" {{ {} {} }}", quote(key), quote(value)),
                )),
            }
        };
        let count = slots
            .iter()
            .filter(|(k, _)| *k < 20)
            .map(|(k, _)| k + 1)
            .max()
            .unwrap_or(0);
        let touch = matches!(g.text("mode"), "touch_menu" | "hotbar" | "hotbar_menu");
        let capacity = if touch { 16 } else { 20 };
        let declared = g
            .get("settings")
            .and_then(|s| s.text("touch_menu_button_count").parse::<usize>().ok());
        if action == "vmgrid" {
            if touch && j == 0 {
                return change(self, vec![setting("touch_menu_button_count", "0")?]);
            }
            if !touch || !TOUCH_SIZES.contains(&j) {
                return Err("请选择有效的触摸菜单格数".into());
            }
            for &(i, e) in &slots {
                if i >= j {
                    if !empty_slot(e) {
                        return Err("缩小菜单会移除指令，请先移动或清空多出的格子".into());
                    }
                    edits.push((e.key_start..e.span.end, String::new()));
                }
            }
            let missing = (0..j)
                .filter(|i| !slots.iter().any(|(n, _)| n == i))
                .map(slot_text)
                .collect::<Vec<_>>()
                .join("\n");
            if !missing.is_empty() {
                edits.push(match g.get("inputs") {
                    Some(inputs) if inputs.value.is_none() => append(inputs, missing),
                    Some(_) => return Err("菜单输入组不存在".into()),
                    None => append(g, format!("\"inputs\" {{ {missing} }}")),
                });
            }
            edits.push(setting("touch_menu_button_count", &j.to_string())?);
            return change(self, edits);
        }
        if matches!(action, "vmadd" | "vmcenter") {
            let center = action == "vmcenter";
            let n = if center {
                if g.text("mode") != "radial_menu" || slots.iter().any(|s| s.0 == 20) {
                    return Err("无法添加中心按钮".into());
                }
                20
            } else {
                (0..capacity)
                    .find(|k| !slots.iter().any(|s| s.0 == *k))
                    .ok_or(if touch {
                        "此菜单最多 16 格"
                    } else {
                        "最多可添加 20 个菜单项"
                    })?
            };
            let slot = slot_text(wire_index(native_ring(g),n));
            edits.push(match g.get("inputs") {
                Some(inputs) if inputs.value.is_none() => append(inputs, slot),
                Some(_) => return Err("菜单输入组不存在".into()),
                None => append(g, format!("\"inputs\" {{ {slot} }}")),
            });
            if center {
                edits.push(setting("virtualmenu_center_bound", "1")?)
            } else {
                let size = count.max(n + 1);
                if declared.is_none_or(|d| d != 0 && d < size) {
                    let size = if touch { grid_size(size) } else { size };
                    edits.push(setting("touch_menu_button_count", &size.to_string())?);
                }
            }
            return change(self, edits);
        }
        let &(slot, a) = slots.get(j).ok_or("请选择菜单按钮")?;
        match action {
            "vmremove" => {
                edits.push((a.key_start..a.span.end, String::new()));
                if slot == 20 {
                    edits.push(setting("virtualmenu_center_bound", "0")?);
                } else {
                    for &(k, b) in &slots {
                        if k > slot && k < 20 {
                            edits.push((
                                b.key_start..b.span.start,
                                format!("\"touch_menu_button_{}\" ", wire_index(native_ring(g), k - 1)),
                            ));
                        }
                    }
                    let size = count.saturating_sub(1);
                    if declared != Some(0) {
                        let size = if touch { grid_size(size) } else { size };
                        edits.push(setting("touch_menu_button_count", &size.to_string())?);
                    }
                }
            }
            "vmup" | "vmdown" | "vmswap" => {
                let k = if action=="vmswap" {
                    arg.parse::<usize>().ok().filter(|&v|v<slots.len()).ok_or("菜单项无效")?
                } else if action == "vmup" {
                    j.saturating_sub(1)
                } else {
                    (j + 1).min(slots.len() - 1)
                };
                if j != k {
                    if slot == 20 || slots[k].0 == 20 {
                        return Err("中心按钮不能与外圈项交换位置".into());
                    }
                    let b = slots[k].1;
                    edits.extend([
                        (a.span.clone(), self.text[b.span.clone()].into()),
                        (b.span.clone(), self.text[a.span.clone()].into()),
                    ]);
                }
            }
            "vmpick" => {
                let input = layout::Zone::Menu(id.into())
                    .node()
                    .child("inputs")
                    .child(&a.name);
                if let Some(acts) = a.get("activators") {
                    if let Some(act) = acts.get("Full_Press") {
                        if let Some(b) = act.get("bindings").and_then(|l| l.get("binding")) {
                            return change(
                                self,
                                vec![(b.span.clone(), retarget(&self.text[b.span.clone()], arg))],
                            );
                        }
                        return layout::Fire::Extra(input.child("activators").child("Full_Press"))
                            .bind(self, set_idx, arg, "");
                    }
                }
                return layout::Fire::New(input, "Full_Press".into()).bind(self, set_idx, arg, "");
            }
            _ => return Err("未知菜单操作".into()),
        }
        change(self, edits)
    }
}

mod hotbar;
mod radial;
pub(crate) use radial::{fire_default, steam_menus};

// Steam resolves references as it reads groups. A forward reference can
// invalidate the entire layout. Move only those wrappers, keeping all menu
// indices, IDs, modifier bindings, and unknown group fields intact.
pub(crate) fn ordered(text:&str)->Result<Option<String>,String>{
    if !text.contains("referenced_mode"){return Ok(None)}
    let root=read(text)?;
    let mut moved=Vec::new();
    for g in root.all("group").filter(|g|g.text("mode")=="reference"){
        if let Some(target)=resolve(&root,g) && target.key_start>g.key_start {
            moved.push(g.key_start..g.span.end);
        }
    }
    if moved.is_empty(){return Ok(None)}
    let mut out=String::with_capacity(text.len()+moved.len()*2);
    let mut start=0;
    for span in &moved {
        out.push_str(&text[start..span.start]);
        start=span.end;
    }
    let end=root.span.end-1;
    out.push_str(&text[start..end]);
    for span in moved {
        out.push('\n');
        out.push_str(&text[span]);
    }
    out.push('\n');
    out.push_str(&text[end..]);
    Ok(Some(out))
}

#[test]
fn steam_requires_definitions_before_references(){
    let src=r#""controller_mappings" {
        "group" { "id" "58" "mode" "reference" "settings" { "referenced_mode" "68" "unknown" "ok" } }
        "group" { "id" "68" "mode" "radial_menu" }
        "preset" { "group_source_bindings" { "58" "right_joystick active modeshift" } }
    }"#;
    let s=ordered(src).unwrap().unwrap();
    assert!(s.find("radial_menu")<s.find("reference"));
    assert!(s.contains("right_joystick active modeshift") && s.contains(r#""unknown" "ok""#));
    assert!(ordered(&s).unwrap().is_none());
}

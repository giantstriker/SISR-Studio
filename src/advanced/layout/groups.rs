//! Native source names and their input slots. Old spellings are matched in
//! place so that editing a shoulder button never adds a second alias.
use super::*;

pub(crate) const SOURCES: &[(&str, &str)] = &[
    ("button_diamond", "正面按键"),
    ("switch", "肩键、背键与其他按键"),
    ("dpad", "方向键"),
    ("left_trigger", "左扳机"),
    ("right_trigger", "右扳机"),
    ("joystick", "左摇杆"),
    ("right_joystick", "右摇杆"),
    ("gyro", "陀螺仪"),
    ("left_trackpad", "左触控板"),
    ("center_trackpad", "中触控板"),
    ("right_trackpad", "右触控板"),
    ("left_gyro", "左侧陀螺仪"),
];

pub(crate) fn source_key(name: &str) -> &str {
    src(name)
}

pub(crate) fn shiftable(source: &str) -> bool {
    matches!(
        src(source),
        "joystick"
            | "right_joystick"
            | "button_diamond"
            | "left_trigger"
            | "right_trigger"
            | "dpad"
            | "gyro"
            | "left_gyro"
            | "left_trackpad"
            | "right_trackpad"
            | "center_trackpad"
    )
}

pub(crate) fn menu_source(source: &str, kind: &str) -> bool {
    match src(source) {
        "left_trackpad" | "center_trackpad" | "right_trackpad" => true,
        "joystick" | "right_joystick" => true,
        // A shared menu is a reference. The picker only filters the main
        // gyro to touch menus. Creation has a narrower list (see below).
        "button_diamond" | "dpad" | "left_gyro" => matches!(
            kind,
            "radial_menu" | "hotbar" | "hotbar_menu" | "touch_menu"
        ),
        "gyro" => kind == "touch_menu",
        _ => false,
    }
}

pub(crate) fn can_create_menu(source: &str, kind: &str) -> bool {
    match src(source) {
        "button_diamond" | "dpad" => matches!(kind, "radial_menu" | "hotbar" | "hotbar_menu"),
        "left_gyro" => kind == "touch_menu",
        _ => menu_source(source, kind),
    }
}

pub(crate) const MODIFIERS: &[&str] = &[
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
    "左扳机软拉",
    "右扳机软拉",
    "菜单",
    "返回",
    "方向上",
    "方向下",
    "方向左",
    "方向右",
    "左背键",
    "右背键",
    "左触控板",
    "触控板",
    "中触控板",
    "左触控板触摸",
    "右触控板触摸",
    "中触控板触摸",
];

pub(crate) fn modes(source: &str) -> Vec<(&'static str, &'static str)> {
    let mut result = quick::quick_modes(source).to_vec();
    if result.is_empty() {
        result.push(("disabled", "关闭"));
    }
    let extra: &[(&str, &str)] = match source {
        "left_trigger" | "right_trigger" => &[("trigger", "扳机")],
        "button_diamond" => &[
            ("four_buttons", "四按键"),
            ("absolute_mouse", "作鼠标用"),
            ("dpad", "十字键"),
            ("joystick_move", "摇杆"),
            ("joystick_mouse", "摇杆鼠标"),
            ("scrollwheel", "滚轮"),
            ("mouse_region", "鼠标区域"),
        ],
        "switch" => &[("switches", "开关")],
        "dpad" => &[
            ("dpad", "十字键"),
            ("2dscroll", "方向性滑动"),
            ("joystick_mouse", "摇杆鼠标"),
            ("four_buttons", "四按键"),
            ("absolute_mouse", "作鼠标用"),
            ("mouse_joystick", "作摇杆用"),
            ("joystick_move", "摇杆"),
            ("joystick_camera", "摇杆视角"),
            ("scrollwheel", "滚轮"),
            ("mouse_region", "鼠标区域"),
            ("single_button", "单一按键"),
        ],
        "gyro" | "left_gyro" => &[
            ("gyro_to_mouse", "陀螺仪转鼠标"),
            ("gyro_to_joystick", "陀螺仪转摇杆视角"),
            ("gyro_to_camera_angles", "陀螺仪转相机角度"),
            ("mouse_region", "鼠标区域"),
            ("gyro_to_joystick_deflection", "陀螺仪转摇杆偏移"),
            ("dpad", "十字键"),
            ("2dscroll", "方向性滑动"),
            ("absolute_mouse", "作鼠标用"),
            ("mouse_joystick", "作摇杆用"),
            ("joystick_move", "摇杆"),
            ("joystick_camera", "摇杆视角"),
            ("joystick_mouse", "摇杆鼠标"),
        ],
        "joystick" | "right_joystick" => &[
            ("four_buttons", "四按键"),
            ("joystick_camera", "摇杆视角"),
            ("joystick_to_camera_angles", "摇杆转相机角度"),
            ("flickstick_to_camera_angles", "快速转向转相机角度"),
            ("2dscroll", "方向性滑动"),
        ],
        "left_trackpad" | "right_trackpad" | "center_trackpad" => &[
            ("relative_mouse", "相对鼠标"),
            ("joystick_camera", "摇杆视角"),
            ("joystick_mouse", "摇杆鼠标"),
            ("touchpad_to_camera_angles", "触控板转相机角度"),
            ("flickstick_to_camera_angles", "快速转向转相机角度"),
        ],
        _ => &[],
    };
    result.extend_from_slice(extra);
    if source == "left_gyro" {
        result.push(("scrollwheel", "滚轮"));
    }
    result
}

const DPAD: &[&str] = &["dpad_north", "dpad_south", "dpad_west", "dpad_east"];
const FACE: &[&str] = &["button_a", "button_b", "button_x", "button_y"];

pub(crate) fn inputs(source: &str, mode: &str) -> Vec<&'static str> {
    let mut keys = vec![];
    match mode {
        "four_buttons" | "buttons" => keys.extend_from_slice(FACE),
        "switches" => keys.extend_from_slice(&[
            "left_bumper",
            "right_bumper",
            "button_menu",
            "button_escape",
            "button_capture",
            "button_steam",
            "button_back_left",
            "button_back_right",
            "button_back_left_upper",
            "button_back_right_upper",
            "button_fn_left",
            "button_fn_right",
            "button_leftauxcapsense",
            "button_rightauxcapsense",
            "always_on_action",
            "button_macro0",
            "button_macro1",
            "button_macro2",
            "button_macro3",
            "button_macro4",
            "button_macro5",
            "button_macro6",
            "button_macro7",
            "button_macro1finger",
            "button_macro2finger",
        ]),
        "trigger" => keys.extend_from_slice(&["edge", "click", "trigger_analog"]),
        "dpad" => {
            keys.extend_from_slice(DPAD);
            keys.extend_from_slice(&[
                "dpad_northwest",
                "dpad_northeast",
                "dpad_southwest",
                "dpad_southeast",
            ]);
        }
        "2dscroll" => keys.extend_from_slice(DPAD),
        "scrollwheel" => keys.extend_from_slice(&[
            "scroll_clockwise",
            "scroll_counterclockwise",
            "scroll_wheel_list_0",
            "scroll_wheel_list_1",
            "scroll_wheel_list_2",
            "scroll_wheel_list_3",
            "scroll_wheel_list_4",
            "scroll_wheel_list_5",
            "scroll_wheel_list_6",
            "scroll_wheel_list_7",
            "scroll_wheel_list_8",
            "scroll_wheel_list_9",
        ]),
        "single_button" if !source.ends_with("trackpad") => keys.push("click"),
        _ => {}
    }
    if source.ends_with("trackpad") {
        keys.extend_from_slice(&["click", "touch", "doubletap"]);
    } else if matches!(source, "joystick" | "right_joystick") {
        keys.extend_from_slice(&["click", "touch"]);
    }
    if matches!(source, "joystick" | "right_joystick") || source.ends_with("trackpad") {
        if matches!(
            mode,
            "joystick_move"
                | "joystick_mouse"
                | "mouse_joystick"
                | "joystick_camera"
                | "flickstick"
                | "dpad"
                | "mouse_region"
                | "joystick_to_camera_angles"
                | "flickstick_to_camera_angles"
        ) {
            keys.push("edge");
        }
    }
    keys
}

fn refs(
    group: &Entry,
    source: &str,
    old: &str,
    p: &Profile,
    id: &str,
    edits: &mut Vec<super::super::Change>,
) {
    if group.name.eq_ignore_ascii_case("binding")
        && let Some(raw) = &group.value
        && raw
            .split(',')
            .next()
            .unwrap_or_default()
            .split_whitespace()
            .eq(["mode_shift", source, old])
    {
        edits.push((
            group.span.clone(),
            retarget(
                &p.text[group.span.clone()],
                &format!("mode_shift {source} {id}"),
            ),
        ));
    }
    for child in &group.children {
        refs(child, source, old, p, id, edits);
    }
}

fn shared(root: &Entry, id: &str) -> bool {
    root.all("preset")
        .flat_map(|p| p.all("group_source_bindings"))
        .flat_map(|l| &l.children)
        .filter(|l| l.name == id)
        .take(2)
        .count()
        > 1
}

// A shared shift needs an isolated modifier too. Repoint bindings in the
// private group, including secondary presses, without re-creating their timing.
fn detach(
    p: &Profile,
    root: &Entry,
    pre: &Entry,
    group: &Entry,
    shifted: Option<&str>,
) -> Result<Profile> {
    let links = unique(pre, "group_source_bindings")?.ok_or("没有输入组")?;
    let old = group.text("id");
    let first = next(root, "group")?;
    let mut id = first;
    let mut edits = vec![];
    let mut copy = |g: &Entry, mut changes: Vec<super::super::Change>, id: u32| -> Result<()> {
        let link = unique(links, g.text("id"))?.ok_or("输入组不存在")?;
        let id = id.to_string();
        let mut body = p.text[g.span.clone()].to_owned();
        changes.push(set(g, "id", &id));
        changes.sort_by_key(|e| std::cmp::Reverse(e.0.start));
        for (r, v) in changes {
            body.replace_range(r.start - g.span.start..r.end - g.span.start, &v);
        }
        edits.push((link.key_start..link.span.start, format!("{} ", quote(&id))));
        edits.push(append(root, format!("\"group\" {body}")));
        Ok(())
    };
    let mut rest = vec![];
    let target = id.to_string();
    let mut affected = vec![];
    if let Some(source) = shifted {
        for l in &links.children {
            let g = by_id(root, &l.name)?;
            let mut changes = vec![];
            refs(g, source, old, p, &target, &mut changes);
            if changes.is_empty() {
                continue;
            }
            if l.name == old {
                affected = changes;
            } else if menu(g) {
                return Err("该切换由共享菜单控制，请先解除关联".into());
            } else if shared(root, &l.name) {
                id = id.checked_add(1).ok_or("编号不足")?;
                copy(g, changes, id)?;
            } else {
                rest.extend(changes);
            }
        }
    }
    copy(group, affected, first)?;
    edits.extend(rest);
    change(p, edits)
}

impl Zone {
    pub(super) fn prepare(
        &self,
        p: &Profile,
        i: usize,
        root: &Entry,
        pre: &Entry,
    ) -> Result<Option<Profile>> {
        let Self::Source(source, shifted) = self else {
            return Ok(None);
        };
        let Some(g) = self.find(root, pre)? else {
            if *shifted {
                return Err("请先选择切换按键".into());
            }
            if source == "left_gyro" {
                return Err("请先选择行为".into());
            }
            return p.editable_group(i, source);
        };
        if menu(g) || g.text("mode") == "reference" {
            return Err("请从虚拟菜单编辑共享内容".into());
        }
        if !shared(root, g.text("id")) {
            return Ok(None);
        }
        detach(p, root, pre, g, shifted.then_some(source.as_str())).map(Some)
    }

    /// Change just the second behavior. A modifier may be a timed binding,
    /// so keep its activator, group ID and sibling commands whenever possible.
    pub(crate) fn retarget_shift(
        &self,
        p: &Profile,
        i: usize,
        mode: &str,
        menu_id: Option<&str>,
    ) -> Result<Profile> {
        let Self::Source(source, true) = self else {
            return Err("请选择要切换的区域".into());
        };
        if !shiftable(source)
            || mode == "disabled"
            || (menu_id.is_none() && !modes(source).iter().any(|m| m.0 == mode))
        {
            return Err("此输入不支持所选行为".into());
        }
        let tree = read(&p.text)?;
        let pre = preset(&tree, p, i)?;
        let old = self.find(&tree, pre)?.ok_or("请先选择切换按键")?;
        if let Some(id) = menu_id {
            let target = by_id(&tree, id)?;
            if !menu(target) || !menu_source(source, target.text("mode")) {
                return Err("请选择可用的菜单".into());
            }
            if crate::advanced::menus::resolve(&tree, old).is_some_and(|m| m.text("id") == id) {
                return Ok(p.clone());
            }
        } else if !menu(old) && old.text("mode") != "reference" {
            return self.select(p, i, mode);
        }
        // A direct menu belongs to the whole layout. Detach the link before
        // making a private reference, even if only one source uses it.
        let private = if menu(old) || shared(&tree, old.text("id")) {
            Some(detach(p, &tree, pre, old, Some(source))?)
        } else {
            None
        };
        let p = private.as_ref().unwrap_or(p);
        let tree = read(&p.text)?;
        let group = self
            .find(&tree, preset(&tree, p, i)?)?
            .ok_or("没有输入组")?;
        let mut edits = vec![];
        if menu(group) {
            let body = format!(
                r#"{{ "id" {} "mode" "reference" "settings" {{}} }}"#,
                quote(group.text("id"))
            );
            let wrapper = change(p, vec![(group.span.clone(), body)])?;
            return self.retarget_shift(&wrapper, i, mode, menu_id);
        }
        let settings = unique(group, "settings")?;
        if settings.is_some_and(|s| s.value.is_some()) {
            return Err("行为分组格式错误".into());
        }
        unique(group, "mode")?;
        let reference = settings
            .map(|s| unique(s, "referenced_mode"))
            .transpose()?
            .flatten();
        if let Some(id) = menu_id {
            edits.push(set(group, "mode", "reference"));
            edits.push(match settings {
                Some(s) => set(s, "referenced_mode", id),
                None => append(
                    group,
                    format!(r#""settings" {{ "referenced_mode" {} }}"#, quote(id)),
                ),
            });
            return change(p, edits);
        }
        if let Some(field) = reference {
            edits.push((field.key_start..field.span.end, String::new()));
        }
        edits.push(set(group, "mode", mode));
        change(p, edits)?.finish_behavior(i, source, mode, String::new(), true, true)
    }

    pub(crate) fn select(&self, p: &Profile, i: usize, mode: &str) -> Result<Profile> {
        let Self::Source(source, shifted) = self else {
            return Err("请选择输入组".into());
        };
        if !modes(source).iter().any(|m| m.0 == mode) {
            return Err("此输入不支持所选行为".into());
        }
        let root = read(&p.text)?;
        let pre = preset(&root, p, i)?;
        let active = self.find(&root, pre)?;
        if *shifted {
            if mode == "disabled" {
                return p.set_mode_shift(i, source, "", "");
            }
            let old = active.ok_or("请先选择切换按键")?;
            if old.text("mode") == mode {
                return Ok(p.clone());
            }
            if old.text("mode") == "reference" || menu(old) {
                return Err("请先解除此模式切换".into());
            }
            let private = self.prepare(p, i, &root, pre)?;
            let p = private.as_ref().unwrap_or(p);
            return p
                .clone()
                .finish_behavior(i, source, mode, String::new(), true, true);
        }
        if quick::quick_modes(source).iter().any(|m| m.0 == mode) {
            return p.set_quick_mode(i, source, mode);
        }
        if active.is_some_and(|g| g.text("mode") == mode) {
            return Ok(p.clone());
        }
        let Some(links) = unique(pre, "group_source_bindings")? else {
            if mode == "disabled" {
                return Ok(p.clone());
            }
            return self.select(
                &change(p, vec![append(pre, "\"group_source_bindings\" {}".into())])?,
                i,
                mode,
            );
        };
        if links.value.is_some() {
            return Err("无效的输入组列表".into());
        }
        let mut edits = vec![];
        if let Some(group) = active {
            edits.push(set(links, group.text("id"), &format!("{source} inactive")));
        }
        if mode != "disabled" {
            if let Some(link) = links.children.iter().find(|l| {
                quick::bound(l, source, "inactive", false)
                    && by_id(&root, &l.name).is_ok_and(|g| g.text("mode") == mode)
            }) {
                edits.push((link.span.clone(), quote(&format!("{source} active"))));
            } else {
                let id = next(&root, "group")?;
                edits.push(append(links, format!("\"{id}\" \"{source} active\"")));
                edits.push(append(
                    &root,
                    format!(
                        "\"group\" {{ \"id\" \"{id}\" \"mode\" {} \"inputs\" {{}} }}",
                        quote(mode)
                    ),
                ));
            }
        }
        change(p, edits)
    }
}

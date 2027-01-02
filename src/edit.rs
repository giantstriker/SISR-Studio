use crate::{
    profile::{Profile, active_key, source},
    vdf::{self, Entry, quote},
};
pub const TRIGGERS: [&str; 6] = [
    "Full_Press",
    "Double_Press",
    "Long_Press",
    "Start_Press",
    "release",
    "chord",
];
pub const LABELS: [&str; 6] = ["普通按压", "双击", "长按", "开始按压", "释放按压", "组合键"];
fn insert(p: &Profile, e: &Entry, t: &str) -> Result<Profile, String> {
    if e.value.is_some() {
        return Err("选中的字段不是分组".into());
    }
    let mut text = p.text.clone();
    text.insert_str(e.span.end - 1, &format!("\n{t}\n"));
    Profile::parse_selected(text, p.layer.as_deref())
}
impl Profile {
    pub fn clear_row(&self, set: usize, row: usize) -> Result<Self, String> {
        let span = &self.sets[set]
            .rows
            .get(row)
            .ok_or("请选择要移除的指令")?
            .span;
        self.replace(set, row, "key_press A")?;
        fn find<'a>(e: &'a Entry, s: &std::ops::Range<usize>) -> Option<&'a Entry> {
            if e.span == *s {
                Some(e)
            } else {
                e.children.iter().find_map(|c| find(c, s))
            }
        }
        let root = vdf::read(&self.text)?;
        let b = find(&root, span).ok_or("未找到指令")?;
        let mut t = self.text.clone();
        t.replace_range(b.key_start..span.end, "");
        Self::parse_selected(t, self.layer.as_deref())
    }
    pub fn add(&self, set: usize, name: &str, trigger: usize, cmd: &str) -> Result<Self, String> {
        let name = match name {
            "左摇杆" => "左摇杆按下",
            "右摇杆" => "右摇杆按下",
            "右触控板" => "触控板",
            _ => name,
        };
        let owner = if trigger == 0 && cmd.starts_with("mode_shift ") && crate::profile::shift_key(name).is_some() {
            "switch"
        } else { name };
        if let Some(next) = self.editable_group(set, owner)? {
            return next.add_prepared(set, name, trigger, cmd);
        }
        self.add_prepared(set, name, trigger, cmd)
    }
    fn add_prepared(
        &self,
        set: usize,
        name: &str,
        trigger: usize,
        cmd: &str,
    ) -> Result<Self, String> {
        let root = vdf::read(&self.text)?;
        let id = &self.sets.get(set).ok_or("操作集不存在")?.id;
        let preset = root
            .all("preset")
            .find(|p| p.text("id") == id)
            .ok_or("操作集不可用")?;
        let links = preset.get("group_source_bindings").ok_or("没有输入组")?;
        let typ = TRIGGERS.get(trigger).ok_or("请选择触发方式")?;
        let binding = format!("\"binding\" {}", crate::profile::binding_token(cmd));
        let mut act = format!("\"{typ}\" {{ \"bindings\" {{ {binding} }} \"settings\" {{ }} }}");
        if trigger == 5 {
            act = act.replace(
                "\"settings\" { }",
                "\"settings\" { \"gyro_ratchet_button_mask\" \"8\" }",
            );
        }
        let mode_shift = trigger == 0 && cmd.starts_with("mode_shift ");
        if mode_shift {
            // Steam's basicui template gives the shift command its own
            // non-interruptible press, independent of existing key timing.
            act = act.replace(
                "\"settings\" { }",
                "\"settings\" { \"interruptable\" \"0\" }",
            );
        }
        for link in &links.children {
            let mut parts = link.value.as_deref().unwrap_or("").split_whitespace();
            let group = parts.next().unwrap_or("");
            if parts.next() != Some("active") || parts.any(|w| w == "modeshift") {
                continue;
            }
            let Some(g) = root.all("group").find(|g| g.text("id") == link.name) else {
                continue;
            };
            let keys = &[
                "button_guide",
                "button_back_left",
                "button_back_right",
                "button_capture",
                "button_a",
                "button_b",
                "button_x",
                "button_y",
                "left_bumper",
                "right_bumper",
                "button_escape",
                "button_menu",
                "dpad_north",
                "dpad_south",
                "dpad_east",
                "dpad_west",
                "scroll_clockwise",
                "scroll_counterclockwise",
                "click",
                "edge",
                "touch",
            ];
            let key = if mode_shift && let Some(key) = crate::profile::shift_key(name) {
                if group != "switch" { continue; }
                Some(key)
            } else {
                if group == "switch" && crate::profile::shift_key(name).is_some() { continue; }
                g.get("inputs")
                .and_then(|inputs| {
                    inputs
                        .children
                        .iter()
                        .find(|i| {
                            active_key(group, g.text("mode"), &i.name)
                                && source(group, &i.name) == name
                        })
                        .map(|i| i.name.as_str())
                })
                .or_else(|| {
                    keys.iter().copied().find(|k| {
                        active_key(group, g.text("mode"), k)
                            && source(group, k) == name
                            && match *k {
                                "button_a" | "button_b" | "button_x" | "button_y" => {
                                    matches!(group,"button_diamond"|"dpad"|"joystick"|"right_joystick") || group.ends_with("trackpad")
                                }
                                "button_guide" | "button_back_left" | "button_back_right" | "button_capture" | "button_escape"
                                | "button_menu" | "left_bumper" | "right_bumper" => {
                                    group == "switch"
                                }
                                "touch" => group.contains("trackpad"),
                                "edge" => group.ends_with("_trigger"),
                                "click" => {
                                    group.contains("joystick")
                                        || group.contains("trackpad")
                                        || group.contains("trigger")
                                }
                                _ => {
                                    matches!(group, "dpad" | "gyro" | "button_diamond")
                                        || crate::stick::SOURCES.contains(&group)
                                        || group.ends_with("trackpad")
                                }
                            }
                    })
                })
            };
            let Some(key) = key else { continue };
            if root.all("preset").any(|p| {
                p.text("id") != id
                    && p.get("group_source_bindings")
                        .is_some_and(|l| l.get(&link.name).is_some())
            }) {
                return Err("当前输入组被多个操作集共享，无法独立写入".into());
            }
            let node = format!("\"activators\" {{ {act} }}");
            let button = format!("{} {{ {node} }}", quote(key));
            let Some(inputs) = g.get("inputs") else {
                return insert(self, g, &format!("\"inputs\" {{ {button} }}"));
            };
            let Some(input) = inputs.get(key) else {
                return insert(self, inputs, &button);
            };
            let Some(acts) = input.get("activators") else {
                return insert(self, input, &node);
            };
            if mode_shift {
                return insert(self, acts, &act);
            }
            let existing = acts.children.iter().find(|a| {
                (a.name.eq_ignore_ascii_case(typ)
                    || (trigger == 4 && a.name.eq_ignore_ascii_case("release_press")))
                    && !a.all("bindings").any(|list| {
                        list.all("binding").any(|b| {
                            b.value
                                .as_deref()
                                .is_some_and(|cmd| cmd.starts_with("mode_shift "))
                        })
                    })
            });
            if let Some(a) = existing {
                if let Some(list) = a.get("bindings") {
                    if cmd.starts_with("controller_action CHANGE_PRESET")
                        && list.all("binding").any(|b| {
                            b.value
                                .as_deref()
                                .unwrap_or("")
                                .starts_with("controller_action CHANGE_PRESET")
                        })
                    {
                        return Err("此时机已有切换操作集指令，请先移除旧指令".into());
                    }
                    return insert(self, list, &binding);
                }
                return insert(self, a, &format!("\"bindings\" {{ {binding} }}"));
            }

            return insert(self, acts, &act);
        }
        Err("当前操作集没有对应输入组".into())
    }
    pub fn pair(&self, from: usize, to: usize, name: &str) -> Result<Self, String> {
        if from == to {
            return Err("请选择另一个操作集".into());
        }
        let cmd = |i: usize| {
            self.sets
                .get(i)
                .and_then(|s| s.id.parse::<u32>().ok())
                .and_then(|n| n.checked_add(1))
                .map(|n| format!("controller_action CHANGE_PRESET {n} 0 0"))
                .ok_or("操作集编号无效")
        };
        self.add(from, name, 3, &cmd(to)?)?
            .add(to, name, 4, &cmd(from)?)
    }
}
#[test]
fn paired_and_extra() {
    let p = Profile::parse(include_str!("../examples/demo.vdf").into()).unwrap();
    let p = p.pair(0, 1, "下方键").unwrap();
    assert_eq!(p.sets[0].rows.len(), 5);
    assert_eq!(p.sets[1].rows.len(), 3);
    assert!(p.pair(0, 1, "下方键").is_err());
    let q = p.add(0, "下方键", 0, "key_press T").unwrap();
    assert_eq!(q.sets[0].rows[1].output, "键盘 · T");
    assert_eq!(q.clear_row(0, 1).unwrap().sets[0].rows.len(), 5);
}

#[test]
fn stick_axes_roundtrip() {
    let source = include_str!("../examples/demo.vdf");
    let mut p = Profile::parse(source.into()).unwrap();
    for name in crate::stick::DIRECTIONS {
        p = p.add(0, name, 0, "key_press W").unwrap();
    }
    assert_eq!(p.text.matches("\"mode\" \"dpad\"").count(), 2);
    let mut p = Profile::parse(p.text).unwrap();
    for n in crate::stick::DIRECTIONS {
        assert_eq!(p.sets[0].rows.iter().filter(|b| b.source == n).count(), 1);
    }
    p = p.add(0, "左摇杆按下", 0, "key_press Q").unwrap();
    assert!(p.sets[0].rows.iter().any(|b| b.source == "左摇杆按下"));
    assert_eq!(p.sets[1].rows.len(), 2);
    let p = p.pair(0, 1, "右摇杆下").unwrap();
    assert!(
        p.sets[1]
            .rows
            .iter()
            .any(|b| b.source == "右摇杆下" && b.trigger == "释放按压")
    );
}
#[test]
fn shared_stick_is_private_after_edit() {
    let demo=include_str!("../examples/demo.vdf").replace("\"group_source_bindings\" {",r#""group_source_bindings" { "17" "joystick active" "#).replacen("\"preset\"",r#""group" {"id" "17" "mode" "joystick_move" "settings" { "mystery" "保持" } "inputs" {"click" {"activators" {"Full_Press" {"bindings" {"binding" "key_press Q, , "}}}}}} "preset""#,1);
    let p = Profile::parse(demo)
        .unwrap()
        .add(0, "左摇杆上", 0, "key_press W")
        .unwrap();
    assert_eq!(p.describe_group(0, "左摇杆上").unwrap().1, "dpad");
    assert_eq!(
        p.describe_group(1, "左摇杆按下").unwrap().1,
        "joystick_move"
    );
    assert_eq!(p.text.matches("保持").count(), 2);
    assert!(
        p.sets
            .iter()
            .all(|s| s.rows.iter().any(|r| r.source == "左摇杆按下"))
    );
}

#[test]
fn physical_grips_and_capture_keep_their_own_steam_keys_on_xbox_layouts() {
    let src = r#""controller_mappings" {
        "controller_type" "controller_xbox360" "preset" { "id" "0" "name" "Main" }
        "untouched" "keep me"
    }"#;
    let mut p = Profile::parse(src.to_owned()).unwrap();
    for (name, key, bind) in [
        ("PS / HOME", "button_guide", "xinput_button A"),
        ("截屏键", "button_capture", "key_press F12"),
        ("左背键", "button_back_left", "key_press TAB"),
        ("右背键", "button_back_right", "xinput_button X"),
    ] {
        p = p.add(0, name, 0, bind).unwrap();
        assert!(p.text.contains(key) && p.text.contains(bind));
    }
    for model in ["controller_ps5", "controller_switch2_pro", "controller_switch_pro"] {
        let copy = crate::catalog::physical_layout(&p.text,model).unwrap();
        let other = Profile::parse(copy).unwrap();
        for name in ["PS / HOME", "左背键", "右背键", "截屏键"] {
            assert_eq!(other.sets[0].rows.iter().filter(|row|row.source == name).count(), 1);
        }
        assert!(other.text.contains("keep me"));
    }
}

#[test]
fn assign_to_empty_set_preserves_center_and_switches() {
    let empty = r#""controller_mappings" { "version" "3" "preset" {"id" "0" "name" "Main"} }"#;
    let mut p = Profile::parse(empty.into()).unwrap();
    for key in [
        "下方键",
        "左肩键",
        "方向左",
        "左扳机",
        "右扳机",
        "左摇杆按下",
        "右摇杆按下",
        "左触控板触摸",
        "右触控板触摸",
        "触控板",
    ] {
        p = p.add(0, key, 0, "key_press Q").unwrap();
        assert!(p.sets[0].rows.iter().any(|b| b.source == key));
    }
    assert_eq!(p.describe_group(0, "右摇杆下").unwrap().1, "joystick_move");
    let p = p.add(0, "右摇杆上", 0, "key_press W").unwrap();
    assert_eq!(p.describe_group(0, "右摇杆下").unwrap().1, "dpad");
    assert_eq!(
        p.describe_group(0, "左摇杆按下").unwrap().1,
        "joystick_move"
    );
    assert_eq!(p.sets[0].rows.len(), 11);
}
#[test]
fn center_trackpad_is_not_duplicated() {
    let mut p = Profile::parse(
        r#""controller_mappings" {"group" {"id" "9" "mode" "absolute_mouse" "inputs" {}}
    "preset" {"id" "0" "name" "Main" "group_source_bindings" {"9" "center_trackpad active"}}}"#
            .into(),
    )
    .unwrap();
    for key in ["中触控板触摸", "中触控板"] {
        p = p.add(0, key, 0, "key_press M").unwrap();
    }
    assert!(!p.text.contains("right_trackpad active"));
    assert_eq!(p.describe_group(0, "中触控板").unwrap().1, "absolute_mouse");
    assert!(p.describe_group(0, "触控板").is_none());
    assert_eq!(p.sets[0].rows.len(), 2);
}

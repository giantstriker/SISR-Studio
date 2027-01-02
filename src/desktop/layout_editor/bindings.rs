use super::*;

pub(super) fn trigger_label(key: &str) -> String {
    let name = match key.to_ascii_lowercase().as_str() {
        "release_press" => "释放按压",
        "hold_press" => "长按",
        _ => layout::ACTS
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map_or(key, |a| a.1),
    };
    tr(name)
}

fn controls(nodes: &[(Node, &Entry)], index: usize) -> Vec<Button> {
    let mut buttons = vec![];
    for (text, i) in [("↑", index.checked_sub(1)), ("↓", index.checked_add(1))] {
        if let Some(other) = i.and_then(|j| nodes.get(j)) {
            if other.1.value.as_deref().is_some_and(locked) || protected(other.1) {
                continue;
            }
            buttons.push(Button::new(
                text,
                Op::Modify(Edit::Move(nodes[index].0.clone(), other.0.clone())),
            ));
        }
    }
    buttons
}

pub(super) fn locked(raw: &str) -> bool {
    let mut parts = raw.split(',').next().unwrap_or_default().split_whitespace();
    match parts.next().map(str::to_ascii_lowercase).as_deref() {
        Some("mode_shift") => true,
        Some("controller_action") => parts
            .next()
            .is_some_and(|s| s.split('_').any(|word| word.eq_ignore_ascii_case("layer"))),
        _ => false,
    }
}
fn protected(e: &Entry) -> bool {
    e.get("bindings").is_some_and(|list| {
        list.all("binding")
            .any(|b| b.value.as_deref().is_some_and(locked))
    })
}

pub(super) fn caption(node: &Node, u: &Studio) -> String {
    let source = if let Zone::Source(s, _) = &node.zone {
        s.as_str()
    } else {
        ""
    };
    pages::input_label(u, source, node.key())
}

impl Context<'_> {
    pub(super) fn input(&self, l: &mut List, n: &Node) {
        l.header(
            caption(n, self.u),
            tr("每条按法独立设置。相同按法可添加多次，同时触发的指令放在同一条内。"),
        );
        l.tabs
            .push(Button::to("添加按法", Page::Add(n.clone())).highlight());
        for (key, on) in [("activators", true), ("disabled_activators", false)] {
            let list = n.child(key);
            let Some(a) = self.get(&list) else { continue };
            let acts = row_paths(&list, a)
                .filter(|(_, e)| e.value.is_none())
                .collect::<Vec<_>>();
            for (index, (path, e)) in acts.iter().enumerate() {
                let mut name = trigger_label(&e.name);
                if path.pos() != 0 {
                    name.push_str(&format!("  #{}", path.pos() + 1));
                }
                let note = e
                    .get("bindings")
                    .map(|b| {
                        crate::profile::real_bindings(b)
                            .filter_map(|x| x.value.as_deref())
                            .filter(|s| !crate::profile::placeholder(s))
                            .map(|raw| raw.split(',').next().unwrap_or("").trim())
                            .take(5)
                            .collect::<Vec<_>>()
                            .join("  +  ")
                    })
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| tr("未绑定"));
                if !on {
                    name = format!("{name}   ·   {}", tr("未激活"));
                }
                let mut buttons = vec![Button::to("编辑", Page::Press(path.clone()))];
                if !protected(e) {
                    buttons.extend(controls(&acts, index));
                    buttons.push(Button::new(
                        tr(if on { "禁用" } else { "启用" }),
                        Op::Modify(Edit::Enable(path.clone(), !on)),
                    ));
                    buttons.push(Button::delete(
                        "删除此按法及其全部指令？",
                        Edit::Delete(path.clone()),
                    ));
                }
                l.row(name, note, buttons);
            }
        }
        if l.rows.is_empty() {
            for &(key, _) in layout::ACTS {
                self.new_press(l, n, key);
            }
        }
    }

    fn new_press(&self, l: &mut List, n: &Node, key: &str) {
        let fire = Fire::New(n.clone(), key.into());
        l.row(
            trigger_label(key),
            key,
            vec![
                Button::new(tr("选择指令"), Op::Pick(fire.clone())),
                Button::to("更多指令", Page::More(fire)),
            ],
        );
    }

    pub(super) fn press_type(&self, l: &mut List, n: &Node, change: bool) {
        l.header(
            tr(if change {
                "更改按法"
            } else {
                "添加按法"
            }),
            tr(if change {
                "保留此按法下的指令、延迟和其他设置。"
            } else {
                "选好指令后才创建按法。取消选择不会写入空指令。"
            }),
        );
        for &(key, _) in layout::ACTS {
            if change {
                let op = Op::Then(
                    Edit::Retime(n.clone(), key.into()),
                    Page::Input(n.parent().parent()),
                );
                let b = if n.key().eq_ignore_ascii_case(key) {
                    Button::new(tr("当前按法"), Op::Back).highlight()
                } else {
                    Button::new(tr("选择"), op)
                };
                l.row(trigger_label(key), key, vec![b]);
            } else {
                self.new_press(l, n, key);
            }
        }
    }

    pub(super) fn press(&self, l: &mut List, n: &Node) -> Result<()> {
        let act = self.get(n).ok_or("没有触发器")?;
        let input = n.parent().parent();
        l.header(
            format!(
                "{}   ·   {}",
                caption(&input, self.u),
                trigger_label(n.key())
            ),
            tr("本条按法的触发设置只作用于下列指令。"),
        );
        l.tabs
            .push(Button::to("触发设置", Page::Settings(n.clone())).highlight());
        if !protected(act) && n.parent().key() == "activators" {
            l.tabs
                .push(Button::to("更改按法", Page::ChangePress(n.clone())));
        }
        let add = Fire::Extra(n.clone());
        l.tabs
            .push(Button::new(tr("同时触发"), Op::Pick(add.clone())));
        l.tabs.push(Button::to("更多指令", Page::More(add)));
        let list = n.child("bindings");
        if let Some(b) = self.get(&list) {
            let bindings = row_paths(&list, b)
                .filter(|(_, e)| e.name.eq_ignore_ascii_case("binding") && e.value.is_some())
                .collect::<Vec<_>>();
            for (idx, (path, e)) in bindings.iter().enumerate() {
                let raw = e.value.as_deref().unwrap_or("");
                let mut parts = raw.split(',').map(str::trim);
                let cmd = parts.next().unwrap_or("");
                let name = parts.next().unwrap_or("");
                let mut buttons = vec![];
                if !locked(raw) {
                    buttons.push(Button::new(
                        tr("更换"),
                        Op::Pick(Fire::Replace(path.clone())),
                    ));
                    buttons.push(Button::to("详情", Page::Binding(path.clone())));
                    buttons.extend(controls(&bindings, idx));
                    buttons.push(Button::delete("移除这条指令？", Edit::Delete(path.clone())));
                }
                let title = if crate::profile::placeholder(raw) {
                    tr("添加指令")
                } else if !name.is_empty() {
                    name.into()
                } else {
                    cmd.into()
                };
                let note = if locked(raw) {
                    tr("由模式切换或已有操作集层管理")
                } else if name.is_empty() {
                    parts.next().unwrap_or("").into()
                } else {
                    cmd.into()
                };
                l.row(title, note, buttons);
            }
        }
        Ok(())
    }
    pub(super) fn binding(&self, l: &mut List, n: &Node, appearance: bool) -> Result<()> {
        let raw = self.value(n).ok_or("未找到绑定")?;
        let mut parts = raw.split(',').map(str::trim);
        let cmd = parts.next().unwrap_or("");
        let target = Fire::Replace(n.clone());
        if appearance {
            l.header(tr("外观"), tr("修改按键请返回菜单，点击「编辑」。"));
        } else {
            l.header(tr("指令详情"), cmd);
            l.tabs.push(Button::new(tr("选择指令"), Op::Pick(target.clone())).highlight());
            l.tabs.push(Button::to("更多指令", Page::More(target.clone())));
        }
        for (i, label) in [(1, "显示名"), (2, "图标文件名")] {
            let value = parts.next().unwrap_or("");
            let mut controls = vec![Button::new(
                tr("编辑"),
                Op::Prompt(Ask::Meta(n.clone(), i), tr(label), value.into()),
            )];
            if i == 2 {
                controls.push(Button::to("选择图标", Page::Icons(n.clone())).highlight());
            }
            if !value.is_empty() {
                controls.push(Button::new(
                    tr("清除"),
                    Op::Modify(Edit::Put(n.clone(), layout::component(raw, i, "")?)),
                ));
            }
            l.row(
                tr(label),
                if value.is_empty() {
                    tr("未设置")
                } else {
                    value.into()
                },
                controls,
            );
        }
        if matches!(n.zone, Zone::Menu(_)) {
            let colors=parts.next().unwrap_or("");
            let mut buttons=Vec::new();
            for (name,hex,rgb) in [("白","#F1F6FF",[241,246,255]),("绿","#00AD3D",[0,173,61]),("蓝","#55C8FF",[85,200,255]),("金","#FFB547",[255,181,71]),("红","#FF656A",[255,101,106]),("紫","#C995FF",[201,149,255])] {
                let bg=crate::menu_hud::colors(colors).map_or(0x232323,|c|c[0]);
                let value=format!("#{bg:06X} {hex}");
                buttons.push(extra::with_color(Button::new(name,Op::Modify(Edit::Put(n.clone(),layout::component(raw,3,&value)?))),rgb));
            }
            l.row(tr("图标配色"),tr("Studio 使用透明背景，只显示图标颜色"),buttons);
            let mut custom=vec![Button::new(tr("自定义"),Op::Prompt(Ask::Meta(n.clone(),3),"背景色 图标色 · #232323 #00AD3D".into(), colors.into()))];
            if !colors.is_empty(){custom.push(Button::new(tr("清除"),Op::Modify(Edit::Put(n.clone(),layout::component(raw,3,"")?))));}
            l.row(tr("Steam 背景色和图标色"),if colors.is_empty(){tr("跟随主题")}else{colors.into()},custom);
        }
        if appearance { return Ok(()); }
        if let Some(camera) = camera::Camera::parse(raw) {
            l.link(tr("视角参数"), cmd, Page::Camera(target, camera));
        } else if let Some(light) = extra::Light::parse(raw) {
            l.link(tr("手柄灯光"), cmd, Page::Light(target, light));
        }
        if let Some((kind, x, y, restore)) = picker::mouse_parameters(cmd) {
            let label = if kind == picker::MOUSE_POSITION {
                "移动至指定位置 (X, Y)"
            } else {
                "按像素量移动 (ΔX, ΔY)"
            };
            l.row(
                tr(label),
                format!("{x}, {y}"),
                vec![Button::new(
                    tr("编辑"),
                    Op::Prompt(Ask::RawBinding(n.clone()), tr(label), format!("{x}, {y}")),
                )],
            );
            if kind == picker::MOUSE_POSITION {
                let buttons = [("未设置", None), ("关", Some(false)), ("开", Some(true))]
                    .into_iter()
                    .map(|(label, value)| {
                        let command = picker::mouse_command(kind, x, y, value);
                        let b = Button::new(
                            tr(label),
                            Op::Modify(Edit::Bind(Fire::Replace(n.clone()), command)),
                        );
                        if value == restore { b.highlight() } else { b }
                    })
                    .collect();
                l.row(tr("结束后返回原位"), "", buttons);
            }
        }
        let tokens = cmd.split_whitespace().collect::<Vec<_>>();
        if let ["controller_action", action, id, a, b] = tokens.as_slice()
            && action.eq_ignore_ascii_case("change_preset")
        {
            for (index, label) in ["播放提示音", "显示通知"].iter().enumerate() {
                let mut flags = [*a, *b];
                let active = flags[index] == "1";
                flags[index] = if active { "0" } else { "1" };
                let next = format!("controller_action {action} {id} {} {}", flags[0], flags[1]);
                let mut button = Button::new(
                    tr(if active { "开" } else { "关" }),
                    Op::Modify(Edit::Bind(Fire::Replace(n.clone()), next)),
                );
                if active {
                    button = button.highlight();
                }
                l.row(tr(label), tr("切换操作集"), vec![button]);
            }
        }
        Ok(())
    }
    pub(super) fn more(&self, l: &mut List, fire: &Fire) {
        l.header(tr("更多指令"), tr("按当前游戏声明的动作或系统功能绑定。"));
        l.tabs
            .push(Button::new(tr("选择按键"), Op::Pick(fire.clone())));
        l.tabs
            .push(Button::to("切换操作集", Page::SetTargets(fire.clone())));
        if !layout::game_actions(self.root, self.pre).is_empty() {
            l.tabs
                .push(Button::to("游戏动作", Page::GameActions(fire.clone())).highlight());
        }
        extra::links(self, l, fire);
        camera::Camera::choices(self, l, fire);
        for (label, cmd) in picker::SYSTEM
            .into_iter()
            .chain([
                ("提高亮度", "controller_action brightness_up"),
                ("降低亮度", "controller_action brightness_down"),
                ("关闭手柄", "controller_action controller_poweroff"),
                ("系统键", "controller_action system_key_1"),
                ("启用屏幕阅读器", "controller_action sr_enable"),
                ("关闭屏幕阅读器", "controller_action sr_disable"),
                ("切换朗读模式", "controller_action sr_toggle_mode"),
                ("停止朗读", "controller_action sr_stop_talk"),
                ("朗读上一项", "controller_action sr_prev_item"),
                ("朗读下一项", "controller_action sr_next_item"),
                ("朗读上一个词", "controller_action sr_prev_word"),
                ("朗读下一个词", "controller_action sr_next_word"),
                ("朗读上一个标题", "controller_action sr_prev_heading"),
                ("朗读下一个标题", "controller_action sr_next_heading"),
                ("朗读上一个地标", "controller_action sr_prev_landmark"),
                ("朗读下一个地标", "controller_action sr_next_landmark"),
                ("空指令", "controller_action empty_binding"),
            ])
            .filter(|(_, cmd)| *cmd != picker::PLAYER_NUMBER)
        {
            l.row(
                tr(label),
                cmd,
                vec![Button::new(
                    tr("选择"),
                    Op::Modify(Edit::Bind(fire.clone(), cmd.into())),
                )],
            );
        }
    }

    pub(super) fn targets(&self, l: &mut List, fire: &Fire) {
        l.header(tr("切换操作集"), tr("选择当前布局中的目标操作集。"));
        for set in self.p.sets.iter().take(self.p.base_set_count()) {
            if let Some(id) = set.id.parse::<u32>().ok().and_then(|n| n.checked_add(1)) {
                let cmd = format!("controller_action CHANGE_PRESET {id} 0 0");
                l.row(
                    crate::i18n::set_title(&set.title),
                    format!("#{}", set.id),
                    vec![Button::new(
                        tr("选择"),
                        Op::Modify(Edit::Bind(fire.clone(), cmd)),
                    )],
                );
            }
        }
    }

    pub(super) fn game_commands(&self, l: &mut List, fire: &Fire) {
        l.header(tr("游戏动作"), tr("仅列出此操作集内由游戏提供的动作。"));
        for action in layout::game_actions(self.root, self.pre) {
            let cmd = action.command();
            l.row(
                action.label,
                &cmd,
                vec![Button::new(
                    tr("选择"),
                    Op::Modify(Edit::Bind(fire.clone(), cmd.clone())),
                )],
            );
        }
    }

    pub(super) fn analog(&self, l: &mut List, z: &Zone) {
        let source = if let Zone::Source(s, _) = z {
            s.as_str()
        } else {
            return;
        };
        l.header(tr("游戏动作"), tr("只修改此输入在当前操作集中的模拟动作。"));
        let current = self.value(&z.node().child("gameactions").child(self.pre.text("name")));
        if let Some(raw) = current {
            l.row(
                tr("当前动作"),
                raw,
                vec![Button::delete(
                    "解除当前游戏动作关联？",
                    Edit::Route(z.clone(), None),
                )],
            );
        }
        for action in layout::game_actions(self.root, self.pre) {
            if action.kind == "Button"
                || (action.kind == "AnalogTrigger") != source.ends_with("_trigger")
            {
                continue;
            }
            let b = Button::new(
                tr("选择"),
                Op::Modify(Edit::Route(z.clone(), Some(action.clone()))),
            );
            l.row(
                action.label,
                format!("{}   ·   {}", action.key, action.mode),
                vec![if current == Some(action.key.as_str()) {
                    b.highlight()
                } else {
                    b
                }],
            );
        }
    }
}

#[test]
fn player_number_is_editable_but_layers_remain_protected() {
    assert!(!locked(
        "controller_action change_player_number 4, player, icon.png"
    ));
    for raw in [
        "mode_shift x",
        "controller_action hold_layer 1 0 0",
        "controller_action ADD_LAYER 2 0 1",
        "controller_action remove_actionset_layer 2",
    ] {
        assert!(locked(raw), "{raw}");
    }
}

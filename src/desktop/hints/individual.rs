use super::*;

fn physical(name: &str) -> HelpCard {
    if name == "PS / HOME" {
        return card("PS / HOME 键独立映射",
            "点击后在右侧选择指令。使用时按手柄上的 PS 或 HOME 键，不用按 Fn。",
            "GIH 自动借用空闲的左 Fn 或右 Fn。两侧都已占用时，不会覆盖已有映射。",
            "应用到 Steam 后生效。切回直连或 HidHide 后，PS / HOME 键恢复原用途。");
    }
    let tip = match name {
        "下方键" => "面键下方的按键，常用来跳跃。可把轻按设为跳跃、长按设为翻越。",
        "右方键" => "面键右侧的按键，常用来取消或闪避。可把双击单独设为翻滚。",
        "左方键" => "面键左侧的按键，可把点按设为装填、长按设为互动。",
        "上方键" => "面键顶部的按键，可把点按设为切换武器、长按设为收起武器。",
        "方向上" => "按十字键上沿时执行。可用于向上选项或使用快捷道具。",
        "方向下" => "按十字键下沿时执行。可用于向下选项或切换消耗品。",
        "方向左" => "按十字键左侧时执行。可设为上一件装备。",
        "方向右" => "按十字键右侧时执行。可设为下一件装备。",
        "左肩键" => "左扳机上方的肩键。可用来格挡，也可按住它临时改变右摇杆的用途。",
        "右肩键" => "右扳机上方的肩键。可设为攻击，或在模式切换中指定为打开轮盘的激活键。",
        "左扳机" => "轻扣和扣到底可以分别设置，例如轻扣瞄准、到底放大。用扳机指令调整行程。",
        "右扳机" => "可保留油门的连续行程，也可设置扣到底才执行的开火指令。",
        "左摇杆按下" => "垂直按下左摇杆（L3）时执行，例如冲刺。推杆移动单独设置。",
        "右摇杆按下" => "垂直按下右摇杆（R3）时执行，例如锁定目标。转动视角单独设置。",
        "返回" => "设置返回或分享位置的按键，例如打开地图。",
        "菜单" => "设置菜单或选项位置的按键，例如暂停游戏。",
        "主键" => "手柄中央的系统键。Steam 可能优先处理它。",
        "中触控板" => "把整块触控板作为一个连续区域使用，适合大范围滑动。",
        "左触控板" => "选择左侧触控区，可用滑动方向选武器或道具。",
        "触控板" | "右触控板" => "选择右侧触控区，可用于滑动视角或按位置选取菜单项。",
        "陀螺仪" => "转动手柄控制视角。可选鼠标、摇杆等输出，并指定何时开始响应。",
        _ if name.starts_with("左摇杆") || name.starts_with("右摇杆") => {
            return card(
                name,
                &format!(
                    "向{}推{}时的输入。使用十字键行为可单独绑定这个方向。",
                    name.chars().last().unwrap(),
                    name.chars().take(3).collect::<String>()
                ),
                "改变摇杆行为会影响整个摇杆的移动。按下摇杆另设。",
                "应用到 Steam 后生效。",
            );
        }
        _ => {
            return card(
                name,
                &format!("打开「{name}」的输入设置，选择按法和对应的输出指令。"),
                "编辑当前操作集中的这个输入。",
                "应用到 Steam 后生效。",
            );
        }
    };
    card(
        name,
        tip,
        "在当前操作集中编辑此按键。",
        "应用到 Steam 后生效。",
    )
}

pub(super) fn explain(u: &Studio, t: &Tile, op: &str, v: &str) -> Option<HelpCard> {
    let input = u.get_input_name();
    let label = t.label.as_str().trim();
    let name = if label.is_empty() { v } else { label };
    let scope = "仅编辑当前操作集。";
    let apply = "应用到 Steam 后生效。";
    let region = |key: &str| {
        crate::advanced::layout::SOURCES
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, s)| *s)
            .unwrap_or("当前区域")
    };
    Some(match op {
        "qpad" => physical("左触控板"),
        "qcenter" => physical("中触控板"),
        "keys" => card(
            name,
            match v {
                "0" => "选择键盘上的字母、数字或功能键。游戏中要用键盘快捷键时选这里。",
                "1" => "选择鼠标的按键和滚轮动作，例如右键瞄准。",
                "2" => "选择虚拟手柄要发出的按键，例如把肩键改为跳跃键。",
                _ => "选择独立小键盘上的数字及运算符，区别于键盘顶部数字行。",
            },
            "只切换可选指令的类别。",
            "选择具体按键后才会修改映射。",
        ),
        "vmto" => card(
            region(v),
            &format!("使用{}操作这份虚拟菜单。", region(v)),
            "改变整组普通输入的行为。",
            apply,
        ),
        "qslot" | "qremove" => {
            let n = v.parse::<usize>().ok()? + 1;
            card(
                &format!("菜单项 {n}"),
                &if op == "qslot" {
                    format!("编辑第 {n} 项的指令，当前显示为「{name}」。")
                } else {
                    format!("从菜单中移除第 {n} 项，确认前请核对位置。")
                },
                "所有引用这个菜单的输入都会看到改动。",
                apply,
            )
        }
        "modifier" => card(
            name,
            &format!("将「{name}」设为组合键条件。先按住它，再按当前输入。"),
            scope,
            apply,
        ),
        "shift" if v.starts_with("input:") || v.starts_with("open:") || v.starts_with("area:") => {
            let mut parts = v.split(':').skip(1);
            let area = region(parts.next()?);
            let dir = match parts.next() {
                Some("1") => "上方",
                Some("2") => "下方",
                Some("3") => "左侧",
                Some("4") => "右侧",
                _ => "",
            };
            card(
                area,
                &format!("设置按住激活键时，{area}{dir}使用的映射。"),
                "松开后恢复普通映射。",
                apply,
            )
        }
        "pad" => physical(crate::pads::NAMES.get(v.parse::<usize>().ok()?)?),
        "hold" => card("按住按键打开虚拟菜单","在手柄图上点选激活键，再选用哪个摇杆或触控板操作菜单。","普通映射保留，松开激活键后恢复。","在顶部的虚拟菜单中编辑菜单项。"),
        "source" | "hot" | "qinput" | "qbind" => physical(v),
        "gyrodir" => card(
            name,
            &format!("设置陀螺仪模拟十字键向{v}时发出的指令。"),
            "其余三个体感方向分别设置。",
            apply,
        ),
        "bind" | "row" => card(
            name,
            &format!("打开「{input}」的这条映射，查看或替换「{name}」。"),
            "同一按键的其他按法保留。",
            apply,
        ),
        "key" => card(
            name,
            &format!("让「{input}」输出「{name}」。请按游戏内的按键设置选择。"),
            "修改正在编辑的指令。",
            apply,
        ),
        "picktab" => card(
            name,
            match v {
                "0" => "选择游戏接收到的手柄按键，例如 A 或右肩键。",
                "1" => "按键盘布局选字母、数字或功能键。",
                "2" => "选择独立数字小键盘上的按键，与字母上方的数字行分开。",
                "3" => "选择鼠标左右键、中键或滚轮等操作。",
                "4" => "指定要切换到的操作集，例如从步行切到驾驶。",
                _ => "选择系统操作或视角控制指令。",
            },
            "切换分类会保留当前编辑的输入。",
            "选中具体指令后再应用。",
        ),
        "qnew" | "newmenu" => {
            return action_help(
                *["le:ring-guide", "le:grid-guide", "le:bar-guide"]
                    .get(v.parse::<usize>().ok()?)?,
            );
        }
        "qbehavior" if super::super::behavior::source(&input).is_none() => card(
            name,
            match super::super::behavior::menu_input(&input)? {
                "dpad" => "选择十字键整组的输出行为。选「十字键」恢复方向映射，也可创建或关联径向菜单、快捷栏。",
                "button_diamond" => "选择四个面键的输出行为。选「四按键」恢复按键映射，也可创建或关联径向菜单、快捷栏。",
                _ => "用转动手柄的方式在触摸菜单中定位。",
            },
            "关联会改变整组输入的普通映射。想保留原用法可选模式切换。",
            apply,
        ),
        "qlink" => card(
            "使用现有虚拟菜单",
            &format!("列出「{input}」所在区域支持的已有菜单。"),
            "共用一份菜单，修改菜单项会影响所有关联。",
            "打开列表不会修改布局。",
        ),
        "qlinkto" => card(
            name,
            &format!("把「{input}」所在区域关联到「{name}」。"),
            "复用这份菜单，其他关联也会看到菜单项的修改。",
            apply,
        ),
        "qunlink" => card(
            "解除关联",
            &format!("断开「{input}」所在区域和菜单的关联。"),
            "保留菜单及其他区域的关联。",
            apply,
        ),
        "shift" if v.starts_with("button:") => card(
            name,
            &format!("按住「{name}」时启用第二种映射，松开后恢复。"),
            scope,
            apply,
        ),
        _ => return None,
    })
}

#[test]
fn distinct_controller_help() {
    let mut seen = std::collections::HashSet::new();
    for name in crate::pads::NAMES {
        assert!(seen.insert(physical(name).what.to_string()), "{name}");
    }
}

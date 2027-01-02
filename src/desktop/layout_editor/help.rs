//! Read the same typed operation the user is pointing at, including for a
//! translated or scrolled row. Never infer behavior from the displayed text.
use super::*;
use crate::ui::HelpCard;

impl Layout {
    pub(in crate::desktop) fn explain(&self, name: &str) -> Option<HelpCard> {
        let (key, part) = name.split_once(':').unwrap_or((name, ""));
        match key {
            "fire" => return Some(hints::card("触发方式", match part {
                "0" => "指向扇区，按下摇杆或触摸板时执行。",
                "1" => "指向扇区，按下摇杆或触摸板，松开时执行。",
                "2" => "模式切换时保持方向并松开激活键。触摸板上抬起手指确认。",
                "4" => "恢复自动选择。普通摇杆和含手柄按键的切换摇杆立即触发，其他切换摇杆松开激活键触发，触摸板抬手触发。",
                _ => "指向扇区立即执行，保持方向相当于持续按住。回中松开。",
            }, "所有关联此菜单的输入共用设置。", "应用到 Steam 后生效。")),
            "shiftkey" => return hints::action_help("shift:key"),
            "shiftmode" => return hints::action_help("shift:mode"),
            "nav" => return hints::action_help("le:group"),
            "prev" | "next" => return hints::action_help("le:page"),
            "tab" => {
                return self
                    .list
                    .tabs
                    .get(part.parse::<usize>().ok()?)
                    .and_then(|b| self.op_help(&b.op));
            }
            "hint" | "slide" => {
                let row = self.list.rows.get(part.parse::<usize>().ok()?)?;
                if row.controls.is_empty()
                    && row.note == tr("MS 曲线已接管，关闭 MS 后可编辑此项。")
                {
                    return hints::action_help("le:locked");
                }
                return row.controls.first().and_then(|b| self.op_help(&b.op));
            }
            _ => {}
        }
        if let Ok(index) = key.parse::<usize>() {
            let row = self.list.rows.get(index)?;
            let b = row.controls.get(part.parse::<usize>().ok()?)?;
            return self.op_help(&b.op);
        }
        None
    }

    fn op_help(&self, op: &Op) -> Option<HelpCard> {
        let menu_tip = |title:&str, tip:&str| Some(hints::card(title, tip, "所有关联此菜单的输入共用这份设置。","应用到 Steam 后生效。"));
        let key = match op {
            Op::MenuKey(_) => return menu_tip("菜单项映射", "在右侧选择按键，绑定后可设置显示名、图标和颜色。"),
            Op::Shift(_) => "shift:toggle",
            Op::To(page) => match page {
                Page::Input(_) | Page::Source(_) => "le:group",
                Page::Modes(_) => "qbehavior",
                Page::Choice(_, f) => return hints::field(f.key),
                Page::Settings(_) => "le:settings",
                Page::Press(_) | Page::Add(_) | Page::ChangePress(_) => "le:trigger",
                Page::Icons(_) => "le:icons",
                Page::Binding(_) => "le:binding",
                Page::More(_) | Page::Extra(..) => "le:more",
                Page::Light(..) => "le:light",
                Page::Camera(..) => "le:camera",
                Page::SetTargets(_) => "commandset",
                Page::GameActions(_) => "le:game",
                Page::Analog(_) => "le:analog",
                Page::Mask(_) => "gyrokey",
                Page::Modifier(_) => "chord",
                Page::GridSize(_) => return menu_tip("格数","选择菜单可用的位置数量。缩小前先检查末尾是否有已绑定的指令。"),
                Page::Menus(_) => return menu_tip("选择菜单","查看可以关联的虚拟菜单，选择已有菜单或新建一份。"),
                Page::Menu(_) => return menu_tip("编辑菜单","打开这份菜单，单击项目修改按键，拖到另一项交换位置。"),
                Page::Activation(..)=>return menu_tip("激活键","先选摇杆或触摸板，再选择按住哪个键打开菜单。松开后恢复原来的行为。"),
                Page::MenuArt(_)=>return menu_tip("图标与名称","编辑显示名、图标和颜色。修改按键请点菜单项的编辑按钮。"),
                Page::Links(_) => "le:menu-links",
                Page::Global => "layoutedit:global",
                Page::Cursor(_) => "le:cursor",
                Page::Other => "le:other",
                Page::Confirm(..) => "le:confirm",
            },
            Op::Prompt(Ask::Field(_, f), ..) => return hints::field(f.key),
            Op::Prompt(Ask::Light(_), ..) | Op::Light(_) => "le:light",
            Op::Prompt(Ask::Camera(_), ..) | Op::Camera(_) => "le:camera",
            Op::Prompt(Ask::NewMenu(kind,_), ..) => match kind{
                0=>"le:ring-guide",1=>"le:grid-guide",_=>"le:bar-guide",
            },
            Op::Prompt(Ask::Name(_), ..) => return menu_tip("重命名","更改列表中显示的菜单名称，保留每一项的按键和现有关联。"),
            Op::Prompt(Ask::Value(n), ..) => {
                return hints::field(n.key()).or_else(|| hints::action_help("le:setting"));
            }
            Op::Prompt(..) | Op::Pick(_) => "le:binding",
            Op::Back => "le:back",
            Op::Modify(edit) | Op::Then(edit, _) => match edit {
                Edit::Put(n, _) => {
                    return hints::field(n.key()).or_else(|| {
                        hints::action_help(match self.page {
                            Page::Mask(_) => "gyrokey",
                            Page::Modifier(_) => "chord",
                            Page::Icons(_) => "le:icons",
                            Page::Binding(_) => "le:binding",
                            _ => "le:setting",
                        })
                    });
                }
                Edit::NativeGyro(..) => "nativegyro",
                Edit::Delete(n) if hints::field(n.key()).is_some() => "le:unset",
                Edit::Delete(_) => "le:remove",
                Edit::Move(..) => "le:order",
                Edit::Enable(..) => "le:triggerless",
                Edit::Retime(..) => "le:trigger",
                Edit::Bind(_, cmd) => return hints::binding(cmd),
                Edit::Mode(_, mode) => return hints::behavior(mode),
                Edit::Route(..) => "le:game",
                Edit::Cursor(..) => "le:cursor",
                Edit::Activate(..)=>"shift:toggle",
                Edit::Menu(_, index, cmd, arg) => match *cmd {
                    "vmto" | "vmunlink" => {
                        let area = crate::advanced::layout::SOURCES.iter().find(|(k,_)| *k==arg.as_str()).map(|(_,s)|*s).unwrap_or("当前输入");
                        let text=if *cmd=="vmto"{format!("用{area}操作此菜单，替换该区域的普通行为。")}else{format!("解除{area}与此菜单的关联。菜单本身仍可使用。")};
                        return Some(hints::card(area,&text,"不改变其他输入的关联。","应用到 Steam 后生效。"));
                    }
                    "vmgrid" => return menu_tip("调整格数",&format!("把这份菜单调整为 {index} 格。先检查要保留的项目。")),
                    "vmcenter" => return menu_tip("添加中心按钮","为轮盘中心单独设置指令，不占用外围方向。"),
                    "vmup" => return menu_tip("向前移动",&format!("将第 {} 项与前一项交换位置。",index+1)),
                    "vmdown" => return menu_tip("向后移动",&format!("将第 {} 项与后一项交换位置。",index+1)),
                    "vmadd" => "vmadd",
                    "vmremove" => "vmremove",
                    _ => "le:menu",
                },
            },
        };
        hints::action_help(key)
    }
}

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
        let key = match op {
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
                Page::Menus(_) | Page::Menu(_) | Page::GridSize(_) => "le:menu",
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
            Op::Prompt(Ask::Name(_), ..) => "le:menu",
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
                Edit::Menu(_, _, cmd, _) => match *cmd {
                    "vmto" | "vmunlink" => "le:menu-links",
                    "vmadd" => "vmadd",
                    "vmremove" => "vmremove",
                    _ => "le:menu",
                },
            },
        };
        hints::action_help(key)
    }
}

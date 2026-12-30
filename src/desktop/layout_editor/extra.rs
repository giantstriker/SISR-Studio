//! Additional binding targets. Only generate a VDF edit after an explicit
//! selection. No command in this module is executed by Studio.
use super::*;

#[derive(Clone, Copy)]
pub(super) enum Group {
    Media,
    Sticks,
    Players,
    System,
}

impl Group {
    fn label(self) -> &'static str {
        match self {
            Self::Media => "媒体按键",
            Self::Sticks => "摇杆方向输出",
            Self::Players => "更改玩家位置",
            Self::System => "设备与系统指令",
        }
    }
}

use picker::{DEVICE_ACTIONS, MEDIA, POWER, STICKS};

pub(super) fn links(ctx: &Context<'_>, list: &mut List, fire: &Fire) {
    for (group, hint) in [
        (Group::Media, "播放、切歌、静音与音量"),
        (Group::Sticks, "将按键映射为左、右摇杆的单个方向"),
        (Group::Players, "选择 1 至 4 号玩家"),
        (Group::System, "由 Steam、设备和系统决定是否可用"),
    ] {
        list.link(
            tr(group.label()),
            tr(hint),
            Page::Extra(fire.clone(), group),
        );
    }
    let raw = fire.original(ctx.root, ctx.pre).unwrap_or_default();
    let light = Light::parse(raw).unwrap_or_default();
    list.link(
        tr("手柄灯光"),
        tr("恢复默认、设置颜色或跟随玩家位置"),
        Page::Light(fire.clone(), light),
    );
}

pub(super) fn extra(list: &mut List, fire: &Fire, group: Group) {
    let bind = |cmd: &str| Op::Modify(Edit::Bind(fire.clone(), cmd.into()));
    let hint = match group {
        Group::System => "仅添加到布局。系统指令需要再次确认，可能影响整台电脑。",
        Group::Players => "选择 1 至 4 号玩家",
        _ => "只修改当前指令，保留其他按法。",
    };
    list.header(tr(group.label()), tr(hint));
    let choices = match group {
        Group::Media => MEDIA,
        Group::Sticks => STICKS,
        Group::System => DEVICE_ACTIONS,
        Group::Players => {
            for number in 1..=4 {
                let cmd = format!("{} {number}", picker::PLAYER_NUMBER);
                list.row(
                    format!("{} {number}", tr("玩家")),
                    &cmd,
                    vec![Button::new(tr("选择"), bind(&cmd))],
                );
            }
            return;
        }
    };
    for &(label, cmd) in choices {
        list.row(tr(label), cmd, vec![Button::new(tr("选择"), bind(cmd))]);
    }
    if matches!(group, Group::System) {
        for &(label, cmd, reason) in POWER {
            let confirm = Page::Confirm(tr(reason), Box::new(bind(cmd)));
            list.row(
                tr(label),
                cmd,
                vec![Button::to("确认绑定…", confirm).remove()],
            );
        }
    }
}

// Steam VDF uses RGB followed by two native integers and a mode, separate
// from the editor API's displayed percentages. Keep the two native values
// lossless even when imported from an older layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Light {
    rgb: [u8; 3],
    params: [u8; 2],
    mode: u8,
}

impl Default for Light {
    fn default() -> Self {
        Self {
            rgb: [255, 0, 0],
            params: [100, 255],
            mode: 1,
        }
    }
}

pub(super) fn with_color(mut button: Button, [r, g, b]: [u8; 3]) -> Button {
    // The preview is purely local. Never drive a real LED while editing.
    // col(0) means transparent. Use explicit alpha for black and keep
    // palette colors literal even if a user picks the current theme accent.
    button.swatch = true;
    button.color = u32::from_be_bytes([255, r, g, b]);
    let linear = |v: u8| {
        let x = v as f32 / 255.;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminance = 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);
    button.ink = if luminance > 0.179 {
        0xff000000
    } else {
        0xffffff
    };
    button
}

impl Light {
    pub(super) fn parse(raw: &str) -> Option<Self> {
        let mut parts = raw.split(',').next()?.split_whitespace();
        if !parts.next()?.eq_ignore_ascii_case("controller_action")
            || !parts.next()?.eq_ignore_ascii_case("set_led")
        {
            return None;
        }
        let [r, g, b, p1, p2, mode] = parse_numbers::<6>(parts)?;
        (mode <= 2).then_some(Self {
            rgb: [r, g, b],
            params: [p1, p2],
            mode,
        })
    }
    fn command(&self) -> String {
        let Self {
            rgb: [r, g, b],
            params: [a, s],
            mode,
        } = *self;
        format!("controller_action set_led {r} {g} {b} {a} {s} {mode}")
    }
    pub(super) fn update(&self, rgb: bool, s: &str) -> Result<Self> {
        let mut out = *self;
        let words = s
            .split(|c: char| c.is_whitespace() || matches!(c, ',' | '，'))
            .filter(|v| !v.is_empty());
        if rgb {
            out.rgb = parse_numbers(words).ok_or("请输入三个 0 到 255 的整数")?;
            out.mode = 1;
        } else {
            out.params = parse_numbers(words).ok_or("请输入两个 0 到 255 的整数")?;
        }
        Ok(out)
    }
    pub(super) fn page(self, list: &mut List, fire: &Fire) {
        let [r, g, b] = self.rgb;
        let [a, s] = self.params;
        list.header(
            tr("手柄灯光"),
            tr("支持灯光的设备可用。保存指令前不会写入布局。"),
        );
        for (i, title) in ["恢复设备默认灯光", "自定义颜色", "跟随玩家位置"]
            .iter()
            .enumerate()
        {
            let button = Button::new(
                tr(title),
                Op::Light(Self {
                    mode: i as u8,
                    ..self
                }),
            );
            list.tabs.push(if self.mode as usize == i {
                button.highlight()
            } else {
                button
            });
        }
        if self.mode == 1 {
            for (rgb, label, note, current) in [
                (
                    true,
                    "红、绿、蓝",
                    format!("#{r:02X}{g:02X}{b:02X}"),
                    format!("{r} {g} {b}"),
                ),
                (
                    false,
                    "灯光原始参数",
                    tr("仅在已知设备格式时修改，保留原始整数。"),
                    format!("{a} {s}"),
                ),
            ] {
                let edit = Button::new(
                    &current,
                    Op::Prompt(Ask::Light(rgb), tr(label), current.clone()),
                );
                list.row(
                    tr(label),
                    note,
                    vec![if rgb {
                        with_color(edit, self.rgb)
                    } else {
                        edit
                    }],
                );
            }
            list.row(
                tr("常用颜色"),
                "",
                [
                    ("红色", [255, 0, 0]),
                    ("绿色", [0, 255, 0]),
                    ("蓝色", [0, 0, 255]),
                    ("白色", [255, 255, 255]),
                ]
                .into_iter()
                .map(|(label, rgb)| {
                    with_color(Button::new(tr(label), Op::Light(Self { rgb, ..self })), rgb)
                })
                .collect(),
            );
        }
        let cmd = self.command();
        list.row(
            tr("当前指令"),
            &cmd,
            vec![
                Button::new(
                    tr("保存指令"),
                    Op::Modify(Edit::Bind(fire.clone(), cmd.clone())),
                )
                .highlight(),
            ],
        );
    }
}

fn parse_numbers<'a, const N: usize>(mut it: impl Iterator<Item = &'a str>) -> Option<[u8; N]> {
    let mut values = [0; N];
    for v in &mut values {
        *v = it.next()?.parse().ok()?;
    }
    it.next().is_none().then_some(values)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn led_draft_rejects_invalid_numbers_and_keeps_untouched_metadata() {
        let old =
            Light::parse("controller_action SET_LED 1 2 3 77 229 0, title, kept.png").unwrap();
        assert_eq!(
            old.update(true, "5，9, 255").unwrap().command(),
            "controller_action set_led 5 9 255 77 229 1"
        );
        assert_eq!(
            old.update(false, "0 225").unwrap().command(),
            "controller_action set_led 1 2 3 0 225 0"
        );
        assert_eq!(Light::parse(&old.command()), Some(old));
        assert!(Light::parse("controller_action SET_LED 0 0 0 0 0 4").is_none());
        assert!(Light::parse("controller_action SET_LED 0 0 0 0 0 2 0").is_none());
        for s in [
            "0 0 NaN", "-1 1 3", "0 1 2 3", "0", "1.2 2 3", "4 5 256", "",
        ] {
            assert!(old.update(true, s).is_err());
        }
    }

    #[test]
    fn system_power_targets_need_a_separate_confirmation_before_binding() {
        let fire = Fire::New(
            Zone::source("button_diamond")
                .node()
                .child("inputs")
                .child("button_a"),
            "Full_Press".into(),
        );
        let mut list = List::default();
        extra(&mut list, &fire, Group::System);
        let mut checked = 0;
        for control in list.rows.iter().flat_map(|r| r.controls.iter()) {
            match &control.op {
                Op::To(Page::Confirm(_, op)) => {
                    let Op::Modify(Edit::Bind(_, cmd)) = op.as_ref() else {
                        panic!("unexpected action")
                    };
                    assert!(cmd.starts_with("controller_action host_"));
                    checked += 1;
                }
                Op::Modify(Edit::Bind(_, cmd)) => assert!(!cmd.contains("host_")),
                _ => panic!("unexpected direct operation"),
            }
        }
        assert_eq!(checked, 3);
    }
}

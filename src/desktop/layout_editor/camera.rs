//! The three camera actions have parameters of their own, independent of
//! gyro behavior settings. Keep edits local until the user saves the action.
use super::*;

const DIRECTIONS: [(u8, &str); 6] = [
    (3, "左摇杆"),
    (12, "右摇杆"),
    (1, "左触控板"),
    (2, "右触控板"),
    (13, "方向键"),
    (4, "正面按键"),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Camera {
    Reset { delay: i32, angle: i32 },
    Spin { angle: i32, time: i32 },
    Face { source: u8, time: i32, last: bool },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Adjust {
    Time,
    Angle,
}

#[derive(Clone, Copy)]
struct Input {
    field: Adjust,
    label: &'static str,
    value: i32,
    lo: i32,
    hi: i32,
    unit: &'static str,
}

impl Input {
    fn valid(self) -> bool {
        (self.lo..=self.hi).contains(&self.value)
    }
    fn row(self, list: &mut List) {
        let range = format!("{} – {} {}", self.lo, self.hi, self.unit);
        list.row(
            tr(self.label),
            &range,
            vec![Button::new(
                format!("{} {}", self.value, self.unit),
                Op::Prompt(
                    Ask::Camera(self.field),
                    format!("{} · {range}", tr(self.label)),
                    self.value.to_string(),
                ),
            )],
        );
    }
}

impl Camera {
    fn initial(index: usize) -> Option<Self> {
        Some(match index {
            0 => Self::Reset {
                delay: 33,
                angle: 90,
            },
            1 => Self::Spin {
                angle: 360,
                time: 250,
            },
            2 => Self::Face {
                source: 3,
                time: 75,
                last: false,
            },
            _ => return None,
        })
    }
    fn index(self) -> usize {
        match self {
            Self::Reset { .. } => 0,
            Self::Spin { .. } => 1,
            Self::Face { .. } => 2,
        }
    }
    fn title(self) -> &'static str {
        match self {
            Self::Reset { .. } => "重置视角",
            Self::Spin { .. } => "转动视角",
            Self::Face { .. } => "朝着输入方向",
        }
    }
    fn fields(self) -> [Option<Input>; 2] {
        let ms = |label, value, hi| {
            Some(Input {
                field: Adjust::Time,
                label,
                value,
                lo: 0,
                hi,
                unit: "ms",
            })
        };
        let angle = |label, value, lo, hi| {
            Some(Input {
                field: Adjust::Angle,
                label,
                value,
                lo,
                hi,
                unit: "°",
            })
        };
        match self {
            Self::Reset { delay, angle: a } => [
                ms("延迟", delay, 100),
                angle("水平视角重置角度", a, 45, 135),
            ],
            Self::Spin { angle: a, time } => [
                angle("旋转角度", a, -360, 360),
                ms("旋转持续时间", time, 1000),
            ],
            Self::Face { time, .. } => [ms("转向持续时间", time, 1000), None],
        }
    }
    pub(super) fn update(mut self, field: Adjust, s: &str) -> Result<Self> {
        let value = s.trim().parse::<i32>().map_err(|_| "请输入整数")?;
        let info = self
            .fields()
            .into_iter()
            .flatten()
            .find(|v| v.field == field)
            .ok_or("目标已变化，请重新选择")?;
        if !(Input { value, ..info }).valid() {
            return Err(tr("超出范围，请按提示输入整数"));
        }
        let dest = match (&mut self, field) {
            (Self::Reset { delay, .. }, Adjust::Time) => delay,
            (Self::Spin { time, .. } | Self::Face { time, .. }, Adjust::Time) => time,
            (Self::Reset { angle, .. } | Self::Spin { angle, .. }, Adjust::Angle) => angle,
            _ => return Err(tr("目标已变化，请重新选择")),
        };
        *dest = value;
        Ok(self)
    }
    pub(super) fn parse(raw: &str) -> Option<Self> {
        let cmd = raw.split(',').next()?.trim();
        let index = picker::camera_index(cmd)?;
        let args = cmd.split_whitespace().skip(2).collect::<Vec<_>>();
        let result = match (index, args.as_slice()) {
            (_, []) => Self::initial(index)?,
            (0, ["180", delay, angle]) => Self::Reset {
                delay: delay.parse().ok()?,
                angle: angle.parse().ok()?,
            },
            (1, [angle, time]) => Self::Spin {
                angle: angle.parse().ok()?,
                time: time.parse().ok()?,
            },
            (2, [src, time, last]) => {
                let source = src.parse().ok()?;
                if !DIRECTIONS.iter().any(|&(n, _)| n == source) {
                    return None;
                }
                Self::Face {
                    source,
                    time: time.parse().ok()?,
                    last: match *last {
                        "1" => true,
                        "0" => false,
                        _ => return None,
                    },
                }
            }
            _ => return None,
        };
        result
            .fields()
            .into_iter()
            .flatten()
            .all(Input::valid)
            .then_some(result)
    }
    fn command(self) -> String {
        let prefix = picker::CAMERA[self.index()].1;
        match self {
            Self::Reset { delay, angle } => format!("{prefix} 180 {delay} {angle}"),
            Self::Spin { angle, time } => format!("{prefix} {angle} {time}"),
            Self::Face { source, time, last } => {
                format!("{prefix} {source} {time} {}", u8::from(last))
            }
        }
    }

    pub(super) fn choices(ctx: &Context<'_>, list: &mut List, fire: &Fire) {
        let raw = fire.original(ctx.root, ctx.pre).unwrap_or("");
        let current = raw.split(',').next().unwrap_or("").trim();
        let existing = picker::camera_index(current);
        for (i, &(label, simple)) in picker::CAMERA.iter().enumerate() {
            let same = existing == Some(i);
            let draft = if same {
                Self::parse(raw)
            } else {
                Self::initial(i)
            };
            let mut choices = Vec::new();
            if let Some(draft) = draft {
                // Re-selecting a configured camera action must not discard its parameters.
                if !same {
                    choices.push(Button::new(
                        tr("选择"),
                        Op::Modify(Edit::Bind(fire.clone(), simple.into())),
                    ));
                }
                choices.push(Button::to("编辑参数", Page::Camera(fire.clone(), draft)));
            }
            let hint = if draft.is_none() {
                tr("无法识别原有参数，已保留原指令")
            } else if same {
                current.to_string()
            } else {
                tr("可直接选择，也可以先调整参数。")
            };
            list.row(tr(if i == 1 { "转动视角" } else { label }), hint, choices);
        }
    }

    pub(super) fn page(self, list: &mut List, fire: &Fire) {
        let hint = match self {
            Self::Reset { .. } => "先向下转动 180°，等待指定时间，再向上转动。",
            Self::Spin { .. } => "负角度与正角度方向相反。实验性参数，请在游戏中核对。",
            Self::Face { .. } => "选择手柄支持的方向来源。实验性参数，请在游戏中核对。",
        };
        list.header(tr(self.title()), tr(hint));
        if let Self::Face { source, time, last } = self {
            for (index, group) in DIRECTIONS.chunks(3).enumerate() {
                let buttons = group
                    .iter()
                    .map(|&(id, title)| {
                        let b = Button::new(
                            tr(title),
                            Op::Camera(Self::Face {
                                source: id,
                                time,
                                last,
                            }),
                        );
                        if id == source { b.highlight() } else { b }
                    })
                    .collect();
                list.row(
                    if index == 0 {
                        tr("方向来源")
                    } else {
                        String::new()
                    },
                    "",
                    buttons,
                );
            }
            let button = Button::new(
                tr(if last { "开" } else { "关" }),
                Op::Camera(Self::Face {
                    source,
                    time,
                    last: !last,
                }),
            );
            list.row(
                tr("进入死区时使用上次方向"),
                "",
                vec![if last { button.highlight() } else { button }],
            );
        }
        for info in self.fields().into_iter().flatten() {
            info.row(list);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_settings_keep_metadata_and_parse_only_supported_args() {
        for (i, args) in [
            (0, "180 66 90"),
            (0, "180 0 45"),
            (0, "180 100 135"),
            (1, "-360 0"),
            (1, "360 1000"),
            (1, "0 17"),
            (2, "3 0 0"),
            (2, "12 1000 1"),
        ] {
            let cmd = format!("{} {args}", picker::CAMERA[i].1);
            let value = Camera::parse(&format!("{cmd}, label, icon, more")).unwrap();
            assert_eq!(value.command(), cmd);
            assert_eq!(Camera::parse(&cmd.to_uppercase()), Some(value));
        }
        for (i, args) in [
            (0, "180 110 90"),
            (0, "90 66 45"),
            (0, "180 0 136"),
            (1, "-361 0"),
            (1, "180"),
            (1, "11 12 13"),
            (1, "0 1001"),
            (2, "0 100 0"),
            (2, "3 -1 0"),
            (2, "3 1000 2"),
            (2, "3 50 0 extra"),
        ] {
            assert!(Camera::parse(&format!("{} {args}", picker::CAMERA[i].1)).is_none());
        }
        for &(id, _) in &DIRECTIONS {
            let raw = format!("{} {id} 75 1", picker::CAMERA[2].1);
            let value = Camera::parse(&raw).unwrap();
            assert!(value.update(Adjust::Angle, "0").is_err());
            assert_eq!(value.command(), raw);
        }
    }

    #[test]
    fn editing_one_camera_parameter_keeps_siblings() {
        let old = Camera::parse("controller_action camera_reset 180 66 90").unwrap();
        let new = old.update(Adjust::Angle, "135").unwrap();
        assert_eq!(new.command(), "controller_action camera_reset 180 66 135");
        assert!(old.update(Adjust::Time, "101").is_err());
        assert_eq!(old.command(), "controller_action camera_reset 180 66 90");
        for i in 0..3 {
            let basic = Camera::parse(picker::CAMERA[i].1).unwrap();
            assert_eq!(Camera::parse(&basic.command()), Some(basic));
            for field in basic.fields().into_iter().flatten() {
                for x in [field.lo, field.hi] {
                    assert!(basic.update(field.field, &x.to_string()).is_ok());
                }
                for x in [field.lo - 1, field.hi + 1] {
                    assert!(basic.update(field.field, &x.to_string()).is_err());
                }
                for input in ["", "1.2", "2147483648", "NaN"] {
                    assert!(basic.update(field.field, input).is_err());
                }
            }
        }
    }
}

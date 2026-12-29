//! Models Studio can expose to Steam. Reader kind, engine model and UI family
//! are three different number spaces. A relay is chosen only from the input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Controller {
    Xbox = 0,
    Ds4 = 1,
    Switch2 = 2,
    DualSense = 3,
    Edge = 4,
    Switch = 5,
}

impl Controller {
    pub(crate) const ALL: [Self; 6] = [
        Self::Xbox,
        Self::Ds4,
        Self::Switch2,
        Self::DualSense,
        Self::Edge,
        Self::Switch,
    ];

    pub(crate) fn relay_arg(self) -> &'static str {
        match self {
            Self::Xbox => "--source-xbox",
            Self::Ds4 => "--source-ds4",
            Self::DualSense => "--source-ds",
            Self::Edge => "--source-edge",
            Self::Switch => "--source-ns",
            Self::Switch2 => "--source-ns2",
        }
    }

    pub(crate) fn product(self) -> (u16, u16) {
        match self {
            Self::Xbox => (0x045e, 0x028e),
            Self::Ds4 => (0x054c, 0x09cc),
            Self::DualSense => (0x054c, 0x0ce6),
            Self::Edge => (0x054c, 0x0df2),
            Self::Switch => (0x057e, 0x2009),
            Self::Switch2 => (0x057e, 0x2069),
        }
    }

    pub(crate) fn from_reader(kind: u8) -> Option<Self> {
        Some(match kind {
            1 => Self::Ds4,
            2 => Self::Switch,
            3 | 4 | 9 => Self::Xbox,
            6 => Self::DualSense,
            7 => Self::Edge,
            8 => Self::Switch2,
            _ => return None,
        })
    }

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        let name = name.trim().to_ascii_lowercase();
        let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
        if name.is_empty() || name.contains("个实体手柄") {
            None
        } else if has(&["dualsense", "dual sense", "ps5", "playstation 5"]) {
            Some(if name.contains("edge") {
                Self::Edge
            } else {
                Self::DualSense
            })
        } else if has(&["dualshock", "dual shock", "ps4", "playstation", "sony"]) {
            Some(Self::Ds4)
        } else if has(&["switch 2", "switch2", "ns2"]) {
            Some(Self::Switch2)
        } else if has(&["switch", "nintendo", "joy-con", "joycon", "ns1"]) {
            Some(Self::Switch)
        } else if has(&["xbox", "xinput", "microsoft"]) {
            Some(Self::Xbox)
        } else {
            None
        }
    }

    pub(crate) fn family(self) -> i32 {
        match self {
            Self::Xbox => 0,
            Self::Ds4 | Self::DualSense | Self::Edge => 1,
            Self::Switch | Self::Switch2 => 2,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        crate::pads::model_name(self as i32 + 1)
    }

    pub(crate) fn steam_type(self) -> &'static str {
        match self {
            Self::Xbox => "controller_xbox360",
            Self::Ds4 => "controller_ps4",
            Self::DualSense | Self::Edge => "controller_ps5",
            Self::Switch => "controller_switch_pro",
            Self::Switch2 => "controller_switch2_pro",
        }
    }
}

#[test]
fn input_models_are_independent_of_the_target_family() {
    use Controller::*;
    for (kind, source, family, model, steam) in [
        (1, Ds4, 1, "DualShock 4", "controller_ps4"),
        (2, Switch, 2, "Switch Pro", "controller_switch_pro"),
        (3, Xbox, 0, "Xbox 360", "controller_xbox360"),
        (4, Xbox, 0, "Xbox 360", "controller_xbox360"),
        (6, DualSense, 1, "DualSense", "controller_ps5"),
        (7, Edge, 1, "DualSense Edge", "controller_ps5"),
        (8, Switch2, 2, "Switch 2 Pro", "controller_switch2_pro"),
        (9, Xbox, 0, "Xbox 360", "controller_xbox360"),
    ] {
        assert_eq!(Controller::from_reader(kind), Some(source));
        assert_eq!(source.family(), family);
        assert_eq!(source.name(), model);
        assert_eq!(Controller::from_name(model), Some(source));
        assert_eq!(source.steam_type(), steam);
    }
    for kind in [0, 5, 255] {
        assert_eq!(Controller::from_reader(kind), None);
    }
}

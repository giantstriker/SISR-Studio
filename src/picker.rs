// Native target key locations in the 940 × 640 command dialog.
pub type Key = (&'static str, &'static str, i32, i32, i32, i32);
pub const MOUSE_POSITION: &str = "controller_action MOUSE_POSITION";
pub const MOUSE_DELTA: &str = "controller_action mouse_delta";
pub const MOUSE_MOTIONS: [Key; 2] = [
    ("移动至指定位置 (X, Y)", MOUSE_POSITION, 569, 399, 244, 49),
    ("按像素量移动 (ΔX, ΔY)", MOUSE_DELTA, 569, 462, 244, 50),
];

pub const TABS: [&[Key]; 5] = [
    &[],
    &[
        ("Esc", "key_press ESCAPE", 73, 276, 42, 25),
        ("F1", "key_press F1", 158, 276, 42, 25),
        ("F2", "key_press F2", 201, 276, 42, 25),
        ("F3", "key_press F3", 245, 276, 42, 25),
        ("F4", "key_press F4", 289, 276, 42, 25),
        ("F5", "key_press F5", 353, 276, 42, 25),
        ("F6", "key_press F6", 397, 276, 42, 25),
        ("F7", "key_press F7", 440, 276, 42, 25),
        ("F8", "key_press F8", 484, 276, 43, 25),
        ("F9", "key_press F9", 549, 276, 43, 25),
        ("F10", "key_press F10", 593, 276, 42, 25),
        ("F11", "key_press F11", 637, 276, 42, 25),
        ("F12", "key_press F12", 681, 276, 42, 25),
        ("PrtSc", "key_press PRINT_SCREEN", 737, 276, 43, 25),
        ("ScrLk", "key_press SCROLL_LOCK", 781, 276, 43, 25),
        ("Pause", "key_press BREAK", 826, 276, 43, 25),
        ("`", "key_press BACK_TICK", 72, 311, 42, 25),
        ("1", "key_press 1", 116, 311, 41, 25),
        ("2", "key_press 2", 158, 311, 41, 25),
        ("3", "key_press 3", 201, 311, 42, 25),
        ("4", "key_press 4", 245, 311, 41, 25),
        ("5", "key_press 5", 288, 311, 42, 25),
        ("6", "key_press 6", 332, 311, 42, 25),
        ("7", "key_press 7", 375, 311, 42, 25),
        ("8", "key_press 8", 419, 311, 42, 25),
        ("9", "key_press 9", 462, 311, 43, 25),
        ("0", "key_press 0", 506, 311, 42, 25),
        ("-", "key_press DASH", 550, 311, 42, 25),
        ("=", "key_press EQUALS", 594, 311, 41, 25),
        ("退格", "key_press BACKSPACE", 637, 311, 87, 25),
        ("Ins", "key_press INSERT", 737, 311, 43, 25),
        ("Home", "key_press HOME", 781, 311, 43, 25),
        ("PgUp", "key_press PAGE_UP", 826, 311, 43, 25),
        ("Tab", "key_press TAB", 72, 338, 63, 25),
        ("Q", "key_press Q", 137, 338, 41, 25),
        ("W", "key_press W", 180, 338, 42, 25),
        ("E", "key_press E", 224, 338, 42, 25),
        ("R", "key_press R", 268, 338, 42, 25),
        ("T", "key_press T", 311, 338, 42, 25),
        ("Y", "key_press Y", 354, 338, 42, 25),
        ("U", "key_press U", 397, 338, 42, 25),
        ("I", "key_press I", 441, 338, 42, 25),
        ("O", "key_press O", 484, 338, 43, 25),
        ("P", "key_press P", 528, 338, 43, 25),
        ("[", "key_press LEFT_BRACKET", 572, 338, 42, 25),
        ("]", "key_press RIGHT_BRACKET", 616, 338, 42, 25),
        ("＼", "key_press BACKSLASH", 659, 338, 64, 25),
        ("Del", "key_press DELETE", 738, 338, 42, 25),
        ("End", "key_press END", 781, 338, 43, 25),
        ("PgDn", "key_press PAGE_DOWN", 826, 338, 43, 25),
        ("Caps", "key_press CAPSLOCK", 72, 364, 73, 25),
        ("A", "key_press A", 147, 364, 42, 25),
        ("S", "key_press S", 190, 364, 42, 25),
        ("D", "key_press D", 234, 364, 42, 25),
        ("F", "key_press F", 277, 364, 43, 25),
        ("G", "key_press G", 321, 364, 42, 25),
        ("H", "key_press H", 364, 364, 42, 25),
        ("J", "key_press J", 407, 364, 42, 25),
        ("K", "key_press K", 450, 364, 42, 25),
        ("L", "key_press L", 494, 364, 42, 25),
        (";", "key_press SEMICOLON", 537, 364, 43, 25),
        ("'", "key_press SINGLE_QUOTE", 581, 364, 42, 25),
        ("回车", "key_press ENTER", 625, 364, 99, 25),
        ("Shift", "key_press LEFT_SHIFT", 72, 391, 95, 25),
        ("Z", "key_press Z", 168, 391, 42, 25),
        ("X", "key_press X", 211, 391, 42, 25),
        ("C", "key_press C", 255, 391, 42, 25),
        ("V", "key_press V", 298, 391, 43, 25),
        ("B", "key_press B", 342, 391, 42, 25),
        ("N", "key_press N", 386, 391, 42, 25),
        ("M", "key_press M", 429, 391, 42, 25),
        (",", "key_press COMMA", 472, 391, 43, 25),
        (".", "key_press PERIOD", 516, 391, 42, 25),
        ("/", "key_press FORWARD_SLASH", 560, 391, 43, 25),
        ("R-Shift", "key_press RIGHT_SHIFT", 604, 391, 120, 25),
        ("↑", "key_press UP_ARROW", 781, 391, 43, 25),
        ("Ctrl", "key_press LEFT_CONTROL", 72, 418, 52, 25),
        ("Win", "key_press LEFT_WINDOWS", 126, 418, 52, 25),
        ("Alt", "key_press LEFT_ALT", 180, 418, 52, 25),
        ("空格", "key_press SPACE", 233, 418, 273, 25),
        ("R-Alt", "key_press RIGHT_ALT", 507, 418, 51, 25),
        ("Win", "key_press RIGHT_WINDOWS", 560, 418, 53, 25),
        ("Menu", "key_press MENU", 614, 418, 53, 25),
        ("R-Ctrl", "key_press RIGHT_CONTROL", 669, 418, 55, 25),
        ("←", "key_press LEFT_ARROW", 737, 418, 43, 25),
        ("↓", "key_press DOWN_ARROW", 781, 418, 43, 25),
        ("→", "key_press RIGHT_ARROW", 826, 418, 43, 25),
    ],
    &[
        ("Num", "key_press NUM_LOCK", 267, 247, 83, 38),
        ("/", "key_press KEYPAD_FORWARD_SLASH", 357, 247, 83, 38),
        ("*", "key_press KEYPAD_ASTERISK", 447, 247, 83, 38),
        ("-", "key_press KEYPAD_DASH", 537, 247, 83, 38),
        ("7", "key_press KEYPAD_7", 267, 288, 83, 38),
        ("8", "key_press KEYPAD_8", 357, 288, 83, 38),
        ("9", "key_press KEYPAD_9", 447, 288, 83, 38),
        ("+", "key_press KEYPAD_PLUS", 537, 288, 83, 80),
        ("4", "key_press KEYPAD_4", 267, 329, 83, 38),
        ("5", "key_press KEYPAD_5", 357, 329, 83, 38),
        ("6", "key_press KEYPAD_6", 447, 329, 83, 38),
        ("1", "key_press KEYPAD_1", 267, 370, 83, 38),
        ("2", "key_press KEYPAD_2", 357, 370, 83, 38),
        ("3", "key_press KEYPAD_3", 447, 370, 83, 38),
        ("Enter", "key_press KEYPAD_ENTER", 537, 370, 83, 80),
        ("0", "key_press KEYPAD_0", 267, 412, 173, 38),
        (".", "key_press KEYPAD_PERIOD", 447, 412, 83, 38),
    ],
    &[
        ("鼠标左键", "mouse_button LEFT", 51, 196, 225, 49),
        ("鼠标中键", "mouse_button MIDDLE", 51, 259, 225, 50),
        ("鼠标右键", "mouse_button RIGHT", 51, 322, 225, 50),
        (
            "鼠标前进键 (侧键2)",
            "mouse_button FORWARD",
            51,
            399,
            225,
            49,
        ),
        ("鼠标后退键 (侧键1)", "mouse_button BACK", 51, 462, 225, 50),
        ("鼠标滚轮上", "mouse_wheel SCROLL_UP", 569, 225, 244, 50),
        ("鼠标滚轮下", "mouse_wheel SCROLL_DOWN", 569, 288, 244, 49),
        MOUSE_MOTIONS[0],
        MOUSE_MOTIONS[1],
    ],
    &[
        (
            "切换到操作集 1",
            "controller_action CHANGE_PRESET_1",
            48,
            261,
            201,
            93,
        ),
        (
            "切换到操作集 2",
            "controller_action CHANGE_PRESET_2",
            263,
            261,
            201,
            93,
        ),
        (
            "切换到操作集 3",
            "controller_action CHANGE_PRESET_3",
            478,
            261,
            201,
            93,
        ),
        (
            "切换到操作集 4",
            "controller_action CHANGE_PRESET_4",
            693,
            261,
            201,
            93,
        ),
        (
            "添加操作集层",
            "controller_action add_layer",
            48,
            365,
            201,
            93,
        ),
        (
            "移除操作集层",
            "controller_action remove_layer",
            263,
            365,
            201,
            93,
        ),
        (
            "按住操作集层",
            "controller_action hold_layer",
            478,
            365,
            201,
            93,
        ),
        (
            "已从父操作集中清除",
            "controller_action empty_sub_command",
            693,
            365,
            201,
            93,
        ),
    ],
];

// Both entry points dispatch the same ordered commands. No desktop operation
// is executed when the user chooses a binding.
pub(crate) const MEDIA: &[(&str, &str)] = &[
    ("静音", "key_press MUTE"),
    ("播放", "key_press PLAY"),
    ("停止播放", "key_press STOP"),
    ("上一曲", "key_press PREV_TRACK"),
    ("下一曲", "key_press NEXT_TRACK"),
    ("提高音量键", "key_press VOLUME_UP"),
    ("降低音量键", "key_press VOLUME_DOWN"),
];
pub(crate) const STICKS: &[(&str, &str)] = &[
    ("左摇杆上", "xinput_button LSTICK_UP"),
    ("左摇杆下", "xinput_button LSTICK_DOWN"),
    ("左摇杆左", "xinput_button LSTICK_LEFT"),
    ("左摇杆右", "xinput_button LSTICK_RIGHT"),
    ("右摇杆上", "xinput_button RSTICK_UP"),
    ("右摇杆下", "xinput_button RSTICK_DOWN"),
    ("右摇杆左", "xinput_button RSTICK_LEFT"),
    ("右摇杆右", "xinput_button RSTICK_RIGHT"),
];
pub(crate) const DEVICE_ACTIONS: &[(&str, &str)] = &[
    ("最小化大屏幕", "controller_action bigpicture_minimize"),
    ("切换原始模式", "controller_action toggle_lizard"),
];
pub(crate) const POWER: &[(&str, &str, &str)] = &[
    (
        "系统睡眠",
        "controller_action host_suspend",
        "触发此按键可能让电脑睡眠。确认绑定？",
    ),
    (
        "重启系统",
        "controller_action host_restart",
        "触发此按键可能重启电脑，未保存的数据会丢失。确认绑定？",
    ),
    (
        "关闭系统",
        "controller_action host_poweroff",
        "触发此按键可能关闭电脑，未保存的数据会丢失。确认绑定？",
    ),
];

pub const PLAYER_NUMBER: &str = "controller_action change_player_number";

pub fn player_number(command: &str) -> Option<u8> {
    let (prefix, val) = command.trim().rsplit_once(' ')?;
    if !prefix.eq_ignore_ascii_case(PLAYER_NUMBER) {
        return None;
    }
    val.parse::<u8>().ok().filter(|n| (1..=4).contains(n))
}

pub const SYSTEM: [(&str, &str); 16] = [
    ("截图", "controller_action SCREENSHOT"),
    ("切换手动录制", "controller_action gr_toggle"),
    ("添加时间轴标记", "controller_action gr_marker"),
    ("创建剪辑", "controller_action gr_clip"),
    ("显示键盘", "controller_action SHOW_KEYBOARD"),
    ("切换放大器", "controller_action toggle_magnifier"),
    ("强制游戏关闭", "controller_action quit_application"),
    ("更改玩家位置", PLAYER_NUMBER),
    ("触摸屏原生支持", "controller_action ts_n"),
    ("触摸屏左键点击", "controller_action ts_lc"),
    ("触摸屏右键点击", "controller_action ts_rc"),
    ("触摸屏滚轮点击", "controller_action ts_mc"),
    ("触摸屏光标移动", "controller_action ts_hover"),
    ("触摸屏关闭", "controller_action ts_none"),
    ("提高音量键", "key_press VOLUME_UP"),
    ("降低音量键", "key_press VOLUME_DOWN"),
];
pub const CAMERA: [(&str, &str); 3] = [
    ("重置视角", "controller_action camera_reset"),
    (
        "转动视角 360°",
        "controller_action dots_per_360_calibration_spin",
    ),
    ("朝着输入方向", "controller_action turn_to_face_direction"),
];

/// The optional third integer of MOUSE_POSITION controls whether to restore
/// the cursor on release. An absent flag is distinct from an explicit zero.
pub fn mouse_parameters(command: &str) -> Option<(&'static str, i32, i32, Option<bool>)> {
    let mut fields = command.split_whitespace();
    let kind = fields.next()?;
    let action = fields.next()?;
    let &(_, cmd, ..) = MOUSE_MOTIONS.iter().find(|(_, candidate, ..)| {
        candidate
            .split_once(' ')
            .is_some_and(|(k, a)| k.eq_ignore_ascii_case(kind) && a.eq_ignore_ascii_case(action))
    })?;
    let (x, y) = (fields.next()?.parse().ok()?, fields.next()?.parse().ok()?);
    let restore = match fields.next() {
        None => None,
        Some("0") => Some(false),
        Some("1") if cmd == MOUSE_POSITION => Some(true),
        _ => return None,
    };
    fields.next().is_none().then_some((cmd, x, y, restore))
}

pub fn mouse_motion(command: &str) -> Option<(&'static str, i32, i32)> {
    mouse_parameters(command).map(|(kind, x, y, _)| (kind, x, y))
}

pub fn mouse_command(kind: &str, x: i32, y: i32, restore: Option<bool>) -> String {
    let mut cmd = format!("{kind} {x} {y}");
    if let Some(value) = restore {
        cmd.push_str(if kind == MOUSE_POSITION && value { " 1" } else { " 0" });
    }
    cmd
}

#[test]
fn optional_mouse_restore_is_lossless_and_never_leaks_into_relative_motion() {
    for (kind, flag) in [(MOUSE_POSITION, None), (MOUSE_POSITION, Some(false)), (MOUSE_POSITION, Some(true)),
                         (MOUSE_DELTA, None), (MOUSE_DELTA, Some(false))] {
        let cmd = mouse_command(kind, -240, 75, flag);
        assert_eq!(mouse_parameters(&cmd), Some((kind, -240, 75, flag)));
        assert_eq!(mouse_motion(&cmd.to_lowercase()), Some((kind, -240, 75)));
    }
    for tail in ["1 more", "2", "0 0", "-1", "false"] {
        assert!(mouse_parameters(&format!("{MOUSE_POSITION} 1 2 {tail}")).is_none());
    }
    assert!(mouse_parameters(&format!("{MOUSE_DELTA} 1 2 1")).is_none());
}

pub fn mouse_caption(command: &str) -> Option<String> {
    let (cmd, x, y) = mouse_motion(command)?;
    let name = if cmd == MOUSE_POSITION {
        "鼠标定位"
    } else {
        "鼠标偏移"
    };
    Some(format!("{name} ({x}, {y})"))
}

pub fn mouse_pair(value: &str) -> Result<(i32, i32), &'static str> {
    let (x, y) = value
        .split_once([',', '，'])
        .ok_or("请用逗号分隔两个坐标")?;
    let x = x
        .trim()
        .parse::<i32>()
        .map_err(|_| "请输入有效的 X 整数坐标")?;
    let y = y
        .trim()
        .parse::<i32>()
        .map_err(|_| "请输入有效的 Y 整数坐标")?;
    Ok((x, y))
}

#[test]
fn mouse_coordinates_round_trip_in_both_modes_without_accepting_partial_input() {
    let original = include_str!("../examples/demo.vdf");
    for (raw, command, caption) in [
        ("-280, 900", MOUSE_POSITION, "鼠标定位 (-280, 900)"),
        ("-280，+900", MOUSE_DELTA, "鼠标偏移 (-280, 900)"),
    ] {
        let (x, y) = mouse_pair(raw).unwrap();
        let target = format!("{command} {x} {y}");
        let p = crate::profile::Profile::parse(original.into())
            .unwrap()
            .replace(0, 0, &target)
            .unwrap();
        let loaded = crate::profile::Profile::parse(p.text).unwrap();
        assert_eq!(loaded.command_label(0, 0).0, target);
        assert_eq!(loaded.sets[0].rows[0].output, caption);
        assert_eq!(mouse_motion(&target.to_lowercase()), Some((command, x, y)));
        assert_eq!(mouse_motion(&format!("{target} more")), None);
    }
    for invalid in ["0", "", "1,", ",2", "3,4,5", "1.1,2", "a,2", "2147483648,0"] {
        assert!(mouse_pair(invalid).is_err());
    }
}

pub fn system_view() -> impl Iterator<Item = (&'static str, &'static str)> {
    SYSTEM.into_iter().chain(CAMERA)
}

pub fn camera_index(command: &str) -> Option<usize> {
    let mut words = command.split_whitespace();
    if !words.next()?.eq_ignore_ascii_case("controller_action") {
        return None;
    }
    let name = words.next()?;
    CAMERA.iter().position(|(_, cmd)| {
        cmd.split_once(' ')
            .is_some_and(|(_, token)| name.eq_ignore_ascii_case(token))
    })
}

pub fn system_view_label(command: &str) -> Option<&'static str> {
    if let Some(index) = camera_index(command) {
        return Some(if index == 1 && command.split_whitespace().nth(2).is_some() {
            "转动视角"
        } else {
            CAMERA[index].0
        });
    }
    if player_number(command).is_some() {
        return Some("更改玩家位置");
    }
    let mut words = command.split_whitespace();
    if words.next().is_some_and(|s| s.eq_ignore_ascii_case("controller_action"))
        && words.next().is_some_and(|s| s.eq_ignore_ascii_case("set_led")) {
        return Some("手柄灯光");
    }
    system_view()
        .chain(MEDIA.iter().copied())
        .chain(DEVICE_ACTIONS.iter().copied())
        .chain(POWER.iter().map(|&(label,cmd,_)| (label,cmd)))
        .find_map(|(label, cmd)| cmd.eq_ignore_ascii_case(command).then_some(label))
}

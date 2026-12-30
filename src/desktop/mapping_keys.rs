//! Steam command vocabulary shared by the compact and macro key palettes.
use super::{Studio, glyph, output, output_mode, picker};

// Keep existing action indices stable. Extra keyboard keys follow the original banks.
pub(super) const BANK: [&str; 5] = [
    "ESCAPE F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12|1 2 3 4 5 6 7 8 9 0 DASH EQUALS BACKSPACE|TAB Q W E R T Y U I O P LEFT_BRACKET RIGHT_BRACKET BACKSLASH|CAPSLOCK A S D F G H J K L SEMICOLON SINGLE_QUOTE ENTER|LEFT_SHIFT Z X C V B N M COMMA PERIOD FORWARD_SLASH RIGHT_SHIFT|LEFT_CONTROL LEFT_ALT SPACE RIGHT_ALT RIGHT_CONTROL LEFT_ARROW UP_ARROW DOWN_ARROW RIGHT_ARROW|INSERT HOME PAGE_UP DELETE END PAGE_DOWN PRINT_SCREEN BREAK",
    "LEFT MIDDLE RIGHT|BACK FORWARD|SCROLL_UP SCROLL_DOWN",
    "A B X Y|shoulder_left shoulder_right TRIGGER_LEFT TRIGGER_RIGHT|JOYSTICK_LEFT JOYSTICK_RIGHT SELECT START|DPAD_LEFT DPAD_UP DPAD_DOWN DPAD_RIGHT",
    "KEYPAD_7 KEYPAD_8 KEYPAD_9 KEYPAD_FORWARD_SLASH KEYPAD_ASTERISK|KEYPAD_4 KEYPAD_5 KEYPAD_6 KEYPAD_DASH KEYPAD_PLUS|KEYPAD_1 KEYPAD_2 KEYPAD_3 KEYPAD_0 KEYPAD_PERIOD NUM_LOCK KEYPAD_ENTER",
    "SCROLL_LOCK LEFT_WINDOWS RIGHT_WINDOWS BACK_TICK",
];
pub(crate) fn key_index(t: usize, i: usize) -> usize {
    BANK.iter()
        .take(t)
        .map(|s| s.split([' ', '|']).count())
        .sum::<usize>()
        + i
}

// Read key names from older Studio builds without rewriting the file.
// New bindings use the same key names as Steam Input's VDF vocabulary.
pub(super) fn canonical_key(name: &str) -> &str {
    match name {
        "RETURN" => "ENTER",
        "ESC" => "ESCAPE",
        "APOSTROPHE" => "SINGLE_QUOTE",
        "SLASH" => "FORWARD_SLASH",
        "PRINTSCREEN" => "PRINT_SCREEN",
        "SCROLLLOCK" => "SCROLL_LOCK",
        "PAUSE" => "BREAK",
        "KP_DIVIDE" => "KEYPAD_FORWARD_SLASH",
        "KP_MULTIPLY" => "KEYPAD_ASTERISK",
        "KP_MINUS" => "KEYPAD_DASH",
        "KP_PLUS" => "KEYPAD_PLUS",
        "KP_PERIOD" => "KEYPAD_PERIOD",
        "KP_NUMLOCK" => "NUM_LOCK",
        "KP_ENTER" => "KEYPAD_ENTER",
        "KP_0" => "KEYPAD_0",
        "KP_1" => "KEYPAD_1",
        "KP_2" => "KEYPAD_2",
        "KP_3" => "KEYPAD_3",
        "KP_4" => "KEYPAD_4",
        "KP_5" => "KEYPAD_5",
        "KP_6" => "KEYPAD_6",
        "KP_7" => "KEYPAD_7",
        "KP_8" => "KEYPAD_8",
        "KP_9" => "KEYPAD_9",
        _ => name,
    }
}
fn key_label(k: &str) -> &str {
    match k {
        "ESCAPE" => "Esc",
        "TAB" => "Tab",
        "CAPSLOCK" => "Caps",
        "DASH" | "KEYPAD_DASH" => "-",
        "EQUALS" => "=",
        "BACKSPACE" => "退格",
        "LEFT_BRACKET" => "[",
        "RIGHT_BRACKET" => "]",
        "BACKSLASH" => "\\",
        "SEMICOLON" => ";",
        "SINGLE_QUOTE" => "'",
        "ENTER" => "回车",
        "LEFT_SHIFT" | "RIGHT_SHIFT" => "Shift",
        "LEFT_CONTROL" | "RIGHT_CONTROL" => "Ctrl",
        "LEFT_ALT" | "RIGHT_ALT" => "Alt",
        "SPACE" => "空格",
        "COMMA" => ",",
        "PERIOD" | "KEYPAD_PERIOD" => ".",
        "FORWARD_SLASH" | "KEYPAD_FORWARD_SLASH" => "/",
        "KEYPAD_ASTERISK" => "×",
        "KEYPAD_PLUS" => "+",
        "LEFT_ARROW" => "←",
        "UP_ARROW" => "↑",
        "DOWN_ARROW" => "↓",
        "RIGHT_ARROW" => "→",
        "INSERT" => "Ins",
        "HOME" => "Home",
        "END" => "End",
        "PAGE_UP" => "PgUp",
        "DELETE" => "Del",
        "PAGE_DOWN" => "PgDn",
        "PRINT_SCREEN" => "PrtSc",
        "BREAK" => "Pause",
        "SCROLL_LOCK" => "ScrLk",
        "LEFT_WINDOWS" | "RIGHT_WINDOWS" => "Win",
        "BACK_TICK" => "`",
        "NUM_LOCK" => "Num",
        "KEYPAD_ENTER" => "回车",
        "LEFT" => "左键",
        "MIDDLE" => "中键",
        "RIGHT" => "右键",
        "BACK" => "侧键1",
        "FORWARD" => "侧键2",
        "SCROLL_UP" => "滚轮 ↑",
        "SCROLL_DOWN" => "滚轮 ↓",
        _ => k.trim_start_matches("KEYPAD_"),
    }
}
pub(super) fn choice_label(mode: i32, bank: usize, i: usize, key: &str) -> &str {
    if bank == 2 {
        glyph(
            mode,
            [0, 1, 2, 3, 9, 10, 15, 16, 7, 8, 4, 6, 13, 11, 12, 14][i],
        )
    } else {
        key_label(key)
    }
}
fn keyboard_binding(key: &str) -> &str {
    match key {
        "LEFT_SHIFT" => "左 Shift",
        "RIGHT_SHIFT" => "右 Shift",
        "LEFT_CONTROL" => "左 Ctrl",
        "RIGHT_CONTROL" => "右 Ctrl",
        "LEFT_ALT" => "左 Alt",
        "RIGHT_ALT" => "右 Alt",
        "LEFT_WINDOWS" => "左 Win",
        "RIGHT_WINDOWS" => "右 Win",
        "NUM_LOCK" => "Num Lock",
        _ => key_label(key),
    }
}

// VDFs may use BACK for the controller's Select button. The mouse's
// BACK and a keyboard Backspace are separate commands.
pub(super) fn canonical_pad(key: &str) -> &str {
    if key.eq_ignore_ascii_case("back") { "SELECT" } else { key }
}

fn pad_label(mode: i32, key: &str) -> Option<&'static str> {
    let key = canonical_pad(key);
    if let Some((label, _)) = picker::STICKS.iter().find(|(_, cmd)| {
        cmd.strip_prefix("xinput_button ").is_some_and(|axis| key.eq_ignore_ascii_case(axis))
    }) {
        return Some(label);
    }
    BANK[2]
        .split([' ', '|'])
        .enumerate()
        .find(|(_, name)| name.eq_ignore_ascii_case(key))
        .map(|(i, name)| choice_label(mode, 2, i, name))
}

// The face in the diagram is the physical input. The small label at
// the far end of its line describes the game-facing command. Steam stores
// that command using Xbox tokens regardless of the selected output.
pub(super) fn diagram_caption(mode: i32, value: &str) -> String {
    if value.contains("  /  ") {
        return output(value);
    }
    if let Some(key) = value.strip_prefix("手柄 · ") {
        if let Some(label) = pad_label(mode, key) {
            return label.to_owned();
        }
    } else if let Some(side) = value.strip_prefix("扳机 · ") {
        if side.eq_ignore_ascii_case("left") {
            return glyph(mode, 15).into();
        }
        if side.eq_ignore_ascii_case("right") {
            return glyph(mode, 16).into();
        }
    } else if value.starts_with("键盘 · ") {
        return mapping_caption(mode, value);
    }
    output(value)
}

// Keep a keyboard letter, the same gamepad letter, and a numpad digit
// distinguishable without changing the underlying Steam command or alias.
pub(super) fn mapping_caption(mode: i32, value: &str) -> String {
    if value.contains("  /  ") {
        return output(value);
    }
    if let Some(key) = value.strip_prefix("手柄 · ")
        && let Some(label) = pad_label(mode, key)
    {
        return format!("手柄 {label}");
    }
    if let Some(name) = value.strip_prefix("键盘 · ") {
        let key = canonical_key(name);
        if key.starts_with("KEYPAD_") || key == "NUM_LOCK" {
            return format!("数字键盘 {}", key_label(key));
        }
        return format!("键盘 {}", keyboard_binding(key));
    }
    output(value)
}

pub(crate) fn macro_caption(u: &Studio, cmd: &str) -> Option<String> {
    let (kind, name) = cmd.split_once(' ')?;
    match kind {
        "xinput_button" => pad_label(output_mode(u), name).map(|s| format!("手柄 {s}")),
        "key_press" if canonical_key(name) == "NUM_LOCK" => Some("Num Lock".into()),
        "key_press" if canonical_key(name).starts_with("KEYPAD_") => {
            Some(format!("Num {}", key_label(canonical_key(name))))
        }
        "key_press" => Some(
            picker::system_view_label(cmd)
                .unwrap_or_else(|| keyboard_binding(canonical_key(name)))
                .to_owned(),
        ),
        "mouse_button" | "mouse_wheel" => Some(key_label(name).to_owned()),
        "controller_action" => picker::mouse_caption(cmd)
            .or_else(|| picker::system_view_label(cmd).map(str::to_owned)),
        _ => None,
    }
}

// Command names come from the user, even if their text coincides with a UI label.
pub(super) fn translated_mapping(mode: i32, value: &str) -> String {
    let text = mapping_caption(mode, value);
    if value.contains("  /  ") { text } else { crate::i18n::tr(&text) }
}

pub(super) fn choice_prefix(bank: usize, key: &str) -> &'static str {
    match bank {
        1 if key.starts_with("SCROLL") => "mouse_wheel",
        1 => "mouse_button",
        2 => "xinput_button",
        _ => "key_press",
    }
}
// Keyboard capture is an editor shortcut for selecting a keyboard output.
pub(super) fn captured_key(mode: i32, text: &str) -> Option<usize> {
    all_choices(mode).iter().position(|(label, cmd)| {
        cmd.strip_prefix("key_press ").is_some_and(|key| {
            key.eq_ignore_ascii_case(canonical_key(text)) || label.eq_ignore_ascii_case(text)
        })
    })
}
#[test]
fn keyboard_capture_never_selects_controller_or_mouse() {
    for mode in 0..3 {
        let choices = all_choices(mode);
        for text in ["A", "B", "X", "Y", "SPACE", "ENTER"] {
            let index = captured_key(mode, text).unwrap();
            assert!(choices[index].1.starts_with("key_press "));
        }
        for (label, _) in &choices {
            if let Some(index) = captured_key(mode, label) {
                assert!(choices[index].1.starts_with("key_press "));
            }
        }
    }
}
pub(super) fn all_choices(mode: i32) -> Vec<(String, String)> {
    let mut out = vec![];
    for (t, s) in BANK.iter().enumerate() {
        for (i, key) in s.split([' ', '|']).enumerate() {
            let label = choice_label(mode, t, i, key);
            let prefix = choice_prefix(t, key);
            out.push((label.to_owned(), format!("{prefix} {key}")));
        }
    }
    out
}
pub(crate) fn choices(t: i32) -> Vec<(String, String)> {
    if !(0..=3).contains(&t) {
        return Vec::new();
    }
    let t = t as usize;
    let commands = all_choices(0);
    let mut items = commands[key_index(t, 0)..key_index(t + 1, 0)].to_vec();
    if t == 0 {
        items.extend_from_slice(&commands[key_index(4, 0)..]);
    }
    items
}

#[test]
fn diagram_labels_follow_the_game_while_input_icons_follow_the_physical_pad() {
    for (mode, south, bumper, trigger) in [(0,"A","LB","RT"),(1,"×","L1","R2"),(2,"B","L","ZR")] {
        assert_eq!(diagram_caption(mode, "手柄 · A"), south);
        assert_eq!(diagram_caption(mode, "手柄 · BACK"), glyph(mode,4));
        assert_eq!(diagram_caption(mode, "手柄 · SELECT"), glyph(mode,4));
        assert_eq!(diagram_caption(mode, "鼠标 · BACK"), output("鼠标 · BACK"));
        assert_eq!(diagram_caption(mode, "手柄 · SHOULDER_LEFT"), bumper);
        assert_eq!(diagram_caption(mode, "扳机 · RIGHT"), trigger);
        assert_eq!(diagram_caption(mode, "自定义  /  手柄 · A"), "自定义");
        assert_eq!(diagram_caption(mode, "键盘 · A"), "键盘 A");
        assert_eq!(diagram_caption(mode, "鼠标 · LEFT"), "左键");
    }
}

#[test]
fn keyboard_and_pad_captions_are_unambiguous_and_keep_aliases() {
    for (mode, south) in [(0, "手柄 A"), (1, "手柄 ×"), (2, "手柄 B")] {
        assert_eq!(mapping_caption(mode, "手柄 · A"), south);
        assert_eq!(mapping_caption(mode, "键盘 · A"), "键盘 A");
        assert_eq!(mapping_caption(mode, "键盘 · KP_7"), "数字键盘 7");
        assert_eq!(mapping_caption(mode, "键盘 · KEYPAD_7"), "数字键盘 7");
        assert_eq!(mapping_caption(mode, "跳跃  /  手柄 · A"), "跳跃");
        assert_ne!(
            mapping_caption(mode, "键盘 · LEFT_CONTROL"),
            mapping_caption(mode, "键盘 · RIGHT_CONTROL")
        );
    }
}

#[test]
fn quick_and_full_picker_write_the_same_keyboard_tokens() {
    let keys = choices(0);
    let num = choices(3);
    for (tab, bank) in [(1, keys), (2, num)] {
        for (_, command) in bank {
            assert!(
                picker::TABS[tab].iter().any(|k| k.1 == command),
                "{command}"
            );
        }
    }
    let names = all_choices(0);
    for key in [
        "KP_0",
        "KP_ENTER",
        "KP_DIVIDE",
        "SLASH",
        "SCROLLLOCK",
        "PRINTSCREEN",
        "PAUSE",
    ] {
        let index = captured_key(0, key).unwrap();
        assert_eq!(names[index].1, format!("key_press {}", canonical_key(key)));
    }
}

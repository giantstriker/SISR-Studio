//! Key positions are independent of the command indices used by the editor.
//! The quick panel and the macro editor paint the same four surfaces.
use super::mapping_keys::{BANK, canonical_key, choice_label, choice_prefix};
use super::*;

pub(super) const QUICK_TABS: [(i32, &str); 4] =
    [(0, "键盘"), (3, "数字键盘"), (1, "鼠标"), (2, "手柄")];

type Rect = (i32, i32, i32, i32);

pub(super) fn draw(f: &mut Frame, mode: i32, tab: i32, area: Rect, selected: &str) {
    let (x, y, w, h) = area;
    let mut deck = (w, h);
    match tab {
        1 => {
            deck.0 = w.min(h * 9 / 10).min(186);
            let (mw, mh) = deck;
            let left = x + (w - mw) / 2;
            let shell = f.boxy(left + mw / 12, y, mw - mw / 12, mh, 0x17222e);
            shell.radius = mw.min(mh) / 3;
            shell.edge = col(0x425669);
            f.tile(left + mw * 54 / 100, y + mh * 63 / 100, 1, mh / 4, 0x354655);
        }
        2 => {
            // Slint preserves the 300 × 200 controller outline's aspect ratio.
            // Size the hit grid from that exact rectangle, too.
            deck.0 = w.min(h * 3 / 2);
            deck.1 = deck.0 * 2 / 3;
            let (pw, ph) = deck;
            let shell = f.tile(x + (w - pw) / 2, y + (h - ph) / 2, pw, ph, 0);
            shell.kind = 16;
            shell.seq = mode;
        }
        3 => {
            deck.0 = w.min(h * 11 / 10).min(240);
        }
        _ => (),
    }
    let (dw, dh) = deck;
    let origin = (x + (w - dw) / 2, y + (h - dh) / 2);
    let selected = selected.split_once(' ').map(|(kind, key)| {
        (
            kind,
            if kind.eq_ignore_ascii_case("key_press") {
                canonical_key(key)
            } else {
                key
            },
        )
    });
    for (bank, rows) in BANK.iter().enumerate() {
        if bank as i32 != tab && !(tab == 0 && bank == 4) {
            continue;
        }
        let start = key_index(bank, 0);
        let mut index = 0;
        for (row, names) in rows.split('|').enumerate() {
            for (slot, key) in names.split_whitespace().enumerate() {
                let (dx, dy, kw, kh) = match tab {
                    1 => mouse(deck, key),
                    2 => gamepad(deck, key, mode),
                    3 => numpad(deck, key),
                    _ => keyboard(deck, key, row as i32, slot as i32),
                };
                let label = choice_label(mode, bank, index, key);
                let on = selected.is_some_and(|(prefix, name)| {
                    prefix.eq_ignore_ascii_case(choice_prefix(bank, key))
                        && name.eq_ignore_ascii_case(key)
                });
                let cap = f.btn(
                    origin.0 + dx,
                    origin.1 + dy,
                    kw,
                    kh,
                    label,
                    format!("key:{}", start + index),
                    if on { BLUE } else { KEY },
                );
                cap.font = match tab {
                    1 if kw < 49 => 10,
                    2 if matches!(key, "SELECT" | "START") => 11,
                    2 if index < 4 || index >= 12 => 14,
                    0 if kw < 34 && label.len() >= 4 && label.is_ascii() => 9,
                    0 if kw < 25 && label.len() >= 3 => 10,
                    0 if kw < 25 || kw < 38 && label.len() >= 4 => 11,
                    3 if kw < 32 && label.len() >= 3 => 10,
                    _ => 12,
                };
                match tab {
                    2 => {
                        cap.radius = if index < 4 || (8..10).contains(&index) {
                            kh / 2
                        } else {
                            5
                        };
                        cap.bold = true;
                        cap.edge = col(if on { 0x97dfff } else { 0x586979 });
                    }
                    1 => {
                        cap.radius = if key == "LEFT" || key == "RIGHT" {
                            kw / 3
                        } else {
                            6
                        }
                    }
                    _ => (),
                }
                index += 1;
            }
        }
    }
}

// Divide from a common origin to avoid cumulative rounding errors on narrow panels.
fn cell(length: i32, divisions: i32, start: i32, span: i32, gap: i32) -> (i32, i32) {
    let at = |i| (i * (length + gap) + divisions / 2) / divisions;
    (at(start), at(start + span) - at(start) - gap)
}

fn keyboard((w, h): (i32, i32), key: &str, row: i32, slot: i32) -> Rect {
    let gap = if w < 470 { 2 } else { 3 };
    let nav = (w / 5).clamp(96, 114);
    let main = w - nav - 7;
    let cluster = match key {
        "PRINT_SCREEN" => Some((0, 0)),
        "SCROLL_LOCK" => Some((1, 0)),
        "BREAK" => Some((2, 0)),
        "INSERT" => Some((0, 1)),
        "HOME" => Some((1, 1)),
        "PAGE_UP" => Some((2, 1)),
        "DELETE" => Some((0, 2)),
        "END" => Some((1, 2)),
        "PAGE_DOWN" => Some((2, 2)),
        "UP_ARROW" => Some((1, 4)),
        "LEFT_ARROW" => Some((0, 5)),
        "DOWN_ARROW" => Some((1, 5)),
        "RIGHT_ARROW" => Some((2, 5)),
        _ => None,
    };
    let line = |r| {
        let (y, height) = cell(h - 6, 6, r, 1, 4);
        (y + if r == 0 { 0 } else { 6 }, height)
    };
    if let Some((col, r)) = cluster {
        let (x, width) = cell(nav, 3, col, 1, gap);
        let (y, height) = line(r);
        return (w - nav + x, y, width, height);
    }
    // 15 units, measured in quarter-key widths. The three letter rows
    // start at 1.5u, 1.75u and 2.25u just like a staggered physical keyboard.
    let (r, left, units) = match key {
        "ESCAPE" => (0, 0, 5),
        "BACK_TICK" => (1, 0, 4),
        "BACKSPACE" => (1, 52, 8),
        "TAB" => (2, 0, 6),
        "BACKSLASH" => (2, 54, 6),
        "CAPSLOCK" => (3, 0, 7),
        "ENTER" => (3, 51, 9),
        "LEFT_SHIFT" => (4, 0, 9),
        "RIGHT_SHIFT" => (4, 49, 11),
        "LEFT_CONTROL" => (5, 0, 6),
        "LEFT_WINDOWS" => (5, 6, 5),
        "LEFT_ALT" => (5, 11, 6),
        "SPACE" => (5, 17, 26),
        "RIGHT_ALT" => (5, 43, 6),
        "RIGHT_WINDOWS" => (5, 49, 5),
        "RIGHT_CONTROL" => (5, 54, 6),
        _ => match row {
            0 => (0, 8 + (slot - 1) * 4 + (slot - 1) / 4 * 2, 4),
            1 => (1, 4 + slot * 4, 4),
            2 => (2, 6 + (slot - 1) * 4, 4),
            3 => (3, 7 + (slot - 1) * 4, 4),
            4 => (4, 9 + (slot - 1) * 4, 4),
            _ => unreachable!("unknown keyboard key {key}"),
        },
    };
    let (x, width) = cell(main, 60, left, units, gap);
    let (y, height) = line(r);
    (x, y, width, height)
}

fn numpad((w, h): (i32, i32), key: &str) -> Rect {
    let (col, row, cols, rows) = match key {
        "NUM_LOCK" => (0, 0, 1, 1),
        "KEYPAD_FORWARD_SLASH" => (1, 0, 1, 1),
        "KEYPAD_ASTERISK" => (2, 0, 1, 1),
        "KEYPAD_DASH" => (3, 0, 1, 1),
        "KEYPAD_PLUS" => (3, 1, 1, 2),
        "KEYPAD_ENTER" => (3, 3, 1, 2),
        "KEYPAD_0" => (0, 4, 2, 1),
        "KEYPAD_PERIOD" => (2, 4, 1, 1),
        _ => {
            let n = key
                .strip_prefix("KEYPAD_")
                .and_then(|digit| digit.parse::<i32>().ok())
                .expect("numeric keypad key")
                - 1;
            (n % 3, 3 - n / 3, 1, 1)
        }
    };
    let (x, width) = cell(w, 4, col, cols, 3);
    let (y, height) = cell(h, 5, row, rows, 4);
    (x, y, width, height)
}

fn gamepad((w, h): (i32, i32), key: &str, mode: i32) -> Rect {
    let side = (h * 15 / 100).min(w / 10);
    let step = side + 3;
    let left = w * 18 / 100;
    let right = w - left;
    let upper = h * 56 / 100;
    let lower = h * if mode == 1 { 74 } else { 68 } / 100;
    // Keep rectangular hit areas clear of the adjacent diamond, including
    // the narrowest dialog and fractional scale factors.
    let inner = w * 42 / 100;
    let (cross, l3) = if mode == 1 {
        ((left, upper), (inner, lower))
    } else {
        ((w * 34 / 100, lower), (left, h * 47 / 100))
    };
    let square = |x, y, size| (x - size / 2, y - size / 2, size, size);
    let shoulder = |x, y| (x - w / 8, y, w / 4, h * 13 / 100);
    let center = |x| (x - w / 12, h * 22 / 100, w / 6, h * 15 / 100);
    match key {
        "TRIGGER_LEFT" => shoulder(left, 0),
        "TRIGGER_RIGHT" => shoulder(right, 0),
        "shoulder_left" => shoulder(left, h * 13 / 100 + 4),
        "shoulder_right" => shoulder(right, h * 13 / 100 + 4),
        "SELECT" => center(w * 41 / 100),
        "START" => center(w * 59 / 100),
        "JOYSTICK_LEFT" => square(l3.0, l3.1, side + 7),
        "JOYSTICK_RIGHT" => square(w - inner, lower, side + 7),
        "DPAD_LEFT" => square(cross.0 - step, cross.1, side),
        "DPAD_RIGHT" => square(cross.0 + step, cross.1, side),
        "DPAD_UP" => square(cross.0, cross.1 - step, side),
        "DPAD_DOWN" => square(cross.0, cross.1 + step, side),
        "A" => square(right, upper + step, side),
        "B" => square(right + step, upper, side),
        "X" => square(right - step, upper, side),
        "Y" => square(right, upper - step, side),
        _ => unreachable!("unknown gamepad key {key}"),
    }
}

fn mouse((w, h): (i32, i32), key: &str) -> Rect {
    let cx = w * 54 / 100;
    let wheel = w * 28 / 100;
    let button = w * 26 / 100;
    let top = h / 14;
    let length = h / 2;
    let side = h * 15 / 100;
    match key {
        "LEFT" => (cx - wheel / 2 - 4 - button, top, button, length),
        "RIGHT" => (cx + wheel / 2 + 4, top, button, length),
        "BACK" => (0, top + length + 12 + side, w / 3, side),
        "FORWARD" => (0, top + length + 8, w / 3, side),
        _ => {
            let r = match key {
                "SCROLL_UP" => 0,
                "MIDDLE" => 1,
                "SCROLL_DOWN" => 2,
                _ => unreachable!("unknown mouse key {key}"),
            };
            let (y, height) = cell(length, 3, r, 1, 3);
            (cx - wheel / 2, top + y, wheel, height)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn caps(mode: i32, tab: i32, w: i32, h: i32, selected: &str) -> BTreeMap<String, Tile> {
        let mut f = Frame::default();
        let commands = all_choices(mode);
        draw(&mut f, mode, tab, (17, 39, w, h), selected);
        let mut buttons = BTreeMap::<String, Tile>::new();
        for t in f.v {
            let Some(id) = t.action.strip_prefix("key:") else {
                continue;
            };
            let (name, cmd) = &commands[id.parse::<usize>().unwrap()];
            assert_eq!(t.label.as_str(), name);
            assert_eq!(t.bg == col(BLUE), cmd.eq_ignore_ascii_case(selected));
            assert!(t.w >= 18 && t.h >= 18, "{cmd} too small at {w}x{h}");
            assert!(
                t.x >= 17 && t.y >= 39 && t.x + t.w <= 17 + w && t.y + t.h <= 39 + h,
                "mode {mode}, {cmd} out of bounds at {w}x{h}"
            );
            for (other, a) in &buttons {
                assert!(
                    a.x + a.w < t.x || t.x + t.w < a.x || a.y + a.h < t.y || t.y + t.h < a.y,
                    "mode {mode}, {cmd} and {other} collide at {w}x{h}"
                );
            }
            assert!(buttons.insert(cmd.clone(), t).is_none(), "duplicate {cmd}");
        }
        buttons
    }

    #[test]
    fn both_palettes_keep_every_key_reachable_without_overlapping() {
        for mode in 0..=2 {
            let commands = all_choices(mode);
            for (w, h) in [
                (406, 140),
                (406, 208),
                (1012, 154),
                (1012, 234),
                (1196, 154),
                (1196, 234),
            ] {
                let mut seen = BTreeMap::new();
                let pad = w * 24 / 100;
                let mouse = w * 15 / 100;
                let numpad = w * 11 / 100;
                for (tab, _) in QUICK_TABS {
                    let width = if w == 406 {
                        w
                    } else {
                        [w - pad - mouse - numpad, mouse, pad, numpad][tab as usize]
                    };
                    for (cmd, button) in caps(mode, tab, width, h, "key_press PAGE_DOWN") {
                        let expected = if cmd.starts_with("key_press KEYPAD_")
                            || cmd == "key_press NUM_LOCK"
                        {
                            3
                        } else if cmd.starts_with("key_press ") {
                            0
                        } else if cmd.starts_with("mouse_") {
                            1
                        } else {
                            2
                        };
                        assert_eq!(tab, expected, "wrong device for {cmd}");
                        assert!(seen.insert(cmd, button).is_none());
                    }
                }
                assert_eq!(seen.len(), commands.len());
                for (i, (_, cmd)) in commands.iter().enumerate() {
                    assert_eq!(seen[cmd].action.as_str(), format!("key:{i}"));
                }
            }
        }
    }

    #[test]
    fn gamepad_hits_stay_separate_between_the_minimum_and_full_widths() {
        let keys: Vec<_> = BANK[2].split([' ', '|']).collect();
        for mode in 0..=2 {
            for w in 210..=312 {
                let h = w * 2 / 3;
                let mut hits = Vec::new();
                for key in &keys {
                    let (x, y, a, b) = gamepad((w, h), key, mode);
                    assert!(x >= 0 && y >= 0 && x + a <= w && y + b <= h);
                    for &(xx, yy, aa, bb) in &hits {
                        assert!(
                            xx + aa < x || x + a < xx || yy + bb < y || y + b < yy,
                            "overlapping hit on {key} at width {w}, mode {mode}"
                        );
                    }
                    hits.push((x, y, a, b));
                }
            }
        }
    }

    #[test]
    fn key_locations_match_physical_controls_and_command_families() {
        let kb = caps(0, 0, 406, 162, "key_press A");
        let key = |name: &str| &kb[&format!("key_press {name}")];
        assert!(key("Q").x < key("A").x && key("A").x < key("Z").x);
        assert!(key("INSERT").x > key("ENTER").x + key("ENTER").w);
        assert_eq!(key("PAGE_DOWN").x, key("PAGE_UP").x);
        assert_eq!(key("UP_ARROW").x, key("DOWN_ARROW").x);
        assert!(key("UP_ARROW").y < key("LEFT_ARROW").y);
        let num = caps(0, 3, 122, 162, "key_press KEYPAD_ENTER");
        assert!(num["key_press KEYPAD_0"].w > num["key_press KEYPAD_1"].w);
        assert!(num["key_press KEYPAD_PLUS"].h > num["key_press KEYPAD_7"].h);
        assert!(num["key_press KEYPAD_ENTER"].h > num["key_press KEYPAD_3"].h);
        let mouse = caps(0, 1, 156, 162, "mouse_wheel SCROLL_DOWN");
        let middle = &mouse["mouse_button MIDDLE"];
        assert!(
            mouse["mouse_button LEFT"].x < middle.x && middle.x < mouse["mouse_button RIGHT"].x
        );
        assert!(
            mouse["mouse_wheel SCROLL_UP"].y < middle.y
                && middle.y < mouse["mouse_wheel SCROLL_DOWN"].y
        );
        assert!(mouse["mouse_button FORWARD"].y < mouse["mouse_button BACK"].y);
        for mode in 0..=2 {
            let pad = caps(mode, 2, 252, 162, "xinput_button a");
            let p = |name: &str| &pad[&format!("xinput_button {name}")];
            assert_eq!(p("A").label.as_str(), ["A", "×", "B"][mode as usize]);
            assert!(p("A").y > p("B").y && p("Y").y < p("B").y && p("X").x < p("B").x);
            assert_eq!(p("JOYSTICK_LEFT").y == p("JOYSTICK_RIGHT").y, mode == 1);
            assert!(p("TRIGGER_LEFT").y < p("shoulder_left").y);
        }
    }
}

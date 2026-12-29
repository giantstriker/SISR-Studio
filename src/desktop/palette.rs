//! Key positions are independent of the command indices used by the editor.
//! The quick panel and the macro editor paint the same four surfaces.
use super::mapping_keys::{BANK, canonical_key, choice_label, choice_prefix};
use super::*;

pub(super) const QUICK_TABS: [(i32, &str); 4] =
    [(0, "键盘"), (3, "数字键盘"), (1, "鼠标"), (2, "手柄")];

type Rect = (i32, i32, i32, i32);

pub(super) enum Surface {
    Quick,
    Macro,
}

pub(super) fn draw(
    f: &mut Frame,
    mode: i32,
    tab: i32,
    area: Rect,
    selected: &str,
    art: Image,
    surface: Surface,
) {
    let quick = matches!(surface, Surface::Quick);
    let (x, y, w, h) = area;
    let mut deck = (w, h);
    match tab {
        1 => {
            let mw = (w / 3).min(h * 100 / 180);
            mouse_art(f, x + (w - mw) / 2, y + (h - mw * 180 / 100) / 2, mw);
        }
        2 => {
            let (ax, ay, aw, ah) = pad_rect((w, h), mode);
            let t = f.tile(x + ax, y + ay, aw, ah, 0);
            t.kind = 1;
            t.photo = art;
        }
        3 => {
            deck.0 = w.min(h * 11 / 10).min(240);
        }
        _ => (),
    }
    let (dw, dh) = deck;
    let origin = (x + (w - dw) / 2, y + (h - dh) / 2);
    let binding = selected;
    let selected = selected.split_once(' ').map(|(kind, key)| {
        (
            kind,
            if kind.eq_ignore_ascii_case("key_press") {
                canonical_key(key)
            } else if kind.eq_ignore_ascii_case("xinput_button") {
                super::mapping_keys::canonical_pad(key)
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
                    1 => mouse(deck, key, quick),
                    2 => gamepad(deck, index, mode),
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
                    if on {
                        BLUE
                    } else {
                        match tab {
                            1 => 0x252b35,
                            2 => ROW,
                            _ => KEY,
                        }
                    },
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
                    2 | 1 => {
                        cap.radius = if tab == 2 && (index < 4 || (8..12).contains(&index)) {
                            kh / 2
                        } else {
                            3
                        };
                        cap.bold = true;
                        cap.edge = col(if on { 0x97dfff } else { 0x465361 });
                        if tab == 2 {
                            cap.font = if (10..12).contains(&index) { 10 } else { 12 };
                        }
                    }
                    _ => (),
                }
                index += 1;
            }
        }
    }
    if tab == 1 && quick {
        mouse_motions(f, area, binding);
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

fn pad_rect((w, h): (i32, i32), mode: i32) -> Rect {
    let width = w.min((h - 40) * 1000 / pad_art_height(mode));
    let height = width * pad_art_height(mode) / 1000;
    ((w - width) / 2, 40 + (h - 40 - height) / 2, width, height)
}

fn gamepad(size: (i32, i32), i: usize, mode: i32) -> Rect {
    let (x, y, w, _) = pad_rect(size, mode);
    let ((ax, ay, aw, _), buttons) = picker_pad_layout(mode);
    let (bx, by, bw, bh) = buttons[i];
    let mut cx = x + (bx + bw / 2 - ax) * w / aw;
    let mut cy = y + (by + bh / 2 - ay) * w / aw;
    // Preserve the artwork anchors, spreading close neighbours for small hit targets.
    let points = pad_points(mode);
    let (ww, hh) = match i {
        4..=7 => {
            cx = x + w / 2 + if i % 2 == 0 { -1 } else { 1 } * (w * 27 / 100).max(60);
            cy = y - 10 - if i >= 6 { 20 } else { 0 };
            ((w / 5).max(38), 18)
        }
        10..=11 => {
            cx = x + w / 2 + if i == 10 { -19 } else { 19 };
            cy = y - 10;
            (34, 18)
        }
        8..=9 => {
            if i == 9 && mode != 1 {
                cx = cx.max(
                    x + w * points[9].0 / 1000
                        + 39
                        + (20 - w * (points[9].0 - points[7].0) / 1000).max(0),
                );
                cy = cy.max(y + 50);
            }
            (20, 20)
        }
        _ => {
            let (px, py) = if i >= 12 {
                points[9]
            } else {
                (points[0].0, points[1].1)
            };
            let off = 19.max(w * 52 / 1000);
            cx = x
                + w * px / 1000
                + match i {
                    2 | 12 => -off,
                    1 | 15 => off,
                    _ => 0,
                };
            cy = y
                + w * py / 1000
                + match i {
                    3 | 13 => -off,
                    0 | 14 => off,
                    _ => 0,
                };
            if mode != 1 {
                if i >= 12 {
                    cx += (20 - w * (px - points[7].0) / 1000).max(0);
                    cy += (20 - w * (py - points[7].1) / 1000).max(0);
                } else {
                    cx = cx.max(
                        x + w * points[9].0 / 1000
                            + 67
                            + if i == 1 {
                                19
                            } else if i == 2 {
                                -19
                            } else {
                                0
                            },
                    );
                    cy += (30 - w * py / 1000).max(0);
                }
            }
            (18, 18)
        }
    };
    (cx - ww / 2, cy - hh / 2, ww, hh)
}

pub(super) fn mouse_art(f: &mut Frame, x: i32, y: i32, w: i32) {
    f.tile(x, y, w, w * 180 / 100, 0).kind = 16;
}

// Coordinate actions need a parameter dialog, so they must not be appended
// to BANK (its numeric indices are also used for recording and macro keys).
fn mouse_motions(f: &mut Frame, (x, y, w, h): Rect, current: &str) {
    let selected = picker::mouse_motion(current).map(|(cmd, ..)| cmd);
    for (i, &(name, cmd, ..)) in picker::MOUSE_MOTIONS.iter().enumerate() {
        let (width, height) = mouse_button_size(w, h);
        let on = selected == Some(cmd);
        let button = f.btn(
            x + w - width,
            y + (3 + i as i32) * (h - height) / 4,
            width,
            height,
            name,
            format!("mousecoord:{i}"),
            if on { BLUE } else { 0x252b35 },
        );
        button.font = 12;
        button.bold = true;
        button.edge = col(if on { 0x97dfff } else { 0x465361 });
    }
}

fn mouse_button_size(w: i32, h: i32) -> (i32, i32) {
    (
        (w - (w / 3).min(h * 100 / 180)) / 2 - 5,
        (h / 5 - 4).min(36),
    )
}

fn mouse((w, h): (i32, i32), key: &str, quick: bool) -> Rect {
    let idx = picker::TABS[3]
        .iter()
        .position(|item| item.1.split_whitespace().last() == Some(key))
        .unwrap();
    let (width, height) = mouse_button_size(w, h);
    if idx < 5 {
        (0, idx as i32 * (h - height) / 4, width, height)
    } else if quick {
        // Centre the wheel targets around the wheel in the top half.
        let row = (idx as i32 - 5) * 2 + 1;
        (w - width, row * (h - height) / 8, width, height)
    } else {
        (
            w - width,
            (h - height) / 4 + (idx as i32 - 5) * (height + 4),
            width,
            height,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn legacy_back_and_select_highlight_the_same_controller_button() {
        for mode in 0..3 {
            for token in ["BACK", "select"] {
                let mut f = Frame::default();
                draw(&mut f,mode,2,(17,39,406,210),&format!("xinput_button {token}"),
                    Image::default(),Surface::Quick);
                let keys = f.v.iter().filter(|t| t.bg == col(BLUE) && t.action.starts_with("key:"))
                    .map(|t|t.label.as_str()).collect::<Vec<_>>();
                assert_eq!(keys,[super::super::glyph(mode,4)]);
            }
        }
    }

    fn caps(mode: i32, tab: i32, w: i32, h: i32, selected: &str) -> BTreeMap<String, Tile> {
        let mut f = Frame::default();
        let commands = all_choices(mode);
        draw(
            &mut f,
            mode,
            tab,
            (17, 39, w, h),
            selected,
            Image::default(),
            if w == 406 {
                Surface::Quick
            } else {
                Surface::Macro
            },
        );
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
    fn compact_mouse_keeps_nine_separate_targets_and_one_matching_command() {
        for height in 140..=208 {
            for (selected, command) in [
                "controller_action MOUSE_POSITION 120 60",
                "controller_action MOUSE_DELTA -28 0",
            ]
            .iter()
            .enumerate()
            {
                let mut f = Frame::default();
                let area = (7, 11, 406, height);
                draw(
                    &mut f,
                    1,
                    1,
                    area,
                    command,
                    Image::default(),
                    Surface::Quick,
                );
                let mut buttons = Vec::<&Tile>::new();
                for t in &f.v {
                    if t.action.is_empty() {
                        continue;
                    }
                    assert!(t.x >= 7 && t.x + t.w <= 413 && t.y >= 11 && t.y + t.h <= 11 + height);
                    assert_eq!(
                        t.bg == col(BLUE),
                        t.action == format!("mousecoord:{selected}")
                    );
                    for a in &buttons {
                        assert!(
                            a.x + a.w < t.x
                                || t.x + t.w < a.x
                                || a.y + a.h < t.y
                                || t.y + t.h < a.y,
                            "mouse buttons {} and {} overlap at {height}",
                            a.label,
                            t.label
                        );
                    }
                    buttons.push(t);
                }
                assert_eq!(buttons.len(), 9);
                let wheel = buttons.iter().find(|b| b.label == "滚轮 ↓").unwrap();
                assert!(wheel.y + wheel.h < buttons[7].y && buttons[7].y < buttons[8].y);
                assert_eq!(buttons[7].x, wheel.x);
                assert_eq!(buttons[8].w, wheel.w);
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
                for (index, key) in keys.iter().enumerate() {
                    let (x, y, a, b) = gamepad((w, h), index, mode);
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
            mouse["mouse_button LEFT"].y < middle.y && middle.y < mouse["mouse_button RIGHT"].y
        );
        assert!(mouse["mouse_wheel SCROLL_UP"].x > middle.x);
        assert!(mouse["mouse_wheel SCROLL_UP"].y < mouse["mouse_wheel SCROLL_DOWN"].y);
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

//! Compile a single PS4 Steam layout once. No implicit pass-through or per-frame VDF parsing.
use crate::vdf::{self, Entry};
use std::collections::{HashMap, HashSet};
type Res<T> = Result<T, String>;
#[derive(Clone, Copy, Debug)]
struct Stick {
    source: usize,
    invert: [bool; 2],
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub(super) model: i32,
    // Indices 0..=17 match Sony::read; 18 and 19 are the split touch clicks.
    keys: [u16; 20],
    sticks: [Option<Stick>; 2],
    triggers: [Option<usize>; 2],
}

fn unsupported(name: &str) -> String {
    format!("本地映射不支持或无法确定「{name}」，已拒绝此布局")
}
fn check(e: &Entry, names: &[&str]) -> Res<()> {
    if e.value.is_some() {
        return Err(unsupported(&e.name));
    }
    let mut seen = HashSet::new();
    for c in &e.children {
        let key = c.name.to_ascii_lowercase();
        if !names.contains(&key.as_str()) || (key != "group" && !seen.insert(key)) {
            return Err(unsupported(&c.name));
        }
    }
    Ok(())
}
fn required<'a>(e: &'a Entry, key: &str) -> Res<&'a Entry> {
    e.get(key).ok_or_else(|| unsupported(key))
}
fn binding(input: &Entry) -> Res<Option<String>> {
    check(input, &["activators", "disabled_activators"])?;
    let Some(a) = input.get("activators") else {
        return Ok(None);
    };
    check(a, &["full_press"])?;
    let Some(full) = a.get("full_press") else {
        return Ok(None);
    };
    check(full, &["bindings", "settings"])?;
    if let Some(s) = full.get("settings") {
        check(s, &["haptic_intensity"])?;
    }
    let b = required(full, "bindings")?;
    check(b, &["binding"])?;
    if b.children.is_empty() {
        return Ok(None);
    }
    let raw = b.text("binding");
    let mut parts = raw.split(',');
    let mut words = parts.next().unwrap_or_default().split_whitespace();
    if !words
        .next()
        .is_some_and(|k| k.eq_ignore_ascii_case("xinput_button"))
        || parts.any(|v| !v.trim().is_empty())
    {
        return Err(unsupported(raw));
    }
    let key = words
        .next()
        .ok_or_else(|| unsupported(raw))?
        .to_ascii_lowercase();
    if words.next().is_some() {
        return Err(unsupported(raw));
    }
    Ok(Some(key))
}
fn button(key: &str) -> Res<u16> {
    Ok(match key {
        "dpad_up" => 1,
        "dpad_down" => 2,
        "dpad_left" => 4,
        "dpad_right" => 8,
        "start" => 16,
        "select" | "back" => 32,
        "joystick_left" => 64,
        "joystick_right" => 128,
        "shoulder_left" => 256,
        "shoulder_right" => 512,
        "guide" => 1024,
        "a" => 4096,
        "b" => 8192,
        "x" => 16384,
        "y" => 32768,
        _ => return Err(unsupported(key)),
    })
}
fn source(which: &str, key: &str) -> Res<usize> {
    Ok(match (which, key) {
        ("button_diamond", "button_a") => 0,
        ("button_diamond", "button_b") => 1,
        ("button_diamond", "button_x") => 2,
        ("button_diamond", "button_y") => 3,
        ("switch", "button_back" | "button_menu") => 4,
        ("switch", "button_guide") => 5,
        ("switch", "button_start" | "button_escape") => 6,
        ("joystick", "click") => 7,
        ("right_joystick", "click") => 8,
        ("switch", "left_bumper" | "button_shoulder_left") => 9,
        ("switch", "right_bumper" | "button_shoulder_right") => 10,
        ("dpad", "dpad_north") => 11,
        ("dpad", "dpad_south") => 12,
        ("dpad", "dpad_west") => 13,
        ("dpad", "dpad_east") => 14,
        ("center_trackpad", "click") => 17,
        ("left_trackpad", "click") => 18,
        ("right_trackpad", "click") => 19,
        _ => return Err(unsupported(key)),
    })
}
fn setting<'a>(settings: Option<&'a Entry>, key: &str) -> Res<Option<&'a str>> {
    settings
        .and_then(|s| s.get(key))
        .map(|v| v.value.as_deref().ok_or_else(|| unsupported(key)))
        .transpose()
}
fn flag(s: Option<&Entry>, key: &str) -> Res<bool> {
    match setting(s, key)? {
        None | Some("0") => Ok(false),
        Some("1") => Ok(true),
        _ => Err(unsupported(key)),
    }
}
impl Layout {
    pub fn parse(text: &str) -> Res<Self> {
        let roots = vdf::read_all(text)?;
        let [root] = roots.as_slice() else {
            return Err(unsupported("controller_mappings"));
        };
        if !root.name.eq_ignore_ascii_case("controller_mappings") {
            return Err(unsupported(&root.name));
        }
        check(
            root,
            &[
                "version",
                "revision",
                "title",
                "description",
                "creator",
                "progenitor",
                "url",
                "export_type",
                "controller_type",
                "controller_caps",
                "major_revision",
                "minor_revision",
                "timestamp",
                "localization",
                "actions",
                "group",
                "preset",
                "settings",
            ],
        )?;
        if !root
            .text("controller_type")
            .eq_ignore_ascii_case("controller_ps4")
            || root.text("version") != "3"
        {
            return Err(unsupported("需要 PS4 v3 布局"));
        }
        if let Some(a) = root.get("actions") {
            check(a, &["default"])?;
            let d = required(a, "default")?;
            check(d, &["title", "legacy_set"])?;
            if d.text("legacy_set") != "1" {
                return Err(unsupported("actions"));
            }
        }
        if let Some(s) = root.get("settings") {
            check(s, &["left_trackpad_mode", "right_trackpad_mode"])?;
            if s.children.iter().any(|v| v.value.as_deref() != Some("0")) {
                return Err(unsupported("trackpad_mode"));
            }
        }
        let preset = required(root, "preset")?;
        check(preset, &["id", "name", "group_source_bindings"])?;
        let mut groups = HashMap::new();
        for g in root.all("group") {
            let id = g.text("id");
            if id.parse::<u32>().is_err() || groups.insert(id, g).is_some() {
                return Err(unsupported("group id"));
            }
        }
        let mut out = Layout::default();
        let mut sources = HashSet::new();
        for link in &required(preset, "group_source_bindings")?.children {
            let Some(group) = groups.remove(link.name.as_str()) else {
                return Err(unsupported(&link.name));
            };
            let raw = link
                .value
                .as_deref()
                .ok_or_else(|| unsupported(&link.name))?;
            let parts: Vec<_> = raw.split_whitespace().collect();
            let [which, state] = parts.as_slice() else {
                return Err(unsupported(raw));
            };
            if *state == "inactive" {
                continue;
            }
            if *state != "active" || !sources.insert(*which) {
                return Err(unsupported(raw));
            }
            out.compile(which, group)?;
        }
        if out.keys.iter().all(|m| *m == 0)
            && out.sticks.iter().all(Option::is_none)
            && out.triggers == [None, None]
        {
            return Err(unsupported("没有可映射的输入"));
        }
        Ok(out)
    }

    fn compile(&mut self, which: &str, g: &Entry) -> Res<()> {
        check(
            g,
            &["id", "mode", "name", "description", "inputs", "settings"],
        )?;
        let s = g.get("settings");
        let mut allowed = vec!["haptic_intensity"];
        let index = usize::from(which.starts_with("right_"));
        let inputs = required(g, "inputs")?;
        if inputs.value.is_some() {
            return Err(unsupported("inputs"));
        }
        match (which, g.text("mode")) {
            ("joystick" | "right_joystick", "joystick_move") => {
                allowed.extend(["invert_x", "invert_y", "output_joystick"]);
                let dst = match setting(s, "output_joystick")? {
                    None => index,
                    Some("0") => 0,
                    Some("1") => 1,
                    _ => return Err(unsupported("output_joystick")),
                };
                let stick = Stick {
                    source: index,
                    invert: [flag(s, "invert_x")?, flag(s, "invert_y")?],
                };
                if self.sticks[dst].replace(stick).is_some() {
                    return Err(unsupported("多个摇杆映射到同一轴"));
                }
            }
            ("left_trigger" | "right_trigger", "trigger") => {
                allowed.push("output_trigger");
                check(inputs, &["click"])?;
                let click = inputs.get("click").map(binding).transpose()?.flatten();
                let target = match click.as_deref() {
                    None => None,
                    Some("trigger_left") => Some(0),
                    Some("trigger_right") => Some(1),
                    Some(k) => return Err(unsupported(k)),
                };
                let analog = match setting(s, "output_trigger")? {
                    None => target,
                    Some("1") => Some(0),
                    Some("2") => Some(1),
                    Some("0") => None,
                    _ => return Err(unsupported("output_trigger")),
                };
                if target.is_some() && analog != target {
                    return Err(unsupported("扳机数字与模拟输出不一致"));
                }
                if let Some(dst) = analog {
                    if self.triggers[dst].replace(index).is_some() {
                        return Err(unsupported("多个扳机映射到同一轴"));
                    }
                }
                if let Some(s) = s {
                    check(s, &allowed)?;
                }
                return Ok(());
            }
            ("dpad", "dpad") => {
                allowed.push("requires_click");
                if flag(s, "requires_click")? {
                    return Err(unsupported("requires_click"));
                }
            }
            ("button_diamond", "four_buttons")
            | ("switch", "switches")
            | ("left_trackpad" | "right_trackpad" | "center_trackpad", "single_button") => {}
            _ => return Err(unsupported(&format!("{} {}", which, g.text("mode")))),
        }
        if let Some(s) = s {
            check(s, &allowed)?;
        }
        let mut seen = HashSet::new();
        for input in &inputs.children {
            let i = source(which, &input.name.to_ascii_lowercase())?;
            if !seen.insert(i) {
                return Err(unsupported(&input.name));
            }
            if let Some(key) = binding(input)? {
                self.keys[i] = button(&key)?;
            }
        }
        Ok(())
    }

    pub fn swap_test() -> Res<Self> {
        let mut layout = Self::parse(include_str!("../../templates/gamepad.vdf"))?;
        layout.keys[0] = button("b")?;
        layout.keys[1] = button("a")?;
        Ok(layout)
    }

    pub fn map(&self, report: &[u8; 64]) -> Res<[u8; 12]> {
        if report[5] & 15 > 8 {
            return Err("DS4 方向帽无效".into());
        }
        let ((bits, _), touch) = super::Sony::Ps4
            .read(report, &[false; crate::stick::COUNT])
            .ok_or("无效的 DS4 USB 报告")?;
        let mut frame = [0u8; 12];
        let mut buttons = 0u16;
        for (down, mask) in bits[..18].iter().zip(&self.keys[..18]) {
            if *down {
                buttons |= *mask;
            }
        }
        if let Some(t) = touch.filter(|t| t.click) {
            for (down, mask) in t.halves().iter().zip(&self.keys[18..]) {
                if *down {
                    buttons |= *mask;
                }
            }
        }
        frame[..2].copy_from_slice(&buttons.to_le_bytes());
        for i in 0..2 {
            if let Some(src) = self.triggers[i] {
                frame[2 + i] = report[8 + src];
            }
            if let Some(stick) = self.sticks[i] {
                for j in 0..2 {
                    let raw = i32::from(report[1 + 2 * stick.source + j]) - 128;
                    let flip = (j == 1) ^ stick.invert[j];
                    let v = if flip { -raw } else { raw };
                    let max = if raw < 0 { 128 } else { 127 };
                    let scaled = if v < 0 {
                        v * 32768 / max
                    } else {
                        v * 32767 / max
                    };
                    let offset = 4 + 4 * i + 2 * j;
                    frame[offset..offset + 2].copy_from_slice(&(scaled as i16).to_le_bytes());
                }
            }
        }
        Ok(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const FIXTURE: &str = include_str!("../../examples/controller-test.vdf");
    fn neutral() -> [u8; 64] {
        let mut r = [0; 64];
        r[..6].copy_from_slice(&[1, 128, 128, 128, 128, 8]);
        r
    }
    #[test]
    fn ds4_swap_and_endpoints() {
        let l = Layout::swap_test().unwrap();
        let mut r = neutral();
        assert_eq!(l.map(&r).unwrap(), [0; 12]);
        r[5] = 0x28;
        assert_eq!(&l.map(&r).unwrap()[..2], &[0, 32]);
        r[5] = 0x41;
        r[1..5].copy_from_slice(&[0, 0, 255, 255]);
        r[8..10].copy_from_slice(&[19, 217]);
        assert_eq!(
            l.map(&r).unwrap(),
            [9, 16, 19, 217, 0, 128, 255, 127, 255, 127, 0, 128]
        );
        r[0] = 2;
        assert!(l.map(&r).is_err());
    }
    #[test]
    fn fixture_remap_and_no_passthrough() {
        let text = FIXTURE
            .replace("xinput_button A,", "xinput_button Y,")
            .replace("right_joystick active", "right_joystick inactive")
            .replace("right_trigger active", "right_trigger inactive");
        let l = Layout::parse(&text).unwrap();
        let mut r = neutral();
        r[5] = 0x28;
        r[3] = 255;
        r[9] = 155;
        assert_eq!(l.map(&r).unwrap(), [0, 128, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    }
    #[test]
    fn unsupported_is_not_forwarded() {
        for text in [
            FIXTURE.replace("xinput_button A,", "key_press A,"),
            FIXTURE.replace("Full_Press", "Long_Press"),
            FIXTURE.replace("joystick_move", "joystick_mouse"),
            FIXTURE.replace("right_trigger active", "left_trigger active"),
            FIXTURE.replace("button_diamond active", "button_diamond active extra"),
        ] {
            assert!(Layout::parse(&text).is_err());
        }
    }
}

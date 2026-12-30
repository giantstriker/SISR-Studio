//! Render the actual, active inputs in the in-memory document. A key is
//! identified by its physical position, never by a translated button label.
use super::super::*;
use crate::profile;
use std::collections::{BTreeMap, HashMap};

#[derive(Ord, PartialOrd, PartialEq, Eq)]
struct Key {
    group: usize,
    source: String,
    shifted: bool,
    slot: usize,
    button: String,
    trigger: usize,
    press: String,
}
pub(super) struct Row {
    pub input: String,
    pub press: String,
    // A binding used by a single set shouldn't allocate a String per set.
    pub outputs: BTreeMap<usize, String>,
}
type Table = BTreeMap<Key, Row>;

fn slot(source: &str, key: &str) -> usize {
    let labels: &[&str] = match source {
        "button_diamond" => &["下方键", "右方键", "左方键", "上方键"],
        "dpad" => &["方向上", "方向下", "方向左", "方向右"],
        "switch" => &[
            "左肩键",
            "右肩键",
            "返回",
            "菜单",
            "左背键",
            "右背键",
            "截屏键",
        ],
        _ => &[],
    };
    if key.is_empty() {
        return 0;
    }
    labels.iter().position(|&l| l == key).map_or(99, |i| i + 1)
}

fn button(pad: i32, group: &str, key: &str) -> String {
    if key.is_empty() {
        return name_of(group);
    }
    let text = pages::input_label_for(pad, group, key);
    let prefix = match group {
        "button_diamond" | "switch" | "dpad" => false,
        _ => {
            matches!(
                key,
                "touch"
                    | "click"
                    | "edge"
                    | "doubletap"
                    | "trigger_analog"
                    | "soft_pull"
                    | "full_pull"
            ) || key.starts_with("touch_menu_button_")
                || key.starts_with("scroll_wheel_list_")
                || key.starts_with("scroll_")
                || key.starts_with("dpad_") && key.len() > 10
                || text == key
        }
    };
    if prefix {
        format!("{} · {text}", name_of(group))
    } else {
        text
    }
}

fn row<'a>(
    table: &'a mut Table,
    pad: i32,
    source: &str,
    shifted: bool,
    key: &str,
    trigger: &str,
) -> &'a mut Row {
    let physical = if key.is_empty() {
        String::new()
    } else {
        profile::source(source, key)
    };
    let press = match trigger.to_ascii_lowercase().as_str() {
        "hold_press" => "long_press".into(),
        "release_press" => "release".into(),
        other => other.to_owned(),
    };
    let id = Key {
        group: layout::SOURCES
            .iter()
            .position(|&(s, _)| s == source)
            .unwrap_or(usize::MAX),
        source: source.into(),
        shifted,
        slot: slot(source, &physical),
        button: physical,
        trigger: layout::ACTS
            .iter()
            .position(|&(a, _)| a.eq_ignore_ascii_case(&press))
            .unwrap_or(99),
        press,
    };
    table.entry(id).or_insert_with(|| Row {
        input: button(pad, source, key),
        press: if trigger.is_empty() {
            tr("行为")
        } else {
            bindings::trigger_label(trigger)
        },
        outputs: BTreeMap::new(),
    })
}
impl Row {
    fn push(&mut self, set: usize, text: &str) {
        if text.is_empty() {
            return;
        }
        let cell = self.outputs.entry(set).or_default();
        if !cell.is_empty() {
            cell.push_str("   ·   ");
        }
        cell.push_str(text);
    }
}

fn chord(pad: i32, act: &Entry) -> Option<String> {
    if !act.name.eq_ignore_ascii_case("chord") {
        return None;
    }
    let settings = act.get("settings")?;
    let legacy = settings.text("chord_button");
    let Some(mut bits) = settings
        .text(advanced::GYRO_MASK)
        .parse::<i64>()
        .ok()
        .or_else(|| modifier_mask(legacy))
    else {
        return (!legacy.is_empty()).then(|| legacy.to_owned());
    };
    let mut labels = vec![];
    for (i, (key, _)) in CHORD.iter().enumerate() {
        if let Some(mask) = modifier_mask(key)
            && bits & mask != 0
        {
            labels.push(tr(modifier_label(pad, i)));
            bits &= !mask;
        }
    }
    if bits != 0 {
        labels.push(tr("其他修饰键"));
    }
    (!labels.is_empty()).then(|| labels.join(" + "))
}

pub(in crate::desktop::layout_editor) fn command(
    raw: &str,
    titles: &HashMap<u32, String>,
) -> Option<String> {
    let mut fields = raw.split(',');
    let cmd = fields.next()?.trim();
    if cmd.is_empty() || profile::placeholder(cmd) || cmd.eq_ignore_ascii_case("empty_binding") {
        return None;
    }
    let mut parts = cmd.split_whitespace();
    let kind = parts.next()?.to_ascii_lowercase();
    let arg = parts.next().unwrap_or("");
    let label = if let Some(id) = profile::preset_id(cmd) {
        let target = titles.get(&id).cloned().unwrap_or_else(|| format!("#{id}"));
        format!("{} → {target}", tr("切换操作集"))
    } else if kind == "mode_shift" {
        format!("{} → {}", tr("模式切换"), name_of(arg))
    } else if kind == "game_action" {
        format!("{} · {}", tr("游戏动作"), parts.next().unwrap_or(arg))
    } else if let Some(n) = picker::player_number(cmd) {
        format!("{} {n}", tr("玩家"))
    } else if let Some(label) = picker::system_view_label(cmd) {
        tr(label)
    } else if let Some(text) = picker::mouse_caption(cmd) {
        tr(&text)
    } else if let Some((name, _)) = picker::MEDIA
        .iter()
        .chain(picker::STICKS)
        .chain(picker::DEVICE_ACTIONS)
        .find(|(_, c)| c.eq_ignore_ascii_case(cmd))
    {
        tr(name)
    } else if let Some((name, _, _)) = picker::POWER
        .iter()
        .find(|(_, c, _)| c.eq_ignore_ascii_case(cmd))
    {
        tr(name)
    } else if let Some(device) = match kind.as_str() {
        "key_press" => Some("键盘"),
        "mouse_button" | "mouse_wheel" => Some("鼠标"),
        "xinput_button" | "xinput_trigger" => Some("手柄"),
        _ => None,
    } {
        let shown = picker::TABS
            .iter()
            .flat_map(|tab| tab.iter())
            .find(|k| k.1.eq_ignore_ascii_case(cmd))
            .map(|k| tr(k.0))
            .unwrap_or_else(|| match kind.as_str() {
                "key_press" => arg.into(),
                "xinput_trigger" => tr(&output(&format!("扳机 · {arg}"))),
                _ => tr(&output(arg)),
            });
        if device == "鼠标" && shown.starts_with(&tr("鼠标")) {
            shown
        } else {
            format!("{} · {shown}", tr(device))
        }
    } else {
        // Keep an unfamiliar command visible instead of calling it unbound.
        cmd.to_owned()
    };
    let alias = fields.next().unwrap_or("").trim();
    Some(if alias.is_empty() || alias.eq_ignore_ascii_case(&label) {
        label
    } else {
        format!("{label}  ({alias})")
    })
}

fn behavior(source: &str, group: &Entry, preset: &Entry, linked: Option<&Entry>) -> Option<String> {
    if let Some(menu) = linked {
        return Some(format!(
            "{} · {}",
            mode_name(source, menu.text("mode")),
            menus::title(menu)
        ));
    }
    if let Some(name) = group
        .get("gameactions")
        .map(|g| g.text(preset.text("name")))
        .filter(|s| !s.is_empty())
    {
        return Some(format!("{} · {name}", tr("游戏动作")));
    }
    let mode = group.text("mode");
    let setting = |key| group.get("settings").map_or("", |s| s.text(key));
    Some(match (source, mode) {
        (_, "" | "disabled" | "switches")
        | ("button_diamond", "four_buttons" | "buttons")
        | ("dpad", "dpad") => return None,
        (_, "trigger") => tr(match setting("output_trigger") {
            "1" => "左扳机",
            "2" => "右扳机",
            _ => return None,
        }),
        (_, "joystick_move") => match setting("output_joystick") {
            "0" => tr("左摇杆"),
            "1" => tr("右摇杆"),
            "2" => tr("鼠标"),
            _ => mode_name(source, mode),
        },
        _ => mode_name(source, mode),
    })
}

pub(super) fn collect(p: &Profile, pad: i32) -> Result<Vec<Row>> {
    let mut table = Table::new();
    let root = crate::vdf::read(&p.text)?;
    let groups: HashMap<_, _> = root.all("group").map(|g| (g.text("id"), g)).collect();
    let titles: HashMap<u32, _> = p
        .sets
        .iter()
        .filter_map(|s| Some((s.id.parse().ok()?, crate::i18n::set_title(&s.title))))
        .collect();

    // Basic positions stay visible even on a completely blank layout.
    for (source, keys) in [
        (
            "button_diamond",
            ["button_a", "button_b", "button_x", "button_y"],
        ),
        (
            "switch",
            [
                "left_bumper",
                "right_bumper",
                "button_menu",
                "button_escape",
            ],
        ),
        (
            "dpad",
            ["dpad_north", "dpad_south", "dpad_west", "dpad_east"],
        ),
    ] {
        for key in keys {
            row(&mut table, pad, source, false, key, "Full_Press");
        }
    }
    for source in [
        "left_trigger",
        "right_trigger",
        "joystick",
        "right_joystick",
    ] {
        row(&mut table, pad, source, false, "", "");
        if !source.ends_with("_trigger") {
            row(&mut table, pad, source, false, "click", "Full_Press");
        }
    }
    for i in 0..p.base_set_count() {
        let pre = layout::preset(&root, p, i)?;
        for link in pre
            .get("group_source_bindings")
            .into_iter()
            .flat_map(|s| &s.children)
        {
            let mut words = link.value.as_deref().unwrap_or("").split_whitespace();
            let Some(source) = words.next() else { continue };
            if words.next() != Some("active") {
                continue;
            }
            let shifted = words.any(|x| x == "modeshift");
            let Some(g) = groups.get(link.name.as_str()).copied() else {
                continue;
            };
            if g.text("mode") == "disabled" {
                continue;
            }
            let prefix = if shifted {
                let key = p.sets[i]
                    .shifts
                    .iter()
                    .find(|s| s.source == source && s.id == link.name && !s.modifiers.is_empty())
                    .map(|s| {
                        s.modifiers
                            .iter()
                            .map(|name| tr(&input_title(pad, name)))
                            .collect::<Vec<_>>()
                            .join(" / ")
                    })
                    .unwrap_or_else(|| tr("缺少激活键"));
                format!("[{key}]  ")
            } else {
                String::new()
            };
            let linked = menus::resolve(&root, g);
            if let Some(what) = behavior(source, g, pre, linked) {
                row(&mut table, pad, source, shifted, "", "").push(i, &format!("{prefix}{what}"));
            }
            for group in std::iter::once(g).chain(linked.filter(|m| !std::ptr::eq(*m, g))) {
                for input in group.get("inputs").into_iter().flat_map(|e| &e.children) {
                    let key = input.name.to_ascii_lowercase();
                    if !profile::active_key(source, group.text("mode"), &key) {
                        continue;
                    }
                    for act in input
                        .get("activators")
                        .into_iter()
                        .flat_map(|a| &a.children)
                    {
                        let Some(list) = act.get("bindings") else {
                            continue;
                        };
                        let outputs = profile::real_bindings(list)
                            .filter_map(|b| command(b.value.as_deref()?, &titles))
                            .collect::<Vec<_>>();
                        if !outputs.is_empty() {
                            let modifier = chord(pad, act)
                                .map(|name| format!("[{name}]  "))
                                .unwrap_or_default();
                            let output = format!("{prefix}{modifier}{}", outputs.join(" + "));
                            row(&mut table, pad, source, shifted, &key, &act.name).push(i, &output);
                        }
                    }
                }
            }
        }
        if let Some(list) = pre.get("switch_bindings").and_then(|s| s.get("bindings")) {
            for entry in &list.children {
                if let Some(label) = entry.value.as_deref().and_then(|v| command(v, &titles)) {
                    row(&mut table, pad, "switch", false, &entry.name, "Full_Press")
                        .push(i, &label);
                }
            }
        }
    }
    Ok(table
        .into_iter()
        .map(|(key, mut row)| {
            if key.shifted {
                row.press = format!("{} · {}", tr("模式切换"), row.press);
            }
            if key.button.is_empty() && key.source.ends_with("_trigger") {
                row.press = tr("模拟输出");
            }
            row
        })
        .collect())
}

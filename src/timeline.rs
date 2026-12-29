use crate::{
    profile::Profile,
    ui::Studio,
    vdf::{Entry, quote, read},
};
use slint::{ModelRc, SharedString};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};
#[derive(Clone, Debug, PartialEq)]
enum Event {
    Down(usize),
    Up(usize),
    Delay(u32),
}
#[derive(Clone)]
struct Step {
    commands: Vec<String>,
    labels: Vec<String>,
    defaults: String,
    raw: Option<String>,
}
impl Step {
    fn payload(&self) -> String {
        self.raw.clone().unwrap_or_else(|| {
            format!(
                "{{ \"bindings\" {{ \"binding\" {} }} \"settings\" {{ {} }} }}",
                self.commands
                    .iter()
                    .map(|k| quote(&format!("{k}, , ")))
                    .collect::<Vec<_>>()
                    .join(" \"binding\" "),
                self.defaults
            )
        })
    }
    fn flag(&self, key: &str) -> Result<&'static str, String> {
        let Some(raw) = &self.raw else {
            return Ok("未设");
        };
        let node = read(&format!("controller_mappings {raw}"))?;
        Self::read_flag(&node, key)
    }
    fn flags(&self) -> [&'static str; FLAGS.len()] {
        let Some(raw) = &self.raw else { return ["未设"; FLAGS.len()] };
        let Ok(node) = read(&format!("controller_mappings {raw}")) else {
            return ["未知"; FLAGS.len()];
        };
        FLAGS.map(|(_, key)| Self::read_flag(&node, key).unwrap_or("未知"))
    }
    fn read_flag(node: &Entry, key: &str) -> Result<&'static str, String> {
        let Some(settings) = node.get("settings") else {
            return Ok("未设");
        };
        if settings.value.is_some() {
            return Err("无效的指令设置".into());
        }
        match settings.get(key).map(|e| e.value.as_deref()) {
            None if key == crate::advanced::INVERT_INPUT && settings.get("invert").is_some() => {
                Ok("旧值")
            }
            None => Ok("未设"),
            Some(Some("1")) => Ok("开"),
            Some(Some("0")) => Ok("关"),
            _ => Ok("未知"),
        }
    }
    fn set_flag(&mut self, key: &str, value: &str) -> Result<(), String> {
        let prefix = "controller_mappings ";
        let mut text = format!("{prefix}{}", self.payload());
        let node = read(&text)?;
        let entry = format!(" {} {} ", quote(key), quote(value));
        if let Some(settings) = node.get("settings") {
            if settings.value.is_some() {
                return Err("无效的指令设置".into());
            }
            if settings.get(key).is_none() {
                text.insert_str(settings.span.end - 1, &entry);
            }
            for item in settings.children.iter().rev().filter(|c| {
                c.name.eq_ignore_ascii_case(key)
                    || (key == crate::advanced::INVERT_INPUT
                        && c.name.eq_ignore_ascii_case("invert"))
            }) {
                if item.value.is_none() {
                    return Err("无效的指令设置".into());
                }
                if item.name.eq_ignore_ascii_case("invert") {
                    text.replace_range(item.key_start..item.span.end, "");
                } else {
                    text.replace_range(item.span.clone(), &quote(value));
                }
            }
        } else {
            text.insert_str(node.span.end - 1, &format!(" \"settings\" {{{entry}}} "));
        }
        self.raw = Some(text[prefix.len()..].into());
        Ok(())
    }

    fn label(&self) -> String {
        self.labels.join(" + ")
    }
    fn key_ids(&self) -> impl Iterator<Item = String> + '_ {
        self.commands.iter().map(|cmd| {
            cmd.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_ascii_lowercase()
        })
    }
}
type Term = (usize, u32, u32);
fn trigger_defaults(act: &Entry) -> String {
    let mut defaults = String::new();
    if let Some(s) = act.get("settings") {
        for key in [
            "chord_button",
            "gyro_ratchet_button_mask",
            "hold_time",
            "long_press_time",
            "double_tap_time",
        ] {
            if let Some(v) = s.get(key).and_then(|e| e.value.as_deref()) {
                defaults.push_str(&format!(" {} {}", quote(key), quote(v)));
            }
        }
    }
    defaults
}
pub mod protection;
#[cfg(test)]
mod roundtrip;
mod selection;
pub const NORMAL_DELAY: u32 = 1000;
pub const LONG_DELAY: u32 = 60_000;
#[derive(Default, Clone)]
pub struct Timeline {
    clipboard: Option<selection::Clipboard>,
    // Some(false) waits for the first key; later keys join its binding.
    combo: Option<bool>,
    selection: std::collections::BTreeSet<(usize, usize)>,
    steps: Vec<Step>,
    lanes: Vec<Vec<Event>>,
    line: usize,
    at: Option<usize>,
    basis: Option<std::rc::Rc<str>>,
    original: std::rc::Rc<str>,
    extended: bool,
    was_extended: bool,
    recovery: Option<std::rc::Rc<protection::Recovery>>,
    default_before_extension: Option<SharedString>,
    layer: Option<String>,
    defaults: String,
    ranges: Vec<Range<usize>>,
    values: Vec<Range<usize>>,
    insert: usize,
    kind: String,
    set: usize,
    source: String,
    trigger: usize,
}
fn timing(a: &Entry, key: &str, alias: &str) -> Result<u32, String> {
    a.get("settings")
        .and_then(|s| s.get(key).or_else(|| s.get(alias)))
        .map_or(Ok(0), |v| {
            v.value
                .as_deref()
                .unwrap_or("")
                .parse()
                .map_err(|_| "延迟值无效".into())
        })
}
fn update(raw: &str, start: u32, end: u32) -> Result<String, String> {
    let mut text = format!("controller_mappings {raw}");
    for (key, alias, t) in [
        ("delay_start", "start_delay", start),
        ("delay_end", "end_delay", end),
    ] {
        let node = read(&text)?;
        let settings = node.get("settings");
        if timing(&node, key, alias)? == t {
            continue;
        }
        if let Some(s) = settings {
            if node.all("settings").count() != 1
                || s.value.is_some()
                || s.all(key).count() > 1
                || s.all(alias).count() > 1
                || s.all(key).chain(s.all(alias)).any(|v| v.value.is_none())
            {
                return Err("延迟字段重复或格式异常，未覆盖原设置".into());
            }
            // Keep untouched aliases byte-for-byte. On edits write one canonical
            // value, so Steam cannot read a conflicting legacy delay.
            if s.get(key).is_none() {
                text.insert_str(s.span.end - 1, &format!(" \"{key}\" \"{t}\" "));
            }
            for v in s.children.iter().rev() {
                if v.name.eq_ignore_ascii_case(alias) {
                    text.replace_range(v.key_start..v.span.end, "");
                } else if v.name.eq_ignore_ascii_case(key) {
                    text.replace_range(v.span.clone(), &quote(&t.to_string()));
                }
            }
        } else {
            text.insert_str(
                node.span.end - 1,
                &format!(" \"settings\" {{ \"{key}\" \"{t}\" }} "),
            )
        }
    }
    Ok(text["controller_mappings ".len()..].to_owned())
}
pub const FLAGS: [(&str, &str); 4] = [
    ("指令循环", "cycle"),
    ("切换", "toggle"),
    ("可中断", "interruptable"),
    ("反转输入", crate::advanced::INVERT_INPUT),
];
impl Timeline {
    pub fn extended(&self) -> bool {
        self.extended
    }
    pub fn limit(&self) -> u32 {
        if self.extended {
            LONG_DELAY
        } else {
            NORMAL_DELAY
        }
    }

    pub fn delay_ms(&self, raw: &str) -> Result<u32, String> {
        raw.trim()
            .parse::<u32>()
            .ok()
            .filter(|&n| n <= self.limit())
            .ok_or_else(|| format!("请输入 0–{} 毫秒", self.limit()))
    }

    fn restore_default(&mut self, w: &Studio) {
        if w.get_delay().parse::<u32>().is_ok_and(|n| n > NORMAL_DELAY) {
            w.set_delay(
                self.default_before_extension
                    .take()
                    .unwrap_or_else(|| "100".into()),
            );
        }
        self.default_before_extension = None;
    }

    pub fn close(&mut self, w: &Studio) {
        self.restore_default(w);
        *self = Self::default();
        w.set_blocks(ModelRc::default());
        w.set_block(-1);
        w.set_lane(0);
        w.set_lane_count(0);
        w.set_timeline(false);
    }

    pub fn preview_boundaries(&self) -> Result<Vec<u32>, String> {
        let mut frames = Vec::new();
        for lane in &self.lanes {
            let mut time = 0u32;
            for e in lane {
                if let Event::Delay(n) = e {
                    time = time
                        .checked_add(*n)
                        .filter(|&n| n <= 2 * LONG_DELAY)
                        .ok_or("预览超过 120 秒，请缩短延迟")?;
                }
                frames.extend([time, time + 160]);
            }
        }
        frames.sort_unstable();
        frames.dedup();
        Ok(frames)
    }

    fn lane_steps(&self, lane: usize) -> impl Iterator<Item = usize> + '_ {
        self.lanes
            .get(lane)
            .into_iter()
            .flatten()
            .filter_map(|event| match event {
                Event::Down(i) => Some(*i),
                _ => None,
            })
    }
    // Drawing a lane needs all four values. Parse each native activator
    // once without storing a second copy of its settings across edits.
    pub fn lane_flags(&self, lane: usize) -> [&'static str; FLAGS.len()] {
        let mut items = self.lane_steps(lane).map(|i| self.steps[i].flags());
        let Some(mut row) = items.next() else {
            return ["空"; FLAGS.len()];
        };
        for flags in items {
            for (value, flag) in row.iter_mut().zip(flags) {
                if *value != flag {
                    *value = "混合";
                }
            }
            if row.iter().all(|&s| s == "混合") { break; }
        }
        row
    }
    pub fn lane_flag(&self, lane: usize, key: &str) -> &'static str {
        let mut values = self
            .lane_steps(lane)
            .map(|i| self.steps[i].flag(key).unwrap_or("未知"));
        let Some(first) = values.next() else {
            return "空";
        };
        if values.all(|v| v == first) {
            first
        } else {
            "混合"
        }
    }
    pub fn toggle_lane_flag(&mut self, lane: usize, key: &str) -> Result<(), String> {
        let (key, explicit) = key
            .split_once(':')
            .map_or((key, None), |(k, v)| (k, Some(v)));
        if !FLAGS.iter().any(|(_, k)| *k == key) {
            return Err("未知指令设置".into());
        }
        let value = match self.lane_flag(lane, key) {
            "空" => return Err("请先添加按键".into()),
            _ if matches!(explicit, Some("0" | "1")) => explicit.unwrap_or_default(),
            "开" => "0",
            _ => "1",
        };
        let mut changes = Vec::new();
        for i in self.lane_steps(lane) {
            let mut step = self.steps[i].clone();
            step.set_flag(key, value)?;
            changes.push((i, step));
        }
        for (i, step) in changes {
            self.steps[i] = step;
        }
        Ok(())
    }

    fn open_input(p: &Profile, set: usize, name: &str, trigger: usize) -> Result<Self, String> {
        let label = crate::edit::LABELS.get(trigger).ok_or("请选择触发方式")?;
        let locate = |profile: &Profile| {
            profile
                .sets
                .get(set)?
                .rows
                .iter()
                .position(|b| b.source == name && b.trigger == *label)
        };
        // The "+" selection can also be made on an already bound trigger.
        // Open all its commands in that case; never erase them with a placeholder.
        if let Some(row) = locate(p) {
            return Self::load(p, set, row);
        }
        let added = p.add(set, name, trigger, "key_press A")?;
        let q = Profile::parse_selected(added.text, p.layer.as_deref())?;
        let row = locate(&q).ok_or("找不到新指令")?;
        let mut draft = Self::load_prepared(&q, set, row)?;
        draft.basis = Some(p.text.as_str().into());
        draft.steps.clear();
        draft.lanes = vec![vec![]];
        draft.line = 0;
        draft.at = None;
        Ok(draft)
    }
    pub fn load(p: &Profile, set: usize, row: usize) -> Result<Self, String> {
        let b = p
            .sets
            .get(set)
            .and_then(|s| s.rows.get(row))
            .ok_or("请先选中已有指令")?;
        if let Some(next) = p.editable_group(set, &b.source)? {
            let current = next
                .sets
                .get(set)
                .and_then(|s| s.rows.get(row))
                .filter(|q| q.source == b.source && q.trigger == b.trigger)
                .ok_or("映射已变化，请重新选择")?;
            if current.output != b.output {
                return Err("指令已变化，请重新选择".into());
            }
            let mut draft = Self::load_prepared(&next, set, row)?;
            draft.basis = Some(p.text.as_str().into());
            return Ok(draft);
        }
        Self::load_prepared(p, set, row)
    }
    fn load_prepared(p: &Profile, set: usize, row: usize) -> Result<Self, String> {
        let b = p
            .sets
            .get(set)
            .and_then(|s| s.rows.get(row))
            .ok_or("请先选中已有指令")?;
        p.replace(set, row, "key_press A")?;
        let tree = read(&p.text)?;
        fn find<'a>(node: &'a Entry, i: usize) -> Option<&'a Entry> {
            if !node.span.contains(&i) {
                return None;
            }
            if node.name.eq_ignore_ascii_case("activators") {
                return Some(node);
            }
            node.children.iter().find_map(|c| find(c, i))
        }
        let acts = find(&tree, b.span.start).ok_or("找不到触发器")?;
        let a = acts
            .children
            .iter()
            .find(|a| a.span.contains(&b.span.start))
            .ok_or("缺失触发方式")?;
        let mut draft = Self {
            set,
            source: b.source.clone(),
            trigger: crate::edit::LABELS
                .iter()
                .position(|t| *t == b.trigger)
                .ok_or("不支持此触发方式")?,
            original: p.text.as_str().into(),
            layer: p.layer.clone(),
            defaults: trigger_defaults(a),
            insert: acts.span.end - 1,
            kind: a.name.clone(),
            ..Default::default()
        };
        let mut events = vec![];
        let mut terms = vec![];
        for act in acts.all(&a.name) {
            let Some(list) = act.get("bindings") else {
                continue;
            };
            let mut labels = vec![];
            let mut commands = vec![];
            for c in crate::profile::real_bindings(list) {
                let raw = c.value.as_deref().ok_or("不支持嵌套指令")?;
                let cmd = raw.split(',').next().unwrap_or("").trim();
                let mut fields = cmd.split_whitespace();
                let kind = fields
                    .next()
                    .ok_or("指令为空，请先检查原布局")?
                    .to_ascii_lowercase();
                let label = match kind.as_str() {
                    "key_press" | "xinput_button" | "xinput_trigger" | "mouse_button"
                    | "mouse_wheel" => fields.next().unwrap_or("?").to_owned(),
                    // Special commands can coexist with regular keys. Show the
                    // same target/label as the mapping panel and keep the VDF intact.
                    _ => p.sets[set]
                        .rows
                        .iter()
                        .find(|row| row.span == c.span)
                        .map(|row| row.output.clone())
                        .ok_or("无法识别此指令")?,
                };
                commands.push(cmd.to_owned());
                labels.push(label);
            }
            if labels.is_empty() {
                continue;
            }
            let start = timing(act, "delay_start", "start_delay")?;
            let len = timing(act, "delay_end", "end_delay")?;
            let i = draft.steps.len();
            draft.steps.push(Step {
                commands,
                labels,
                defaults: trigger_defaults(act),
                raw: Some(p.text[act.span.clone()].to_owned()),
            });
            draft.ranges.push(act.key_start..act.span.end);
            draft.values.push(act.span.clone());
            terms.push((i, start, len));
            events.push((start, Event::Down(i)));
            events.push((start.checked_add(len).ok_or("时间过长")?, Event::Up(i)));
        }
        events.sort_by_key(|e| e.0);
        let mut line = vec![];
        let mut t = 0;
        for (time, e) in events {
            if time > t {
                line.push(Event::Delay(time - t))
            }
            line.push(e);
            t = time
        }
        draft.lanes.push(line);
        draft.restore_lanes(&terms);
        if let Some(id) = draft.values.iter().position(|v| v.contains(&b.span.start)) {
            for (line, lane) in draft.lanes.iter().enumerate() {
                if let Some(at) = lane.iter().position(|e| *e == Event::Down(id)) {
                    draft.line = line;
                    draft.at = Some(at);
                    break;
                }
            }
        }
        Ok(draft)
    }
    // Steam serializes activators, not editor lanes. Reuse only an exact, independently verified timeline.
    fn identity(&self, terms: &[Term]) -> Option<String> {
        let terms = terms
            .iter()
            .map(|&(i, a, b)| (self.steps[i].commands.join("+"), a, b))
            .collect::<Vec<_>>();
        serde_json::to_string(&(&self.source, &self.kind, self.set, terms)).ok()
    }
    fn lane_path(identity: &str) -> std::path::PathBuf {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        identity.hash(&mut h);
        crate::editor_files::root()
            .join("Data/Macros")
            .join(format!("{:016x}.json", h.finish()))
    }
    fn save_lanes(&self) -> std::io::Result<()> {
        let Some((id, text)) = self.encode_lanes() else {
            // Disarming an unchanged, out-of-range timeline needs no new cache.
            return Ok(());
        };
        Self::write_lanes(&Self::lane_path(&id), &text)
    }
    fn write_lanes(path: &std::path::Path, text: &str) -> std::io::Result<()> {
        use std::io::{Error, Write};
        let dir = path.parent().ok_or_else(|| Error::other("无宏目录"))?;
        let _pins = crate::catalog::pin_directories(dir, true)?;
        let tmp = dir.join(format!(
            ".lanes-{}-{}.tmp",
            std::process::id(),
            crate::version()
        ));
        let mut file = std::fs::File::create_new(&tmp)?;
        let write = file
            .write_all(text.as_bytes())
            .and_then(|()| file.sync_all());
        drop(file);
        let result = write.and_then(|()| std::fs::rename(&tmp, path));
        if result.is_err() {
            let _ = std::fs::remove_file(tmp);
        }
        result
    }
    fn encode_lanes(&self) -> Option<(String, String)> {
        let terms = self.times().ok()?;
        let id = self.identity(&terms)?;
        let mut indices = vec![0; self.steps.len()];
        for (n, (i, _, _)) in terms.into_iter().enumerate() {
            indices[i] = n as i64 + 1;
        }
        let lanes = self
            .lanes
            .iter()
            .map(|l| {
                l.iter()
                    .map(|e| match e {
                        Event::Down(i) => [1, indices[*i]],
                        Event::Up(i) => [-1, indices[*i]],
                        Event::Delay(ms) => [0, *ms as i64],
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let text = serde_json::to_string(&(&id, lanes)).ok()?;
        Some((id, text))
    }
    fn restore_lanes(&mut self, terms: &[Term]) {
        // Build the key from native timings. A flat timeline can contain two
        // overlapping presses of the same key from separate, valid lanes.
        let Some(id) = self.identity(terms) else {
            return;
        };
        let active = Self::lane_path(&id);
        let Some(name) = active.file_name() else {
            return;
        };
        let legacy = crate::root().join("Data/Macros").join(name);
        let Ok(raw) = crate::editor_files::lanes(&active, &legacy) else {
            return;
        };
        self.decode_lanes(&id, &raw, terms);
    }
    fn decode_lanes(&mut self, id: &str, raw: &str, terms: &[Term]) {
        let Ok((key, lines)) = serde_json::from_str::<(String, Vec<Vec<[i64; 2]>>)>(raw) else {
            return;
        };
        if key != id || lines.is_empty() {
            return;
        }
        let mut lanes = vec![];
        let mut seen = HashSet::new();
        for line in lines {
            let mut lane = vec![];
            for [tag, num] in line {
                if tag == 0 && (0..=i64::from(LONG_DELAY)).contains(&num) {
                    lane.push(Event::Delay(num as u32));
                    continue;
                }
                if num < 1 || num > self.steps.len() as i64 || !seen.insert((tag, num)) {
                    return;
                }
                lane.push(match tag {
                    1 => Event::Down(num as usize - 1),
                    -1 => Event::Up(num as usize - 1),
                    _ => return,
                });
            }
            if matches!(lane.last(), Some(Event::Delay(_))) {
                return;
            }
            lanes.push(lane);
        }
        if seen.len() != 2 * self.steps.len() {
            return;
        }
        let old = std::mem::replace(&mut self.lanes, lanes);
        if self.times().ok().as_deref() != Some(terms) {
            self.lanes = old
        }
    }
    fn insert_pair(&mut self, at: usize, step: Step) -> Result<(), String> {
        let i = self.steps.len();
        self.steps.push(step);
        self.lanes[self.line].splice(at..at, [Event::Down(i), Event::Up(i)]);
        if let Err(err) = self.times() {
            self.lanes[self.line].drain(at..at + 2);
            self.steps.pop();
            return Err(err);
        }
        self.at = Some(at + 1);
        Ok(())
    }
    fn add(&mut self, label: String, command: String) -> Result<(), String> {
        let line = self.lanes.get(self.line).ok_or("请先打开宏")?;
        let at = self
            .at
            .filter(|&i| i < line.len())
            .map_or(line.len(), |i| i + 1);
        let defaults = match self.at.and_then(|i| line.get(i)) {
            Some(Event::Down(i) | Event::Up(i)) => self.steps[*i].defaults.clone(),
            _ => self.defaults.clone(),
        };
        self.insert_pair(
            at,
            Step {
                labels: vec![label],
                commands: vec![command],
                defaults,
                raw: None,
            },
        )
    }
    pub fn composing(&self) -> bool {
        self.combo.is_some()
    }
    fn enter_key(&mut self, label: String, command: String) -> Result<(), String> {
        match self.combo {
            Some(true) => self.edit_key(&label, &command, 1),
            Some(false) => {
                self.add(label, command)?;
                self.combo = Some(true);
                Ok(())
            }
            None => self.add(label, command),
        }
    }
    pub fn key(&mut self, w: &Studio, label: String, command: String) {
        self.selection.clear();
        let label = crate::desktop::macro_caption(w, &command).unwrap_or(label);
        if let Err(e) = self.enter_key(label, command) {
            w.set_status(e.into());
        }
        self.draw(w)
    }
    pub fn count(&self) -> usize {
        self.lanes
            .iter()
            .flatten()
            .filter(|e| matches!(e, Event::Down(_)))
            .count()
    }
    pub fn long_delay(&self, row: usize, col: usize) -> bool {
        matches!(self.lanes.get(row).and_then(|lane| lane.get(col)), Some(Event::Delay(ms)) if *ms > NORMAL_DELAY)
    }
    pub fn view(&self) -> Vec<(u32, Vec<(String, u32)>)> {
        self.lanes
            .iter()
            .map(|lane| {
                let mut t = 0u32;
                let mut items = vec![];
                for e in lane {
                    let s = match *e {
                        Event::Delay(n) => {
                            t = t.saturating_add(n);
                            format!("{n} ms")
                        }
                        Event::Down(i) => format!("{} ↓", self.steps[i].label()),
                        Event::Up(i) => format!("{} ↑", self.steps[i].label()),
                    };
                    items.push((s, t));
                }
                (t, items)
            })
            .collect()
    }
    pub fn modify(&mut self, w: &Studio, label: &str, cmd: &str, mode: i32) -> Result<(), String> {
        self.selection.clear();
        let caption = crate::desktop::macro_caption(w, cmd);
        self.edit_key(caption.as_deref().unwrap_or(label), cmd, mode)?;
        self.draw(w);
        Ok(())
    }
    fn edit_key(&mut self, label: &str, cmd: &str, mode: i32) -> Result<(), String> {
        let Some(Event::Down(id) | Event::Up(id)) =
            self.at.and_then(|i| self.lanes[self.line].get(i))
        else {
            return Err("请选择一个按键块".into());
        };
        let id = *id;
        let old = self.steps[id].clone();
        let mut next = old.clone();
        match mode {
            1 => {
                next.labels.push(label.to_owned());
                next.commands.push(cmd.to_owned());
            }
            2 if next.commands.len() > 1 => {
                next.commands.pop();
                next.labels.pop();
            }
            2 => return Err("只剩一个按键".into()),
            _ => {
                next.labels[0] = label.to_owned();
                next.commands[0] = cmd.to_owned();
            }
        }
        if let Some(raw) = &old.raw {
            let prefix = "controller_mappings ";
            let mut s = format!("{prefix}{raw}");
            let tree = read(&s)?;
            let list = tree.get("bindings").ok_or("缺失指令")?;
            let first = crate::profile::real_bindings(list)
                .next()
                .ok_or("没有指令")?;
            match mode {
                1 => s.insert_str(
                    list.span.end - 1,
                    &format!(" \"binding\" {} ", quote(&format!("{cmd}, , "))),
                ),
                2 => {
                    let last = crate::profile::real_bindings(list)
                        .last()
                        .ok_or("没有指令")?;
                    s.replace_range(last.key_start..last.span.end, "");
                }
                _ => s.replace_range(
                    first.span.clone(),
                    &crate::profile::retarget(&s[first.span.clone()], cmd),
                ),
            }
            next.raw = Some(s[prefix.len()..].to_owned());
        }
        self.steps[id] = next;
        if let Err(e) = self.times() {
            self.steps[id] = old;
            return Err(e);
        }
        Ok(())
    }
    fn times(&self) -> Result<Vec<Term>, String> {
        self.times_in(&self.lanes)
    }
    fn times_in(&self, lanes: &[Vec<Event>]) -> Result<Vec<Term>, String> {
        let mut result = vec![];
        let mut seen = HashSet::new();
        for lane in lanes {
            let mut t = 0u32;
            let mut down = HashMap::new();
            let mut held = HashSet::new();
            for e in lane {
                match *e {
                    Event::Delay(n) => t = t.checked_add(n).ok_or("延迟过长")?,
                    Event::Down(i) => {
                        if !seen.insert(i) {
                            return Err("同一按键块不能重复使用".into());
                        }
                        for k in self.steps.get(i).ok_or("按键块无效")?.key_ids() {
                            if !held.insert(k) {
                                return Err("请先松开该按键，再重新按下".into());
                            }
                        }
                        down.insert(i, t);
                    }
                    Event::Up(i) => {
                        let start = down
                            .remove(&i)
                            .ok_or("同一按键的按下动作必须在抬起动作之前")?;
                        for k in self.steps[i].key_ids() {
                            held.remove(&k);
                        }
                        result.push((i, start, t - start));
                    }
                }
            }
            if !down.is_empty() {
                return Err("按键未配对".into());
            }
        }
        // Native activators retain their slot order even when blocks move.
        result.sort_by_key(|r| r.0);
        Ok(result)
    }
    pub fn overlaps(&self) -> bool {
        if self.lanes.len() < 2 {
            return false;
        }
        let Ok(mut times) = self.times() else {
            return false;
        };
        times.sort_by_key(|r| r.1);
        let mut until = HashMap::new();
        for (i, t, len) in times {
            for cmd in self.steps[i].key_ids() {
                if until
                    .insert(cmd, t.saturating_add(len))
                    .is_some_and(|end| end > t)
                {
                    return true;
                }
            }
        }
        false
    }
    fn compile(&self) -> Result<Profile, String> {
        if !self.extended
            && self.was_extended
            && self.recovery.as_ref().is_some_and(|r| r.unchanged(self))
        {
            return Profile::parse_selected(self.original.to_string(), self.layer.as_deref());
        }
        let mut s = self.original.to_string();
        let mut content = vec![];
        if self
            .lanes
            .iter()
            .any(|l| matches!(l.last(), Some(Event::Delay(_))))
        {
            return Err("最后一个延迟后没有按键动作，请添加动作或移除延迟".into());
        }
        let terms = self.times()?;
        let over = terms
            .iter()
            .any(|&(_, start, duration)| start > self.limit() || duration > self.limit());
        // Disarming a protected, otherwise untouched macro must never clip it.
        if over && !(self.was_extended && !self.extended) {
            return Err(format!(
                "累计开始延迟和按住时长各限 {} 毫秒，请缩短延迟或检查延长开关",
                self.limit()
            ));
        }
        for (i, start, duration) in terms {
            let step = &self.steps[i];
            let raw = step.payload();
            content.push(update(&raw, start, duration)?);
        }
        if content.is_empty() {
            return Err("宏不能为空".into());
        }
        for raw in content.iter().skip(self.ranges.len()).rev() {
            s.insert_str(self.insert, &format!("\n{} {raw}\n", quote(&self.kind)));
        }
        for (slot, range) in self.ranges.iter().enumerate().rev() {
            if let Some(raw) = content.get(slot) {
                s.replace_range(self.values[slot].clone(), raw);
            } else {
                s.replace_range(range.clone(), "");
            }
        }
        if over && s != self.original.as_ref() {
            return Err("关闭延长后，修改的宏须符合 1000 毫秒限制。原值未截短。".into());
        }
        Profile::parse_selected(s, self.layer.as_deref())
    }
    // Convert only a simultaneous press with distinct releases. The previous
    // release is the next press, keeping each release at its original time.
    fn staggered(&self) -> Result<Vec<Event>, String> {
        self.times()?;
        let lane = &self.lanes[self.line];
        let mut time = 0u32;
        let mut start = None;
        let mut ends = vec![];
        let invalid = "仅能错开同时按下、依次抬起的按键";
        for e in lane {
            match *e {
                Event::Delay(d) => time = time.checked_add(d).ok_or("延迟过长")?,
                Event::Down(_) => {
                    if *start.get_or_insert(time) != time {
                        return Err(invalid.into());
                    }
                }
                Event::Up(id) => ends.push((id, time)),
            }
        }
        if ends.len() < 2 || time > self.limit() || matches!(lane.last(), Some(Event::Delay(_))) {
            return Err(invalid.into());
        }
        let mut last = start.ok_or(invalid)?;
        let mut out = vec![];
        if last > 0 {
            out.push(Event::Delay(last));
        }
        for (id, end) in ends {
            if end <= last {
                return Err(invalid.into());
            }
            out.extend([Event::Down(id), Event::Delay(end - last), Event::Up(id)]);
            last = end;
        }
        Ok(out)
    }
    fn stagger(&mut self) -> Result<(), String> {
        self.lanes[self.line] = self.staggered()?;
        self.at = None;
        Ok(())
    }
    fn move_block(&mut self, value: i32) -> Result<(), String> {
        let Some(i) = self.at else { return Ok(()) };
        let line = &mut self.lanes[self.line];
        if i >= line.len() {
            return Err("请重新选择按键块".into());
        }
        let dest = value.clamp(0, line.len() as i32 - 1) as usize;
        let event = line.remove(i);
        line.insert(dest, event);
        if let Err(err) = self.times() {
            let line = &mut self.lanes[self.line];
            let event = line.remove(dest);
            line.insert(i, event);
            return Err(err);
        }
        self.at = Some(dest);
        Ok(())
    }
    pub fn draw(&self, w: &Studio) {
        let labels = self.lanes[self.line]
            .iter()
            .map(|e| {
                SharedString::from(match e {
                    Event::Delay(n) => format!("{n} ms"),
                    Event::Down(i) => format!("{} ↓", self.steps[*i].label()),
                    Event::Up(i) => format!("{} ↑", self.steps[*i].label()),
                })
            })
            .collect::<Vec<_>>();
        w.set_blocks(ModelRc::from(labels.as_slice()));
        w.set_block(self.at.map_or(-1, |i| i as i32));
        w.set_lane(self.line as i32);
        w.set_lane_count(self.lanes.len() as i32);
    }
    pub fn action(
        &mut self,
        w: &Studio,
        op: i32,
        value: i32,
        p: &Profile,
        rules: &protection::Rules,
    ) -> Result<Option<(Profile, protection::Rules)>, String> {
        if op == 0 || op == 17 {
            if op == 17 {
                self.recover_original(p)?;
                w.set_status("已将原延迟恢复到草稿，检查后保存宏。取消不会改动文件。".into());
            } else {
                let set = w.get_set_index() as usize;
                let name = w.get_input_name();
                let act = w.get_trigger_index() as usize;
                let row = w.get_selected() as usize;
                // A newly selected stick direction may not yet have a binding row.
                let matching = p
                    .sets
                    .get(set)
                    .and_then(|s| s.rows.get(row))
                    .is_some_and(|b| {
                        b.source == name.as_str()
                            && crate::edit::LABELS.get(act).copied() == Some(b.trigger.as_str())
                    });
                *self = if matching {
                    Self::load(p, set, row)?
                } else {
                    Self::open_input(p, set, &name, act)?
                };
                rules.open(self, &p.sets.get(set).ok_or("操作集不存在")?.id);
                if self.extended {
                    self.default_before_extension = Some(w.get_delay());
                }
                if self.recoverable() {
                    w.set_status(
                        "检测到延迟变为 1000 ms。可恢复原延迟，或保留当前值并保存宏。".into(),
                    );
                } else if !self.extended
                    && self.times().is_ok_and(|terms| {
                        terms
                            .iter()
                            .any(|&(_, a, b)| a > NORMAL_DELAY || b > NORMAL_DELAY)
                    })
                {
                    w.set_status("此布局已有长延迟，启用「延长序列」后可编辑并登记保护。".into());
                }
            }
            // Reopened blocks use the same captions as newly inserted ones.
            for step in &mut self.steps {
                for (label, command) in step.labels.iter_mut().zip(&step.commands) {
                    if let Some(caption) = crate::desktop::macro_caption(w, command) {
                        *label = caption;
                    }
                }
            }
            w.set_timeline(true);
            self.draw(w);
            return Ok(None);
        }
        if op == 1 {
            w.set_timeline(false);
            return Ok(None);
        }
        if self.lanes.is_empty() {
            return Err("请重新打开宏".into());
        }
        if op == 16 {
            self.extended = !self.extended;
            if self.extended {
                self.default_before_extension = Some(w.get_delay());
                w.set_status(
                    "实验功能：保存布局并开启实时同步后才会尝试保护。Steam 可能仍限制实际时长。"
                        .into(),
                );
            } else {
                self.restore_default(w);
                w.set_status("已关闭延长。保存后停用此宏保护，已有延迟不会自动截短。".into());
            }
            return Ok(None);
        }
        if op == 15 {
            self.combo = if self.combo.is_some() {
                None
            } else {
                Some(false)
            };
            self.selection.clear();
            w.set_status(
                if self.composing() {
                    "在下方连续选键组成一个同时按下的按键组，再点「完成多键」结束。"
                } else {
                    "已退出同时多键模式"
                }
                .into(),
            );
            self.draw(w);
            return Ok(None);
        }
        self.combo = None;
        if op == 10 || op == 14 {
            if op == 10 {
                self.copy_blocks()?;
                w.set_status("已复制，选择目标块或序列后粘贴".into());
            } else {
                self.paste_blocks()?;
                w.set_status("已粘贴宏块".into());
            }
            self.draw(w);
            return Ok(None);
        }
        if !self.selection.is_empty() && matches!(op, 5 | 8) {
            self.batch(op, value - self.at.unwrap_or(0) as i32)?;
            self.draw(w);
            return Ok(None);
        }
        if op != 2 {
            self.selection.clear();
        }
        let delay = match op {
            3 => Some(self.delay_ms(w.get_delay().as_str())?),
            9 => Some(self.delay_ms(&value.to_string())?),
            _ => None,
        };
        let lane_count = self.lanes.len();
        let line = &mut self.lanes[self.line];
        match op {
            2 => {
                if p.text != self.basis.as_deref().unwrap_or(&self.original)
                    || p.layer != self.layer
                    || w.get_set_index() as usize != self.set
                    || w.get_input_name().as_str() != self.source
                    || w.get_trigger_index() as usize != self.trigger
                {
                    return Err("布局已变化，请重新打开宏".into());
                }
                let next = self.compile()?;
                let preset = &p.sets.get(self.set).ok_or("操作集不存在")?.id;
                let updated = rules.revised(self, preset, &next.text)?;
                if let Err(reason) = self.save_lanes() {
                    crate::notify(
                        w,
                        -1,
                        format!("已保留宏指令，但未能记录序列分组。重开时可能合并 · {reason}"),
                    );
                }
                w.set_timeline(false);
                return Ok(Some((next, updated)));
            }
            3 => {
                let n = delay.ok_or("无效延迟")?;
                let at = self.at.map_or(line.len(), |i| i + 1);
                line.insert(at, Event::Delay(n));
                self.at = Some(at)
            }
            4 => {
                if self.lanes.len() >= 3 {
                    return Err("简易布局最多可新建 3 条宏序列".into());
                }
                self.lanes.push(vec![]);
                self.line = self.lanes.len() - 1;
                self.at = None
            }
            5 => {
                if let Some(i) = self.at {
                    match line[i] {
                        Event::Delay(_) => {
                            line.remove(i);
                        }
                        Event::Down(id) | Event::Up(id) => {
                            line.retain(|e| !matches!(e,Event::Down(j)|Event::Up(j) if *j==id))
                        }
                    }
                    self.at = None;
                    self.compact_steps();
                }
            }
            6 if (value as usize) < line.len() => self.at = Some(value as usize),
            7 if (value as usize) < lane_count => {
                self.line = value as usize;
                self.at = None
            }
            9 => {
                if let Some(Event::Delay(d)) = self.at.and_then(|i| line.get_mut(i)) {
                    *d = delay.ok_or("无效延迟")?;
                }
            }
            11 => {
                if line.is_empty() && lane_count > 1 {
                    self.lanes.remove(self.line);
                    self.line = self.line.saturating_sub(1);
                    self.at = None
                }
            }
            12 => self.stagger()?,
            13 => {
                self.modify(w, "", "", 2)?;
            }
            8 => self.move_block(value)?,
            _ => {}
        }
        self.draw(w);
        Ok(None)
    }
}
#[test]
fn interleave() {
    let p = Profile::parse(include_str!("../examples/demo.vdf").into()).unwrap();
    let mut d = Timeline::load(&p, 0, 0).unwrap();
    d.add("X".into(), "key_press X".into()).unwrap();
    use Event::*;
    d.lanes[0] = vec![
        Down(0),
        Delay(40),
        Down(1),
        Delay(20),
        Up(0),
        Delay(10),
        Up(1),
    ];
    let q = d.compile().unwrap();
    assert_eq!(
        Timeline::load(&q, 0, 0).unwrap().times().unwrap(),
        vec![(0, 0, 60), (1, 40, 30)]
    );
    d.lanes[0].swap(0, 4);
    assert!(d.compile().is_err());
}

#[test]
fn concurrent_key_overlap() {
    use Event::*;
    let mut d = Timeline::default();
    d.lanes = vec![vec![], vec![]];
    d.add("A".into(), "key_press A".into()).unwrap();
    d.line = 1;
    d.add("A".into(), "key_press A".into()).unwrap();
    d.lanes[0].insert(1, Delay(50));
    assert!(d.overlaps());
    d.lanes[1].insert(0, Delay(50));
    assert!(!d.overlaps());
    d.lanes[1].pop();
    assert!(d.times().is_err());
}

#[test]
fn sticks_accept_new_macros_without_replacing_other_directions() {
    use Event::*;
    let mut p = Profile::parse(include_str!("../examples/demo.vdf").into()).unwrap();
    for name in crate::stick::DIRECTIONS {
        let mut d = Timeline::open_input(&p, 0, name, 5).unwrap();
        assert_eq!(d.count(), 0);
        assert_eq!(d.basis.as_deref(), Some(p.text.as_str()));
        d.add("J".into(), "key_press J".into()).unwrap();
        d.add("K".into(), "key_press K".into()).unwrap();
        d.lanes[0] = vec![
            Down(0),
            Delay(20),
            Down(1),
            Delay(40),
            Up(0),
            Delay(10),
            Up(1),
        ];
        p = d.compile().unwrap();
    }
    assert_eq!(p.text.matches("chord_button").count(), 16);
    assert!(!p.text.contains("key_press A,"));
    for name in crate::stick::DIRECTIONS {
        let d = Timeline::open_input(&p, 0, name, 5).unwrap();
        assert_eq!(d.times().unwrap(), vec![(0, 0, 60), (1, 20, 50)]);
        assert_eq!(d.compile().unwrap().text, p.text);
    }
}

#[test]
fn stagger_preserves_release_times_and_rejects_non_simultaneous_presses() {
    use Event::*;
    let p = Profile::parse(include_str!("../examples/demo.vdf").into()).unwrap();
    let mut d = Timeline::load(&p, 0, 0).unwrap();
    d.add("K".into(), "key_press K".into()).unwrap();
    d.lanes[0] = vec![
        Delay(30),
        Down(0),
        Down(1),
        Delay(40),
        Up(1),
        Delay(80),
        Up(0),
    ];
    d.stagger().unwrap();
    let expected = vec![(0, 70, 80), (1, 30, 40)];
    assert_eq!(d.times().unwrap(), expected);
    assert!(d.stagger().is_err());
    let q = d.compile().unwrap();
    assert_eq!(Timeline::load(&q, 0, 0).unwrap().times().unwrap(), expected);
}

#[test]
fn paired_insert_move_and_duplicate_keys_roll_back_atomically() {
    use Event::*;
    let mut d = Timeline {
        lanes: vec![vec![]],
        ..Default::default()
    };
    d.add("A".into(), "key_press A".into()).unwrap();
    d.at = Some(0);
    assert!(d.add("a".into(), "key_press a".into()).is_err());
    assert_eq!(d.steps.len(), 1);
    d.add("B".into(), "key_press B".into()).unwrap();
    assert_eq!(d.lanes[0], vec![Down(0), Down(1), Up(1), Up(0)]);
    d.move_block(3).unwrap();
    assert_eq!(d.lanes[0], vec![Down(0), Down(1), Up(0), Up(1)]);
    assert!(d.move_block(0).is_err());
    assert_eq!(d.at, Some(3));
    assert_eq!(d.lanes[0], vec![Down(0), Down(1), Up(0), Up(1)]);
    assert!(d.edit_key("A", "key_press A", 1).is_err());
    assert_eq!(d.steps[1].label(), "B");
}

#[test]
fn restore_overlapping_lanes_beyond_simple_editor_limit() {
    use Event::*;
    let mut d = Timeline {
        lanes: vec![vec![]; 4],
        ..Default::default()
    };
    for line in 0..4 {
        d.line = line;
        d.add("A".into(), "key_press A".into()).unwrap();
        d.lanes[line].insert(1, Delay(10));
    }
    let terms = d.times().unwrap();
    let (key, raw) = d.encode_lanes().unwrap();
    let expected = d.lanes.clone();
    d.lanes = vec![vec![
        Down(0),
        Down(1),
        Down(2),
        Down(3),
        Delay(10),
        Up(0),
        Up(1),
        Up(2),
        Up(3),
    ]];
    assert!(d.times().is_err());
    d.decode_lanes(&key, &raw.replace("[0,10]", "[0,11]"), &terms);
    assert_eq!(d.lanes.len(), 1);
    d.decode_lanes(&key, &raw, &terms);
    assert_eq!(d.lanes, expected);
}

#[test]
fn preserve_aliases_comments_unknown_fields_and_multiple_bindings() {
    let raw = include_str!("../examples/demo.vdf").replacen(
        r#""Full_Press" { "bindings" { "binding" "xinput_button A, , " } }"#,
        r#""Full_Press" { "bindings" { "binding" "key_press A, custom, " "binding" "key_press B, , " }
            "settings" { "start_delay" "60" "end_delay" "30" "vendor" "untouched" } }
            // keep this comment
            "Long_Press" { "bindings" { "binding" "key_press X, , " } }
            "Full_Press" { "bindings" { "binding" "key_press C, , " } }"#,
        1,
    );
    let p = Profile::parse(raw.clone()).unwrap();
    let mut d = Timeline::open_input(&p, 0, "下方键", 0).unwrap();
    assert_eq!(d.compile().unwrap().text, raw);
    assert_eq!(d.times().unwrap(), vec![(0, 60, 30), (1, 0, 0)]);
    d.at = Some(3);
    d.edit_key("+", "key_press KEYPAD_PLUS", 1).unwrap();
    assert_eq!(d.steps[0].label(), "A + B + +");
    d.edit_key("", "", 2).unwrap();
    assert_eq!(d.steps[0].label(), "A + B");
    d.lanes[0][2] = Event::Delay(50);
    let next = d.compile().unwrap().text;
    assert!(next.contains(r#""delay_start" "50""#));
    assert!(!next.contains("start_delay"));
    assert!(next.contains(r#""end_delay" "30" "vendor" "untouched""#));
    assert!(next.contains("key_press A, custom, "));
    assert!(next.contains("// keep this comment"));
    assert!(next.find("key_press X").unwrap() < next.find("key_press C").unwrap());
}

#[test]
fn mixed_action_set_and_key_commands_reopen_with_friendly_name() {
    let p = Profile::parse(include_str!("../examples/demo.vdf").into()).unwrap();
    let mut d = Timeline::open_input(&p, 0, "上方键", 3).unwrap();
    assert!(d.steps[0].label().contains("背包"));
    assert_eq!(d.at, Some(0));
    d.add("G".into(), "key_press G".into()).unwrap();
    let q = d.compile().unwrap();
    assert_eq!(
        q.text
            .matches("controller_action CHANGE_PRESET 2 0 0")
            .count(),
        1
    );
    let row = q.sets[0]
        .rows
        .iter()
        .position(|b| b.output == "键盘 · G")
        .unwrap();
    let selected = Timeline::load(&q, 0, row).unwrap();
    assert_eq!(selected.count(), 2);
    assert_eq!(
        selected.lanes[selected.line][selected.at.unwrap()],
        Event::Down(1)
    );
    assert_eq!(selected.compile().unwrap().text, q.text);
}

#[test]
fn lane_flags_follow_activators_without_seeding_defaults() {
    use Event::*;
    let p = Profile::parse(include_str!("../examples/demo.vdf").into()).unwrap();
    let mut d = Timeline::load(&p, 0, 0).unwrap();
    d.add("X".into(), "key_press X".into()).unwrap();
    d.lanes = vec![vec![Down(0), Up(0)], vec![Down(1), Up(1)]];
    d.line = 0;
    let clean = d.compile().unwrap();
    let old = d.steps[0].raw.clone();
    for (_, key) in FLAGS {
        assert_eq!(d.lane_flag(1, key), "未设");
        d.toggle_lane_flag(1, key).unwrap();
        assert_eq!(d.lane_flag(1, key), "开");
    }
    d.toggle_lane_flag(1, crate::advanced::INVERT_INPUT)
        .unwrap();
    assert_eq!(d.line, 0);
    assert_eq!(old, d.steps[0].raw);
    let q = d.compile().unwrap();
    assert_ne!(q.text, clean.text);
    let mut again = Timeline::load(&q, 0, 0).unwrap();
    assert_eq!(
        again.steps[1].flag(crate::advanced::INVERT_INPUT).unwrap(),
        "关"
    );
    assert_eq!(again.steps[1].flag("interruptable").unwrap(), "开");
    assert_eq!(again.steps[0].raw, old);
    again.lanes = vec![vec![Down(0), Up(0), Down(1), Up(1)]];
    again.line = 0;
    assert_eq!(again.lane_flag(0, crate::advanced::INVERT_INPUT), "混合");
    assert_eq!(again.compile().unwrap().text, q.text);
}

#[test]
fn simultaneous_keys_share_an_activator_and_copy_independently() {
    let p = Profile::parse(include_str!("../examples/demo.vdf").into()).unwrap();
    let mut d = Timeline::load(&p, 0, 0).unwrap();
    d.at = None;
    d.combo = Some(false);
    for key in ["A", "B", "C"] {
        d.enter_key(key.into(), format!("key_press {key}")).unwrap();
    }
    assert_eq!(d.steps.last().unwrap().commands.len(), 3);
    d.copy_blocks().unwrap();
    d.lanes.push(vec![]);
    d.line = 1;
    d.at = None;
    d.paste_blocks().unwrap();
    let reloaded = Timeline::load(&d.compile().unwrap(), 0, 0).unwrap();
    assert_eq!(
        reloaded
            .steps
            .iter()
            .filter(|s| s.commands.len() == 3)
            .count(),
        2
    );
}

#[test]
fn steam_z_invert_migrates_only_on_explicit_edit() {
    let p = Profile::parse(include_str!("../examples/demo.vdf").into()).unwrap();
    let mut d = Timeline::load(&p, 0, 0).unwrap();
    let raw =
        r#"{ "bindings" { "binding" "key_press Z, , " } "settings" { "cycle" "1" "invert" "1" } }"#;
    d.steps[0].raw = Some(raw.into());
    let original = d.compile().unwrap();
    let mut d = Timeline::load(&original, 0, 0).unwrap();
    assert_eq!(d.lane_flag(0, "cycle"), "开");
    assert_eq!(d.lane_flag(0, "interruptable"), "未设");
    assert_eq!(d.lane_flag(0, "activator_invert_input"), "旧值");
    assert_eq!(d.compile().unwrap().text, original.text);
    d.toggle_lane_flag(0, "activator_invert_input:1").unwrap();
    d.toggle_lane_flag(0, "interruptable:0").unwrap();
    let out = d.compile().unwrap();
    assert_eq!(
        out.read_setting(0, 0, "", "activator_invert_input")
            .as_deref(),
        Some("1")
    );
    assert_eq!(
        out.read_setting(0, 0, "", "interruptable").as_deref(),
        Some("0")
    );
    assert_eq!(out.read_setting(0, 0, "", "cycle").as_deref(), Some("1"));
    assert_eq!(out.read_setting(0, 0, "", "invert"), None);
    assert!(out.text.contains("key_press Z"));
    let drawer = original
        .write_setting(0, 0, "", "activator_invert_input", "0")
        .unwrap();
    assert_eq!(drawer.read_setting(0, 0, "", "invert"), None);
    let again = Timeline::load(&drawer, 0, 0).unwrap();
    assert_eq!(again.lane_flag(0, "activator_invert_input"), "关");
}

#[test]
fn steam_add_command_slot_is_not_a_second_key() {
    let p = Profile::parse(include_str!("../examples/demo.vdf").into()).unwrap();
    let mut d = Timeline::load(&p, 0, 0).unwrap();
    d.steps[0].raw=Some(r#"{ "bindings" { "binding" "key_press T, , " "binding" "controller_action empty_sub_command, , " } "settings" {"interruptable" "0" "activator_invert_input" "1"} }"#.into());
    let q = d.compile().unwrap();
    assert_eq!(q.sets[0].rows.len(), p.sets[0].rows.len());
    let mut again = Timeline::load(&q, 0, 0).unwrap();
    assert_eq!(again.steps[0].label(), "T");
    assert_eq!(again.compile().unwrap().text, q.text);
    again.edit_key("Y", "key_press Y", 1).unwrap();
    again.edit_key("", "", 2).unwrap();
    let out = again.compile().unwrap();
    assert!(out.text.contains("empty_sub_command") && out.text.contains("key_press T"));
    assert_eq!(
        out.read_setting(0, 0, "", "activator_invert_input")
            .as_deref(),
        Some("1")
    );
}

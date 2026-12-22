//! Two independent histories. Green chips are virtual SDL controller reports.
//! Only physical input previews bindings. Never map virtual reports a second time.
use crate::{
    pads::Pads,
    stick,
    ui::{Mapping, SignalChip, Studio},
};
use slint::{Model, ModelRc};
use std::time::{Duration, Instant};

const START: i32 = 124;
// NAMES[17] is the historical right click in the editor. SDL's touchpad
// button by itself only implies a whole-pad click, never a particular side.
const CONTACTS: [&str; 5] = [
    "左触控板",
    "中触控板",
    "左触控板触摸",
    "中触控板触摸",
    "右触控板触摸",
];
pub(crate) const COUNT: usize = stick::COUNT + CONTACTS.len();
pub(crate) type Buttons = [bool; COUNT];
pub(crate) fn source(i: usize) -> &'static str {
    if i < stick::COUNT {
        crate::pads::NAMES[i]
    } else {
        CONTACTS[i - stick::COUNT]
    }
}
pub(crate) fn physical_buttons(
    pressed: stick::State,
    [left_click, right_click, left, whole, right]: [bool; 5],
) -> Buttons {
    let mut buttons = [false; COUNT];
    buttons[..stick::COUNT].copy_from_slice(&pressed);
    buttons[17] = right_click;
    buttons[stick::COUNT..].copy_from_slice(&[left_click, pressed[17], left, whole, right]);
    buttons
}
fn direction(x: f32, y: f32) -> usize {
    if x.hypot(y) < 0.14 {
        return 0;
    }
    1 + ((y.atan2(x) / std::f32::consts::FRAC_PI_4).round() as i32).rem_euclid(8) as usize
}
const ARROW: [&str; 9] = ["", "→", "↘", "↓", "↙", "←", "↖", "↑", "↗"];
struct Item {
    key: usize,
    chip: SignalChip,
    at: Instant,
}
#[derive(Default)]
pub struct Monitor {
    physical: History,
    output: History,
    layout: Option<Layout>,
    source_device: slint::SharedString,
}
#[derive(PartialEq)]
struct Layout {
    rows: ModelRc<Mapping>,
    game: bool,
    mode: i32,
    set: i32,
    file: slint::SharedString,
}
#[derive(Default)]
struct History {
    items: Vec<Item>,
    keys: [bool; 18],
    device: Option<(u32, i32)>,
    dirs: [usize; 2],
    mouse_dirs: [usize; 2],
    down: Buttons,
    delayed: [Vec<(usize, String)>; COUNT],
    width: i32,
    changed: bool,
}
impl History {
    fn push(&mut self, key: usize, label: String, held: bool) {
        let size = 38
            + label
                .chars()
                .map(|c| if c.is_ascii() { 8 } else { 14 })
                .sum::<i32>();
        self.items.push(Item {
            key,
            chip: SignalChip {
                label: label.into(),
                held,
                mouse: matches!(key, 400 | 401 | 600..=699),
                preview: key >= 400,
                keyboard: (500..600).contains(&key),
                size,
                offset: 0,
            },
            at: Instant::now(),
        });
        if self.items.len() > 32 {
            let old = self.items.iter().position(|i| !i.chip.held).unwrap_or(0);
            self.items.remove(old);
        }
        self.changed = true;
    }
    fn release(&mut self, key: usize) {
        if let Some(i) = self
            .items
            .iter_mut()
            .rev()
            .find(|i| i.key == key && i.chip.held)
        {
            i.chip.held = false;
            i.at = Instant::now();
            self.changed = true;
        }
    }
    fn motion(&mut self, i: usize, dir: usize) {
        if self.dirs[i] == dir {
            return;
        }
        self.dirs[i] = dir;
        let k = 300 + i;
        self.release(k);
        if dir != 0 {
            let part = ["左摇杆", "右摇杆"][i];
            self.push(k, format!("{part}{}", ARROW[dir]), true);
        }
    }
    fn render(&mut self) -> ModelRc<SignalChip> {
        let mut x = START;
        let mut chips = vec![];
        for i in self.items.iter().rev() {
            if x + i.chip.size > self.width - 200 {
                break;
            }
            x += i.chip.size + 6;
            chips.push(i.chip.clone());
        }
        chips.reverse();
        x = START;
        for c in &mut chips {
            c.offset = x;
            x += c.size + 6;
        }
        self.changed = false;
        ModelRc::from(chips.as_slice())
    }
    fn mapped(&mut self, buttons: Buttons, rows: &ModelRc<Mapping>, mask: i32, xy: [f32; 4]) {
        for (i, down) in buttons.into_iter().enumerate() {
            if down != self.down[i] {
                self.edge(i, down, rows.iter());
            }
        }
        self.mouse_preview(mask, [(xy[0], xy[1]), (xy[2], xy[3])]);
    }
    fn edge(&mut self, i: usize, down: bool, rows: impl Iterator<Item = crate::ui::Mapping>) {
        if self.down[i] == down {
            return;
        }
        self.down[i] = down;
        if !down {
            for item in &mut self.items {
                if item.key >= 500 && item.key % 100 == i && item.chip.held {
                    item.chip.held = false;
                    item.at = Instant::now();
                    self.changed = true;
                }
            }
            for (key, label) in std::mem::take(&mut self.delayed[i]) {
                self.push(key, label, false);
            }
            return;
        }
        for row in rows.filter(|r| r.source.as_str() == source(i)) {
            let output = row.output.rsplit("  /  ").next().unwrap_or_default();
            let key = match output.split_once(" · ").map(|p| p.0) {
                Some("键盘") => 500 + i,
                Some("鼠标") => 600 + i,
                Some("手柄" | "扳机") => 700 + i,
                _ => continue,
            };
            let name = crate::desktop::output(output);
            match row.trigger.as_str() {
                "普通按压" => self.push(key, format!("{name} 预览"), true),
                "开始按压" => self.push(key, format!("{name} ↓ 预览"), false),
                "释放按压" => self.delayed[i].push((key, format!("{name} ↑ 预览"))),
                _ => {}
            }
        }
    }
    fn mouse_preview(&mut self, mask: i32, axes: [(f32, f32); 2]) {
        for (i, (x, y)) in axes.into_iter().enumerate() {
            let dir = if mask & (1 << i) == 0 {
                0
            } else {
                direction(x, y)
            };
            if dir == self.mouse_dirs[i] {
                continue;
            }
            self.mouse_dirs[i] = dir;
            self.release(400 + i);
            if dir != 0 {
                self.push(
                    400 + i,
                    format!("{}杆鼠标预览 {}", ["左", "右"][i], ARROW[dir]),
                    true,
                );
            }
        }
    }
    fn prepare(&mut self, id: u32, mode: i32, width: i32) {
        if self.device != Some((id, mode)) {
            *self = Self {
                device: Some((id, mode)),
                changed: true,
                ..Default::default()
            };
        }
        let now = Instant::now();
        let count = self.items.len();
        self.items
            .retain(|e| e.chip.held || now.duration_since(e.at) < Duration::from_secs(7));
        self.changed |= self.width != width || count != self.items.len();
        self.width = width;
    }
    fn update(&mut self, id: u32, mode: i32, keys: [bool; 18], xy: [f32; 4], width: i32) {
        self.prepare(id, mode, width);
        let pad = [
            "A",
            "B",
            "X",
            "Y",
            "Back",
            "Home",
            "Start",
            "L3",
            "R3",
            "LB",
            "RB",
            "十字↑",
            "十字↓",
            "十字←",
            "十字→",
            "LT",
            "RT",
            "触控板",
        ];
        for (i, &down) in keys.iter().enumerate() {
            if self.keys[i] == down {
                continue;
            }
            if down {
                let label = match (mode, i) {
                    (1, 0..=3) => ["×", "○", "□", "△"][i],
                    (1, 9) => "L1",
                    (1, 10) => "R1",
                    (1, 15) => "L2",
                    (1, 16) => "R2",
                    (1, 4) => "Share",
                    (1, 6) => "Options",
                    (1, 5) => "PS",
                    (2, 4) => "−",
                    (2, 6) => "+",
                    (2, 9) => "L",
                    (2, 10) => "R",
                    (2, 15) => "ZL",
                    (2, 16) => "ZR",
                    (2, 0..=3) => ["B", "A", "Y", "X"][i],
                    _ => pad[i],
                };
                self.push(256 + i, label.to_owned(), true);
            } else {
                self.release(256 + i)
            }
        }
        self.keys = keys;
        self.motion(0, direction(xy[0], xy[1]));
        self.motion(1, direction(xy[2], xy[3]));
    }
}

fn width(w: &Studio) -> i32 {
    w.get_frame_w()
        - if w.get_input_name().is_empty() {
            0
        } else {
            435
        }
}

impl Monitor {
    fn reset_context(&mut self, layout: Layout, source_device: slint::SharedString) {
        // Editor::draw replaces the rows model on every layout edit, including
        // changes to a file with the same name and set index.
        if self.layout.as_ref() != Some(&layout) {
            self.layout = Some(layout);
            self.output = History::default();
            self.physical = History::default();
        }
        if self.source_device != source_device {
            self.source_device = source_device;
            self.physical = History::default();
        }
    }
    pub fn tick(&mut self, w: &Studio, pads: Option<&Pads>) {
        if !w.get_monitor() {
            if self.layout.is_some() {
                *self = Self::default();
            }
            if w.get_physical_signals().row_count() != 0 {
                w.set_physical_signals(ModelRc::default());
            }
            if w.get_signals().row_count() != 0 {
                w.set_signals(ModelRc::default());
            }
            if w.get_output_seen() {
                w.set_output_seen(false);
            }
            return;
        }
        let rows = w.get_rows();
        let game = w.get_game_mode();
        let mode = w.get_mode();
        self.reset_context(
            Layout {
                rows: rows.clone(),
                game,
                mode,
                set: w.get_set_index(),
                file: w.get_file(),
            },
            w.get_device(),
        );
        let width = width(w);
        let mask = w.get_mouse_sticks();
        // The physical layout preview also works without an active relay,
        // including game mode, paused output and initial configuration.
        let pressed = w.get_pressed();
        let physical = physical_buttons(
            std::array::from_fn(|i| pressed.row_data(i).unwrap_or(false)),
            [
                w.get_touch_left_click(),
                w.get_touch_right_click(),
                w.get_touch_left(),
                w.get_touch_down() || w.get_touch_down2(),
                w.get_touch_right(),
            ],
        );
        self.physical.prepare(0, mode, width);
        self.physical.mapped(
            physical,
            &rows,
            mask,
            [
                w.get_left_x(),
                w.get_left_y(),
                w.get_right_x(),
                w.get_right_y(),
            ],
        );
        if self.physical.changed {
            w.set_physical_signals(self.physical.render());
        }

        let out = if !game && w.get_running() && !w.get_stopping() && !w.get_paused() {
            pads.and_then(|p| p.output_preview(mode))
        } else {
            None
        };
        if w.get_output_seen() != out.is_some() {
            w.set_output_seen(out.is_some());
        }
        if let Some((id, keys, xy)) = out {
            self.output.update(id, mode, keys, xy, width);
            if self.output.changed {
                w.set_signals(self.output.render());
            }
        } else {
            if self.output.device.is_some() {
                self.output = History::default();
            }
            if w.get_signals().row_count() != 0 {
                w.set_signals(ModelRc::default());
            }
        }
    }
    pub fn demo(w: &Studio) {
        let mut m = History::default();
        let width = width(w);
        for k in [0, 1, 9, 15, 8] {
            let mut keys = [false; 18];
            keys[k] = true;
            m.update(1, 1, keys, [0.; 4], width);
        }
        m.update(1, 1, m.keys, [0.7, -0.7, 0., 0.9], width);
        w.set_signals(m.render());
        let mut m = History::default();
        m.prepare(0, 1, width);
        m.edge(
            0,
            true,
            std::iter::once(crate::ui::Mapping {
                source: "下方键".into(),
                trigger: "普通按压".into(),
                output: "键盘 · SPACE".into(),
            }),
        );
        m.mouse_preview(2, [(0., 0.), (0., 0.9)]);
        w.set_physical_signals(m.render());
    }
}
#[test]
fn new_output_never_inherits_old_signals() {
    let mut m = History::default();
    let mut keys = [false; 18];
    keys[0] = true;
    m.update(7, 1, keys, [0.; 4], 1120);
    assert_eq!(m.items[0].chip.label.as_str(), "×");
    m.update(7, 1, keys, [0.; 4], 1120);
    assert_eq!(m.items.len(), 1);
    m.update(8, 1, [false; 18], [0.; 4], 1120);
    assert!(m.items.is_empty());
    m.update(8, 0, keys, [0.; 4], 1120);
    assert_eq!(m.items[0].chip.label.as_str(), "A");
    m.update(8, 2, keys, [0.; 4], 1120);
    assert_eq!(m.items.len(), 1);
    assert_eq!(m.items[0].chip.label.as_str(), "B");
}
#[test]
fn signals_are_directional_and_bounded() {
    let mut m = History::default();
    for (x, y, i) in [
        (0., 0., 0),
        (1., 0., 1),
        (1., 1., 2),
        (0., 1., 3),
        (-1., 1., 4),
        (-1., 0., 5),
        (-1., -1., 6),
        (0., -1., 7),
        (1., -1., 8),
    ] {
        assert_eq!(direction(x, y), i);
        m.motion(1, i);
        m.motion(1, i);
    }
    assert_eq!(m.items.len(), 8);
    assert_eq!(m.items.iter().filter(|v| v.chip.held).count(), 1);
    m.motion(1, 0);
    assert!(m.items.iter().all(|v| !v.chip.held));
    for k in 0..60 {
        m.push(k, "A".into(), false)
    }
    assert_eq!(m.items.len(), 32);
}

#[test]
fn mouse_preview_only_uses_assigned_sticks() {
    let mut m = History::default();
    m.mouse_preview(1, [(0.9, -0.9), (0.9, 0.)]);
    assert_eq!(m.items.len(), 1);
    assert!(m.items[0].chip.mouse && m.items[0].chip.label.ends_with("↗"));
    m.mouse_preview(0, [(0.9, -0.9), (0.9, 0.)]);
    assert!(!m.items[0].chip.held);
}

#[test]
fn mapped_buttons_are_not_raw_input_or_duplicate_virtual_output() {
    let rows = || {
        ["跳跃  /  键盘 · SPACE", "手柄 · A", "鼠标 · LEFT"]
            .into_iter()
            .map(|label| Mapping {
                source: "下方键".into(),
                trigger: "普通按压".into(),
                output: label.into(),
            })
    };
    let mut m = History::default();
    m.edge(1, true, rows());
    assert!(m.items.is_empty());
    m.edge(0, true, rows());
    m.edge(0, true, rows());
    assert_eq!(m.items.len(), 3);
    assert!(m.items[0].chip.label.starts_with("空格") && m.items[0].chip.keyboard);
    assert!(m.items[1].chip.preview && !m.items[1].chip.mouse);
    assert!(m.items[2].chip.mouse);
    m.edge(0, false, rows());
    assert!(m.items.iter().all(|e| !e.chip.held));
    m.edge(0, true, rows());
    assert_eq!(m.items.len(), 6);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mappings() -> ModelRc<Mapping> {
        ModelRc::from(
            [
                ("下方键", "普通按压", "键盘 · W"),
                ("下方键", "普通按压", "手柄 · B"),
                ("下方键", "释放按压", "鼠标 · LEFT"),
                ("右方键", "普通按压", "键盘 · R"),
                ("左摇杆上", "开始按压", "键盘 · U"),
            ]
            .map(|(source, trigger, output)| Mapping {
                source: source.into(),
                trigger: trigger.into(),
                output: output.into(),
            })
            .as_slice(),
        )
    }
    fn layout(rows: &ModelRc<Mapping>, game: bool) -> Layout {
        Layout {
            rows: rows.clone(),
            game,
            file: "same.vdf".into(),
            set: 0,
            mode: 1,
        }
    }
    #[test]
    fn physical_preview_needs_no_relay_and_keeps_its_own_releases() {
        let rows = mappings();
        for game in [true, false] {
            let mut monitor = Monitor::default();
            monitor.reset_context(layout(&rows, game), "real".into());
            let mut down = [false; COUNT];
            down[0] = true;
            monitor.physical.prepare(0, 1, 1120);
            monitor.physical.mapped(down, &rows, 0, [0.; 4]);
            assert_eq!(monitor.physical.items.len(), 2);
            assert!(
                monitor
                    .physical
                    .items
                    .iter()
                    .all(|i| i.chip.preview && i.chip.held)
            );
            assert!(monitor.output.items.is_empty());
            // No physical release should be synthesized by a virtual disconnect.
            monitor.output.update(1, 1, [false; 18], [0.; 4], 1120);
            monitor.output = History::default();
            monitor.reset_context(layout(&rows, game), "real".into());
            monitor.physical.mapped([false; COUNT], &rows, 0, [0.; 4]);
            assert_eq!(monitor.physical.items.len(), 3);
            assert!(monitor.physical.items.iter().all(|i| !i.chip.held));
            let release = &monitor.physical.items.last().unwrap().chip;
            assert!(release.mouse && release.preview && release.label.contains('↑'));
            assert!(monitor.output.items.is_empty());
        }
    }
    #[test]
    fn virtual_readback_never_replays_layout_commands() {
        let rows = mappings();
        let mut monitor = Monitor::default();
        monitor.reset_context(layout(&rows, false), "real".into());
        let mut physical = [false; COUNT];
        physical[0] = true;
        monitor.physical.mapped(physical, &rows, 0, [0.; 4]);
        let mut keys = [false; 18];
        keys[1] = true;
        let xy = [0., -0.9, 0.95, 0.];
        let out = &mut monitor.output;
        for _ in 0..2 {
            out.update(7, 1, keys, xy, 1120);
        }
        let chips = out.render();
        assert_eq!(chips.row_count(), 3);
        assert_eq!(chips.row_data(0).unwrap().offset, START);
        assert!(chips.iter().any(|c| !c.preview && c.label == "○"));
        assert!(chips.iter().all(|c| !c.preview && !c.keyboard && !c.mouse));
        assert_eq!(monitor.physical.items.len(), 2);
        monitor.reset_context(layout(&rows, false), "other".into());
        assert!(monitor.physical.items.is_empty());
        assert_eq!(monitor.output.items.len(), 3);
    }
    #[test]
    fn layout_edit_or_mode_change_clears_history_and_pending_releases() {
        let rows = mappings();
        for next in [layout(&rows, true), layout(&mappings(), false)] {
            let mut m = Monitor::default();
            m.reset_context(layout(&rows, false), "real".into());
            m.physical.edge(0, true, rows.iter());
            assert!(!m.physical.delayed[0].is_empty());
            m.reset_context(next, "real".into());
            for history in [&m.physical, &m.output] {
                assert!(history.items.is_empty());
                assert!(history.delayed[0].is_empty());
                assert!(!history.down[0]);
            }
        }
    }
    #[test]
    fn touch_clicks_and_contacts_do_not_invent_a_right_hand_contact() {
        let mut pressed = [false; stick::COUNT];
        pressed[17] = true;
        let physical = physical_buttons(pressed, [true, false, true, true, false]);
        let names = |buttons: Buttons| {
            buttons
                .into_iter()
                .enumerate()
                .filter(|(_, on)| *on)
                .map(|(i, _)| source(i))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(physical),
            ["左触控板", "中触控板", "左触控板触摸", "中触控板触摸"]
        );
    }
}

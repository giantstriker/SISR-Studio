use crate::{
    Studio,
    advanced::{layout, menus},
    profile::Profile,
};
use slint::Model;
pub(crate) mod bar;
pub(crate) mod geometry;
mod window;
use bar::Bar;
use geometry::{Geometry, Shape};

pub(crate) fn colors(s: &str) -> Option<[u32; 2]> {
    let mut words = s.split_whitespace();
    let parse = |v: &str| {
        let h = v.strip_prefix('#')?;
        if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(h, 16).ok()
    };
    let pair = [parse(words.next()?)?, parse(words.next()?)?];
    words.next().is_none().then_some(pair)
}
struct Art {
    image: Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>>,
    colors: Option<[u32; 2]>,
}
const WAIT: usize = usize::MAX;
struct Menu {
    on_release: bool,
    art: Vec<Art>,
    scale: i32,
    source: &'static str,
    shifted: bool,
    modifiers: Vec<String>,
    geometry: Geometry,
    title: String,
    labels: Vec<String>,
    outputs: Vec<Option<u32>>,
    opacity: u8,
    bar: std::cell::Cell<Bar>,
}
fn output(s: &str) -> Option<u32> {
    let k = s.strip_prefix("xinput_button ")?;
    [
        "A",
        "B",
        "X",
        "Y",
        "BACK",
        "GUIDE",
        "START",
        "STICK_LEFT",
        "STICK_RIGHT",
        "SHOULDER_LEFT",
        "SHOULDER_RIGHT",
        "DPAD_UP",
        "DPAD_DOWN",
        "DPAD_LEFT",
        "DPAD_RIGHT",
    ]
    .iter()
    .position(|&name| name == k)
    .map(|i| 1 << i)
}
fn catalog(p: &Profile, set: usize) -> Vec<Menu> {
    let mut list = vec![];
    let Ok(root) = crate::vdf::read(&p.text) else {
        return list;
    };
    let Ok(pre) = layout::preset(&root, p, set) else {
        return list;
    };
    let steam = crate::catalog::steam().unwrap_or_default();
    for &(source, area) in layout::SOURCES {
        let shift = p.sets[set].shifts.iter().find(|s| s.source == source);
        for shifted in [true, false] {
            let Ok(Some(group)) = layout::Zone::Source(source.into(), shifted).find(&root, pre)
            else {
                continue;
            };
            let Some(g) = menus::resolve(&root, group) else {
                continue;
            };
            if !layout::menu_source(source, g.text("mode")) {
                continue;
            }
            let entries = menus::slots(g);
            let center = entries.last().is_some_and(|(n, _)| *n == 20);
            let n = entries.len() - usize::from(center);
            if n > 20 || (n == 0 && !center) {
                continue;
            }
            let shape = match g.text("mode") {
                "radial_menu" => Shape::Ring,
                "touch_menu" => Shape::Grid,
                _ => Shape::Bar,
            };
            let setting = |key: &str| {
                g.get("settings")
                    .and_then(|s| s.text(key).parse::<i32>().ok())
            };
            let dead = setting("touchmenu_inner_deadzone")
                .map_or(0.2, |d| d.clamp(0, 32767) as f32 / 32767.);
            let art = entries
                .iter()
                .map(|(_, entry)| {
                    let mut parts = menus::command(entry)
                        .unwrap_or_default()
                        .split(',')
                        .map(str::trim);
                    let name = parts.nth(2).unwrap_or_default();
                    Art {
                        image: crate::desktop::layout_editor::icons::pixels(
                            &steam.to_string_lossy(),
                            name,
                        ),
                        colors: parts.next().and_then(colors),
                    }
                })
                .collect();
            let mut outputs = vec![];
            let labels = entries
                .iter()
                .map(|(_, e)| {
                    let mut parts = menus::command(e).unwrap_or("").split(',').map(str::trim);
                    let cmd = parts.next().unwrap_or_default();
                    let simple = e.get("activators").is_some_and(|a| {
                        a.children.len() == 1
                            && a.children[0].name.eq_ignore_ascii_case("Full_Press")
                            && a.children[0]
                                .get("bindings")
                                .is_some_and(|b| b.all("binding").count() == 1)
                            && a.children[0].get("settings").is_none_or(|s| {
                                s.children.iter().all(|k| k.name == "haptic_intensity")
                            })
                    });
                    outputs.push(if simple { output(cmd) } else { None });
                    let name = parts.next().unwrap_or_default();
                    let label = if !name.is_empty() {
                        name
                    } else if cmd.is_empty() {
                        "—"
                    } else {
                        cmd.split_once(' ').map_or(cmd, |(_, k)| k)
                    };
                    match label {
                        "DPAD_UP" => "↑",
                        "DPAD_DOWN" => "↓",
                        "DPAD_LEFT" => "←",
                        "DPAD_RIGHT" => "→",
                        s => s,
                    }
                    .to_owned()
                })
                .collect();
            let modifiers = shift.map(|s| s.modifiers.clone()).unwrap_or_default();
            list.push(Menu {
                on_release: shifted
                    && setting("touchmenu_button_fire_type").unwrap_or_else(|| {
                        if shape == Shape::Ring && menus::fire_default(&root, g) == "2" {
                            2
                        } else {
                            0
                        }
                    }) == 2,
                art,
                scale: setting("touch_menu_scale").unwrap_or(100).clamp(1, 200),
                source,
                shifted,
                modifiers,
                bar: Bar::new(g).into(),
                geometry: Geometry {
                    shape,
                    n,
                    center,
                    dead,
                },
                title: format!(
                    "{}{}  ·  {}",
                    if shifted { "切换 · " } else { "" },
                    area,
                    menus::title(g)
                ),
                labels,
                outputs,
                opacity: (setting("touch_menu_opacity").unwrap_or(90).clamp(0, 100) * 255 / 100)
                    as u8,
            });
        }
    }
    list
}

#[derive(Default)]
struct Input {
    axes: [i16; 4],
    touch: [(bool, f32, f32); 2],
    buttons: [bool; 18],
    triggers: [u8; 2],
    out: u32,
}
impl Input {
    fn held(&self, key: &str) -> bool {
        match key {
            "左扳机软拉" => self.triggers[0] > 30,
            "右扳机软拉" => self.triggers[1] > 30,
            "左扳机" => self.triggers[0] >= 240,
            "右扳机" => self.triggers[1] >= 240,
            "左触控板触摸" | "右触控板触摸" | "触控板" | "左触控板" => {
                self.touch.iter().any(|&(down, x, _)| {
                    down && (x < 0.5) == key.starts_with('左')
                        && (key.ends_with("触摸") || self.buttons[17])
                })
            }
            _ => crate::pads::NAMES[..18]
                .iter()
                .position(|&s| s == key)
                .is_some_and(|i| self.buttons[i]),
        }
    }
    fn point(&self, source: &str) -> Option<(f32, f32)> {
        let b = |i: usize| i32::from(self.buttons[i]) as f32;
        let [lx, ly, rx, ry] = self.axes.map(|v| v as f32 / 32768.);
        let (x, y) = match source {
            "joystick" => (lx, ly),
            "right_joystick" => (rx, ry),
            "button_diamond" => (b(1) - b(2), b(0) - b(3)),
            "dpad" => (b(14) - b(13), b(12) - b(11)),
            _ => {
                return self.touch.iter().find_map(|&(down, x, y)| {
                    if !down {
                        None
                    } else {
                        match source {
                            "center_trackpad" => Some((x, y)),
                            "left_trackpad" if x < 0.5 => Some((2. * x, y)),
                            "right_trackpad" if x >= 0.5 => Some((2. * x - 1., y)),
                            _ => None,
                        }
                    }
                });
            }
        };
        (x.hypot(y) > 0.10).then_some(((x + 1.) / 2., (y + 1.) / 2.))
    }
    fn select(&self, menus: &[Menu]) -> Option<(usize, usize)> {
        menus
            .iter()
            .enumerate()
            .filter_map(|(i, m)| {
                if m.shifted != m.modifiers.iter().any(|key| self.held(key)) {
                    let mut bar = m.bar.get();
                    bar.dismiss();
                    m.bar.set(bar);
                    return None;
                }
                let slot = if m.geometry.shape == Shape::Bar && !m.source.ends_with("trackpad") {
                    let mut bar = m.bar.get();
                    let slot = bar.step(m.geometry.n, self.point(m.source));
                    m.bar.set(bar);
                    slot?
                } else if m.source.ends_with("gyro") {
                    // No pointer coordinates from Steam. Show confirmation only
                    // for an unambiguous virtual button, never invent a cursor.
                    let mut matches = m
                        .outputs
                        .iter()
                        .enumerate()
                        .filter(|(_, k)| k.is_some_and(|mask| mask == self.out));
                    let first = matches.next()?.0;
                    if matches.next().is_some() {
                        return None;
                    }
                    first
                } else {
                    let (x, y) = self.point(m.source)?;
                    m.geometry.hit(x, y, true)?
                };
                Some((i, slot))
            })
            .max_by_key(|(i, _)| {
                let m = &menus[*i];
                (
                    m.shifted,
                    !m.source.ends_with("gyro"),
                    m.source.ends_with("trackpad"),
                )
            })
    }
}

#[derive(Default)]
pub(crate) struct Hud {
    confirmed: Option<(usize, usize)>,
    armed: Option<(usize, usize, u64)>,
    pending: Option<(std::time::Instant, u64, u32)>,
    theme: i32,
    window: window::Popup,
    text: String,
    set: usize,
    menus: Vec<Menu>,
    active: Option<(usize, usize)>,
}
impl Hud {
    pub fn hide(&mut self) {
        self.confirmed = None;
        self.armed = None;
        self.pending = None;
        for m in &self.menus {
            let mut bar = m.bar.get();
            bar.dismiss();
            m.bar.set(bar);
        }
        self.hide_window();
    }
    fn hide_window(&mut self) {
        if self.active.take().is_some() {
            self.window.hide()
        }
    }
    pub fn tick(&mut self, u: &Studio, p: &Profile, out: u32) {
        let set = crate::motion_ms::hud_set(p).unwrap_or(u.get_set_index() as usize);
        if self.text != p.text || self.set != set {
            self.hide();
            self.text.clone_from(&p.text);
            self.set = set;
            self.menus = if p.text.contains("radial_menu")
                || p.text.contains("touch_menu")
                || p.text.contains("hotbar")
            {
                catalog(p, set)
            } else {
                vec![]
            };
        }
        if self.menus.is_empty() {
            return;
        }
        let r = crate::detection::read(u.get_virtual_model());
        let pressed = u.get_pressed();
        let input = Input {
            axes: r.axes,
            triggers: r.triggers,
            buttons: std::array::from_fn(|i| pressed.row_data(i).unwrap_or(false)),
            touch: [
                (u.get_touch_down(), u.get_touch_x(), u.get_touch_y()),
                (u.get_touch_down2(), u.get_touch_x2(), u.get_touch_y2()),
            ],
            out,
        };
        let selection = input.select(&self.menus);
        if self.confirmed != selection {
            self.confirmed = None;
        }
        if let Some((i, slot)) = selection {
            let m = &self.menus[i];
            if m.geometry.shape == Shape::Bar
                && m.source.ends_with("joystick")
                && input
                    .point(m.source)
                    .is_some_and(|(x, y)| y < 0.25 && (x - 0.5).abs() < 0.5 - y)
            {
                self.confirmed = Some((i, slot));
            }
        }
        let now = std::time::Instant::now();
        // syncing is the persistent LiveSync preference, not a busy indicator.
        if u.get_dirty() || u.get_steam_editor_busy() {
            self.armed = None;
            self.pending = None;
        } else {
            if let Some((i, slot, cursor)) = self.armed.take() {
                let m = &self.menus[i];
                if !m.modifiers.iter().any(|key| input.held(key))
                    && let Some(mask) = m.outputs[slot]
                {
                    self.pending = Some((now, cursor, mask));
                }
            }
            if let Some((at, cursor, mask)) = self.pending
                && now.duration_since(at).as_millis() >= 28
            {
                self.pending = None;
                if now.duration_since(at).as_millis() < 150 {
                    crate::engine::menu_release(cursor, mask);
                }
            }
            if let Some((i, slot)) = selection {
                let m = &self.menus[i];
                if m.on_release
                    && self.confirmed.is_none()
                    && m.outputs[slot].is_some()
                    && m.modifiers.len() == 1
                    && (m.source.ends_with("joystick") || m.source.ends_with("trackpad"))
                    && let Some(batch) = crate::engine::output::Reports::read(0)
                    && batch.last.mapped
                    && batch.last.keys & m.outputs[slot].unwrap() == 0
                {
                    crate::engine::menu_release(
                        batch.last.cursor(),
                        m.outputs[slot].unwrap() | (1 << 31),
                    );
                    self.armed = Some((i, slot, batch.last.cursor()));
                }
            }
        }
        if !u.get_menu_hud() {
            self.hide_window();
            return;
        }
        let waiting = self
            .menus
            .iter()
            .position(|m| m.shifted && m.opacity != 0 && m.modifiers.iter().any(|k| input.held(k)));
        let next = selection
            .filter(|(i, _)| {
                self.menus[*i].opacity != 0 && (waiting.is_none() || self.menus[*i].shifted)
            })
            .or_else(|| waiting.map(|i| (i, WAIT)));
        if self.theme != u.get_theme_index() {
            self.hide_window();
            self.theme = u.get_theme_index();
        }
        if self.active == next {
            return;
        }
        if let Some((i, slot)) = next {
            if self.window.show(&self.menus[i], slot, self.theme) {
                self.active = next
            } else {
                self.hide_window()
            }
        } else {
            self.hide_window()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_steam_icon_colors() {
        assert_eq!(colors("#232323 #00AD3D"), Some([0x232323, 0x00ad3d]));
        for bad in ["", "#zzzzzz #123456", "#123456 #123456 extra", "#123456"] {
            assert_eq!(colors(bad), None);
        }
    }
    pub(super) fn menu(shape: Shape, source: &'static str, shifted: bool) -> Menu {
        Menu {
            source,
            shifted,
            on_release: false,
            modifiers: vec!["右肩键".into()],
            geometry: Geometry {
                shape,
                n: 4,
                center: false,
                dead: 0.2,
            },
            title: "HUD".into(),
            labels: vec![],
            art: vec![],
            scale: 100,
            outputs: vec![],
            opacity: 220,
            bar: Default::default(),
        }
    }
    #[test]
    fn center_only_steam_radial() {
        let mut m = menu(Shape::Ring, "joystick", false);
        m.geometry.center = true;
        m.geometry.n = 0;
        assert_eq!(m.geometry.hit(0.5, 0.5, false), Some(0));
        assert_eq!(m.geometry.hit(0.1, 0.5, false), None);
        assert_eq!(m.geometry.hit(0.1, 0.5, true), Some(0));
    }
    #[test]
    fn directions_and_release() {
        let mut input = Input::default();
        let list = [menu(Shape::Ring, "right_joystick", true)];
        for (i, (x, y)) in [(0, -32768), (32767, 0), (0, 32767), (-32768, 0)]
            .into_iter()
            .enumerate()
        {
            input.axes = [0, 0, x, y];
            assert_eq!(input.select(&list), None);
            input.buttons[10] = true;
            assert_eq!(input.select(&list), Some((0, i)));
            input.buttons[10] = false;
            assert_eq!(input.select(&list), None);
        }
        input.axes = [0, 0, 3400, 0];
        input.buttons[10] = true;
        assert_eq!(input.select(&list), None);
    }
    #[test]
    fn same_contact_changes_target_with_modifier() {
        for shape in [Shape::Ring, Shape::Bar, Shape::Grid] {
            let list = [
                menu(shape, "right_trackpad", false),
                menu(shape, "right_trackpad", true),
            ];
            let mut input = Input::default();
            input.touch[0] = (true, 0.2, 0.2);
            assert_eq!(input.select(&list), None);
            input.touch[0] = (true, 0.98, 0.49);
            let slot = if shape == Shape::Bar { 3 } else { 1 };
            assert_eq!(input.select(&list), Some((0, slot)));
            input.buttons[10] = true;
            assert_eq!(input.select(&list), Some((1, slot)));
            input.touch[0].0 = false;
            assert_eq!(input.select(&list), None);
        }
    }
    #[test]
    fn held_menu_fixture() {
        let Some(folder) = std::env::var_os("SISR_QA_HELD_MENUS") else {
            return;
        };
        let dir = std::path::PathBuf::from(folder);
        for (name, id) in [("HoldMenu", "59"), ("HoldBar", "61")] {
            let text = std::fs::read_to_string(dir.join("base.vdf"))
                .unwrap()
                .replace("HudReady", name);
            let mut p = Profile::parse(text).unwrap();
            p = p.shift_to_menu(0, "right_joystick", "右肩键", id).unwrap();
            p = p.shift_to_menu(0, "joystick", "左肩键", "60").unwrap();
            let ms = catalog(&p, 0);
            for source in ["joystick", "right_joystick"] {
                let m = ms.iter().find(|m| m.shifted && m.source == source).unwrap();
                assert!(m.on_release && m.outputs.iter().all(|k| k.is_some()));
            }
            std::fs::write(dir.join(format!("{name}.vdf")), p.text).unwrap();
        }
    }
    #[test]
    fn linked_shift_suppresses_primary_even_for_non_menu_shift() {
        let mut p = Profile::parse(
            r#""controller_mappings" {
            "group" { "id" "0" "mode" "switches" "inputs" {} }
            "preset" { "id" "0" "group_source_bindings" { "0" "switch active" } }
        }"#
            .into(),
        )
        .unwrap();
        p = p.create_linked_menu(0, "right_joystick", 0, "R").unwrap();
        let q = p
            .set_mode_shift(0, "right_joystick", "右肩键", "dpad")
            .unwrap();
        let list = catalog(&q, 0);
        assert_eq!(list.len(), 1);
        let mut input = Input {
            axes: [0, 0, 0, -32768],
            ..Default::default()
        };
        assert_eq!(input.select(&list), Some((0, 0)));
        input.buttons[10] = true;
        assert_eq!(input.select(&list), None);
    }
}

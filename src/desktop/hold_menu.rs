use super::*;
use crate::advanced::{layout, menus};
use layout_editor::Selection;

#[derive(Default)]
pub(super) struct Picker {
    input: String,
    set: usize,
    area: Option<usize>,
    page: usize,
    items: Vec<(String, String, String, String)>,
}

const AREAS: [(&str, &str); 5] = [
    ("joystick", "左摇杆"),
    ("right_joystick", "右摇杆"),
    ("left_trackpad", "左触控板"),
    ("center_trackpad", "中触控板"),
    ("right_trackpad", "右触控板"),
];

fn current<'a>(
    p: &'a Profile,
    i: usize,
    source: &str,
    key: &str,
) -> Result<Option<&'a str>, String> {
    let set = p.sets.get(i).ok_or("操作集已切换")?;
    let mut shifts = set.shifts.iter().filter(|s| s.source == source);
    let Some(s) = shifts.next() else {
        return Ok(None);
    };
    if shifts.next().is_some() || s.modifiers.len() != 1 || s.modifiers[0] != key {
        return Err("已有其他模式切换".into());
    }
    s.menu
        .as_deref()
        .map(Some)
        .ok_or_else(|| "已有其他切换行为".into())
}

fn bind(
    p: &Profile,
    i: usize,
    source: &str,
    key: &str,
    cmd: &str,
    arg: &str,
) -> Result<Profile, String> {
    let active = current(p, i, source, key)?.is_some();
    match cmd {
        "remove" if active => p.set_mode_shift(i, source, "", ""),
        "use" if active => {
            layout::Zone::Source(source.into(), true).retarget_shift(p, i, "reference", Some(arg))
        }
        "use" => layout_editor::bind_menu(p, i, source, key, arg),
        "new" => {
            let kind = arg
                .parse::<usize>()
                .ok()
                .filter(|&n| n < 3)
                .ok_or("无效菜单类型")?;
            shift_view::create_shift_menu(p, i, source, kind, (!active).then_some(key))
        }
        "fire" if active => layout_editor::set_menu_fire(p, i, source, arg),
        _ => Err("请重新选择操作区域".into()),
    }
}

impl Picker {
    fn load(&mut self, p: &Profile) -> Result<(), String> {
        let root = crate::vdf::read(&p.text)?;
        let Some((source, _)) = self.area.and_then(|n| AREAS.get(n)) else {
            return Ok(());
        };
        let pre = layout::preset(&root, p, self.set)?;
        let linked = layout::Zone::Source((*source).into(), true)
            .find(&root, pre)?
            .and_then(|g| menus::resolve(&root, g))
            .map(|m| m.text("id"));
        self.items = root
            .all("group")
            .filter(|g| advanced::menu(g) && layout::menu_source(source, g.text("mode")))
            .map(|g| {
                let mode = g.text("mode");
                let kind = match mode {
                    "radial_menu" => "径向菜单",
                    "touch_menu" => "触摸菜单",
                    _ => "快捷栏",
                };
                let fire = if linked == Some(g.text("id")) {
                    g.get("settings")
                        .map(|s| s.text("touchmenu_button_fire_type"))
                        .filter(|v| !v.is_empty())
                        .unwrap_or_else(|| {
                            if mode == "radial_menu" {
                                menus::fire_default(&root, g)
                            } else {
                                "0"
                            }
                        })
                } else {
                    ""
                };
                (
                    g.text("id").into(),
                    menus::title(g).into(),
                    kind.into(),
                    fire.into(),
                )
            })
            .collect();
        Ok(())
    }
}

impl Desk {
    pub(super) fn hold_action(
        &mut self,
        u: &Studio,
        state: &State,
        op: &str,
        v: &str,
    ) -> Result<bool, String> {
        if op != "hold" {
            if self.hold_picker.is_some()
                && matches!(op, "escape" | "closequick" | "dismiss")
                && self.popup.is_empty()
            {
                return self.hold_action(u, state, "hold", "back");
            }
            if !matches!(op, "block" | "min" | "max") {
                self.hold_picker = None;
            }
            return Ok(false);
        }
        let input = u.get_input_name();
        let i = u.get_set_index() as usize;
        if !layout::MODIFIERS.contains(&input.as_str())
            || !u.get_layout_loaded()
            || i >= state.borrow().profile.base_set_count()
        {
            self.hold_picker = None;
            return Err("请先在手柄图上选择激活键".into());
        }
        if v == "open" {
            self.hold_picker = Some(Picker {
                input: input.to_string(),
                set: i,
                ..Default::default()
            });
            return Ok(true);
        }
        let Some(panel) = self.hold_picker.as_mut() else {
            return Ok(true);
        };
        if panel.input != input.as_str() || panel.set != i {
            self.hold_picker = None;
            return Ok(true);
        }
        let (cmd, arg) = v.split_once(':').unwrap_or((v, ""));
        match cmd {
            "back" => {
                if panel.area.take().is_none() {
                    self.hold_picker = None;
                }
                return Ok(true);
            }
            "area" => {
                let n = arg
                    .parse::<usize>()
                    .ok()
                    .filter(|&n| n < AREAS.len())
                    .ok_or("无效区域")?;
                current(&state.borrow().profile, i, AREAS[n].0, &input)?;
                panel.area = Some(n);
                panel.page = 0;
            }
            "prev" => panel.page = panel.page.saturating_sub(1),
            "next" => panel.page += 1,
            _ => {
                let source = AREAS[panel.area.ok_or("请选择操作区域")?].0;
                let selection = Selection::read(u);
                apply_change(u, state, i, |p| bind(p, i, source, &input, cmd, arg))?;
                selection.restore(u);
                notify(
                    u,
                    0,
                    if cmd == "remove" {
                        "已解除菜单关联，普通映射已保留"
                    } else {
                        "已更新虚拟菜单，可撤销"
                    },
                );
            }
        }
        panel.load(&state.borrow().profile)?;
        Ok(true)
    }

    pub(super) fn hold_view(&self, f: &mut Frame, u: &Studio, p: &Profile) {
        let x = f.w - 422;
        let key = u.get_input_name();
        let i = u.get_set_index() as usize;
        if !u.get_layout_loaded()
            || i >= p.base_set_count()
            || !layout::MODIFIERS.contains(&key.as_str())
        {
            return self.mapping_panel(f, u, p, Self::quick);
        }
        let Some(panel) = self
            .hold_picker
            .as_ref()
            .filter(|h| h.input == key.as_str() && h.set == i)
        else {
            let first = f.v.len();
            f.h -= 34;
            self.mapping_panel(f, u, p, Self::quick);
            f.h += 34;
            for t in &mut f.v[first..] {
                t.y += 34;
            }
            f.tile(x - 13, 97, 435, 34, SURF);
            f.text(
                x,
                101,
                270,
                26,
                format!(
                    "按住 {} 打开菜单",
                    shift_view::modifier(input_mode(u), &key)
                ),
                12,
                DIM,
            );
            f.btn(x + 276, 101, 132, 26, "虚拟菜单  ›", "hold:open", KEY)
                .ink = col(CYAN);
            return;
        };
        f.tile(x - 13, 97, 435, f.h - 162, SURF).action = "block".into();
        f.btn(x, 105, 70, 28, "‹ 返回", "hold:back", KEY);
        f.text(
            x + 80,
            105,
            287,
            28,
            format!(
                "虚拟菜单 · 激活键 {}",
                shift_view::modifier(input_mode(u), &key)
            ),
            15,
            WHITE,
        )
        .bold = true;
        f.btn(x + 378, 105, 30, 28, "×", "hold:back", ROW);
        let Some(n) = panel.area else {
            f.text(
                x,
                145,
                406,
                24,
                "按住激活键时，用哪个区域选择菜单项？",
                13,
                INK,
            );
            for (j, &(source, title)) in AREAS.iter().enumerate() {
                let y = 180 + j as i32 * 47;
                match current(p, i, source, &key) {
                    Ok(menu) => {
                        let label = menu.map_or_else(
                            || format!("{title}    ›"),
                            |m| format!("{title}  ·  {m}    ›"),
                        );
                        f.btn(
                            x,
                            y,
                            407,
                            40,
                            label,
                            format!("hold:area:{j}"),
                            if menu.is_some() { BLUE } else { KEY },
                        );
                    }
                    Err(e) => {
                        f.text(x + 10, y, 391, 40, format!("{title}  ·  {e}"), 12, DIM);
                    }
                }
            }
            f.text(x, 421, 407, 24, "松开后恢复该区域的普通映射。", 12, DIM);
            return;
        };
        let title = AREAS[n].1;
        let active = panel.items.iter().find(|r| !r.3.is_empty());
        f.text(x, 143, 402, 25, format!("{title}  ·  选择菜单"), 14, WHITE)
            .bold = true;
        for (j, name) in ["创建径向菜单", "创建触摸菜单", "创建快捷栏"]
            .iter()
            .enumerate()
        {
            f.btn(
                x + j as i32 * 137,
                175,
                131,
                30,
                *name,
                format!("hold:new:{j}"),
                KEY,
            )
            .font = 12;
        }
        let mut y = 216;
        if let Some((_, name, kind, fire)) = active {
            f.text(x, y, 310, 28, format!("已关联 · {name}"), 13, CYAN);
            f.btn(x + 320, y, 86, 28, "解除关联", "hold:remove", KEY);
            y += 34;
            f.text(x, y, 400, 22, "确认方式 · 同一菜单的所有关联共用", 11, DIM);
            y += 24;
            let bar = kind == "快捷栏";
            for (j, label) in ["按下确认", "松开确认", "抬手或松键", "始终激活"]
                .iter()
                .enumerate()
            {
                if bar && !matches!(j, 0 | 2) {
                    continue;
                }
                let w = if bar { 204 } else { 102 };
                let caption = if bar && j == 0 {
                    "原生确认"
                } else {
                    *label
                };
                f.btn(
                    x + j as i32 * 102,
                    y,
                    w - 4,
                    28,
                    caption,
                    format!("hold:fire:{j}"),
                    if *fire == j.to_string() { BLUE } else { KEY },
                )
                .font = 12;
            }
            y += 38;
        }
        if panel.items.is_empty() {
            f.text(x, y, 405, 30, "还没有虚拟菜单，请先在上方创建。", 13, DIM);
            return;
        }
        let rows = ((f.h - y - 113) / 37).max(1) as usize;
        let pages = panel.items.len().div_ceil(rows);
        let page = panel.page.min(pages - 1);
        for (id, name, kind, fire) in panel.items.iter().skip(page * rows).take(rows) {
            f.btn(
                x,
                y,
                406,
                32,
                format!("{kind}  ·  {name}"),
                format!("hold:use:{id}"),
                if fire.is_empty() { ROW } else { BLUE },
            );
            y += 37;
        }
        if pages > 1 {
            f.btn(x, y, 110, 28, "上一页", "hold:prev", KEY);
            f.text(
                x + 120,
                y,
                160,
                28,
                format!("{} / {pages}", page + 1),
                12,
                INK,
            )
            .align = 1;
            if page + 1 < pages {
                f.btn(x + 296, y, 110, 28, "下一页", "hold:next", KEY);
            }
        }
    }
}

#[test]
fn activation_from_a_button_preserves_the_stick_and_rejects_conflicts() {
    let p=Profile::parse(r#""controller_mappings" {
        "group" { "id" "0" "mode" "switches" "inputs" {} }
        "group" { "id" "1" "mode" "joystick_move" }
        "preset" { "id" "0" "group_source_bindings" { "0" "switch active" "1" "right_joystick active" } }
    }"#.into()).unwrap();
    let source = "right_joystick";
    let key = "右肩键";
    for kind in ["0", "1", "2"] {
        let q = bind(&p, 0, source, key, "new", kind).unwrap();
        assert!(current(&q, 0, source, key).unwrap().is_some());
        assert!(bind(&q, 0, source, "左肩键", "remove", "").is_err());
        let mut panel = Picker {
            area: Some(1),
            ..Default::default()
        };
        panel.load(&q).unwrap();
        let id = panel.items[0].0.clone();
        let r = bind(&q, 0, source, key, "fire", "2").unwrap();
        let t = bind(&r, 0, source, key, "remove", "").unwrap();
        assert_eq!(t.quick_mode(0, source).as_deref(), Some("joystick_move"));
        let u = bind(&t, 0, source, key, "use", &id).unwrap();
        assert_eq!(u.mode_shift(0, source).unwrap().0, key);
    }
}

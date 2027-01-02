//! A shortcut into the same shifted input used by the structured editor.
//! In particular, never match the regular row with the same physical name.
use super::*;

pub(super) struct Alternate {
    pub(super) source: String,
    pub(super) part: usize,
    pub(super) press: usize,
    populated: [bool; 6],
    title: String,
}

fn key_at(source: &str, mode: &str, part: usize) -> Option<&'static str> {
    let key = match part {
        0 => "click",
        5 if source.ends_with("_trigger") => "edge",
        1..=4 => match mode {
            "four_buttons" | "buttons" => {
                ["button_y", "button_a", "button_x", "button_b"][part - 1]
            }
            "dpad" | "2dscroll" => ["dpad_north", "dpad_south", "dpad_west", "dpad_east"][part - 1],
            _ => return None,
        },
        _ => return None,
    };
    layout::inputs(source, mode).contains(&key).then_some(key)
}

fn press_index(name: &str) -> Option<usize> {
    let key = if name.eq_ignore_ascii_case("hold_press") {
        "Long_Press"
    } else if name.eq_ignore_ascii_case("release_press") {
        "release"
    } else {
        name
    };
    layout::ACTS[..6]
        .iter()
        .position(|(k, _)| key.eq_ignore_ascii_case(k))
}

// A position can own a timed sequence or several commands of the same type.
// Offer that exact input's full list in ambiguous cases instead of silently
// changing its first binding. Keep layers and mode-shift links protected.
fn target(input: &Node, group: Option<&Entry>, press: usize) -> Option<(Fire, [bool; 6])> {
    let mut populated = [false; 6];
    let mut fire = None;
    if let Some(g) = group {
        if g.value.is_some()
            || g.get("bindings").is_some()
            || g.get("binding").is_some()
            || g.all("activators").count() > 1
        {
            return None;
        }
        if let Some(acts) = g.get("activators") {
            if acts.value.is_some() {
                return None;
            }
            for (path, act) in row_paths(&input.child("activators"), acts) {
                let Some(index) = press_index(&act.name) else {
                    continue;
                };
                populated[index] = true;
                if index != press {
                    continue;
                }
                if fire.is_some() || act.value.is_some() || act.all("bindings").count() > 1 {
                    return None;
                }
                fire = Some(Fire::Extra(path.clone()));
                if let Some(list) = act.get("bindings") {
                    if list.value.is_some() || list.all("binding").count() > 1 {
                        return None;
                    }
                    if let Some(b) = list.get("binding") {
                        if bindings::locked(b.value.as_deref()?) {
                            return None;
                        }
                        fire = Some(Fire::Replace(path.child("bindings").child("binding")));
                    }
                }
            }
        }
    }
    Some((
        fire.unwrap_or_else(|| Fire::New(input.clone(), layout::ACTS[press].0.into())),
        populated,
    ))
}

impl Layout {
    pub(in crate::desktop) fn selected_shift(&self) -> Option<(&str, usize)> {
        self.alternate.as_ref().map(|a| (a.source.as_str(), a.part))
    }
    pub(in crate::desktop) fn shift_press(&self) -> Option<(usize, usize)> {
        self.alternate.as_ref().map(|a| (a.part, a.press))
    }

    pub(in crate::desktop) fn shift_source(&self) -> Option<&str> {
        self.active.strip_prefix("shift:")
    }

    pub(in crate::desktop) fn shift_title(&self) -> Option<&str> {
        self.alternate.as_ref().map(|a| a.title.as_str())
    }
    pub(in crate::desktop) fn shift_tabs(&self, f: &mut Frame, x: i32) {
        let Some(a) = self.alternate.as_ref() else {
            return;
        };
        if a.source.ends_with("_trigger") {
            for (j, (label, part)) in [("软拉", 5), ("全拉", 0)].into_iter().enumerate() {
                f.btn(
                    x + 218 + j as i32 * 74,
                    106,
                    70,
                    29,
                    label,
                    format!("shiftpull:{part}"),
                    if a.part == part { BLUE } else { KEY },
                )
                .font = 12;
            }
        }
        for (i, (_, name)) in layout::ACTS[..6].iter().enumerate() {
            let (bx, by) = (x + (i % 3) as i32 * 136, 142 + (i / 3) as i32 * 27);
            let action = format!("shiftpress:{i}");
            let t = f.btn(
                bx,
                by,
                132,
                25,
                name,
                &action,
                if a.press == i { BLUE } else { ROW },
            );
            t.font = 12;
            t.help_key = format!("trig:{i}").into();
            if a.populated[i] {
                let dot = f.tile(
                    bx + 7,
                    by + 10,
                    5,
                    5,
                    if a.press == i { WHITE } else { CYAN },
                );
                dot.radius = 3;
                dot.action = action.into();
                dot.help_key = format!("trig:{i}").into();
            }
        }
    }
    pub(in crate::desktop) fn menu_picker(&self) -> bool {
        self.side_page() && self.alternate.is_some()
    }

    pub(super) fn menu_key(&mut self, u: &Studio, p: &Profile, part: usize, press: usize) -> Result<bool> {
        let Some(Op::To(Page::Input(n))) = self.list.rows.get(part)
            .and_then(|row| row.controls.first()).map(|b| &b.op) else {
            return Err("请选择菜单项".into());
        };
        let tree = crate::vdf::read(&p.text)?;
        let pre = layout::preset(&tree, p, self.set)?;
        let Some((fire, populated)) = target(n, n.get(&tree, pre), press) else {
            self.visit(u, p, Page::Input(n.clone()))?;
            return Ok(false);
        };
        let raw = fire.original(&tree, pre).unwrap_or("");
        self.pick_text = raw.to_owned();
        self.pick_label = raw.split(',').nth(1).unwrap_or("").trim().to_owned();
        self.pick = Some(fire);
        self.alternate = Some(Alternate {
            source: "menu".into(), part, press, populated,
            title: format!("{} · {}", self.list.rows[part].title, bindings::trigger_label(layout::ACTS[press].0)),
        });
        Ok(true)
    }

    fn resolve_shift_key(
        &mut self,
        u: &Studio,
        p: &Profile,
        part: usize,
        press: usize,
    ) -> Result<bool> {
        let Some(source) = self.active.strip_prefix("shift:") else {
            return Ok(false);
        };
        if press >= 6 {
            return Ok(false);
        }
        let zone = Zone::Source(source.into(), true);
        let tree = crate::vdf::read(&p.text)?;
        let pre = layout::preset(&tree, p, self.set)?;
        let group = zone.find(&tree, pre)?.ok_or("请先选择切换按键")?;
        let mode = group.text("mode");
        let Some(key) = key_at(source, mode, part) else {
            return Ok(false);
        };
        if menus::resolve(&tree, group).is_some() || group.all("inputs").count() > 1 {
            return Ok(false);
        }
        let inputs = zone.node().child("inputs");
        let mut actual = group
            .get("inputs")
            .into_iter()
            .flat_map(|g| row_paths(&inputs, g))
            .filter(|(_, item)| {
                item.name.eq_ignore_ascii_case(key)
                    || (crate::profile::source(source, &item.name)
                        == crate::profile::source(source, key)
                        && crate::profile::active_key(
                            source,
                            mode,
                            &item.name.to_ascii_lowercase(),
                        ))
            });
        let first = actual.next();
        if actual.next().is_some() {
            return Ok(false);
        }
        let n = first
            .as_ref()
            .map_or_else(|| inputs.child(key), |(n, _)| n.clone());
        let Some((fire, populated)) = target(&n, first.map(|(_, e)| e), press) else {
            self.visit(u, p, Page::Input(n))?;
            return Ok(false);
        };
        let badge = p.sets[self.set]
            .shifts
            .iter()
            .find(|s| s.source == source)
            .map(|s| shift_view::badge(input_mode(u), s))
            .ok_or("请先选择切换按键")?;
        let pad = input_mode(u);
        let label = match source {
            "left_trigger" => glyph(pad, 15).to_owned(),
            "right_trigger" => glyph(pad, 16).to_owned(),
            "button_diamond" if (1..=4).contains(&part) => {
                glyph(pad, [3, 0, 2, 1][part - 1]).into()
            }
            "joystick" | "right_joystick" | "gyro" | "left_gyro" | "left_trackpad"
            | "right_trackpad" | "center_trackpad" => {
                let detail = if (1..=4).contains(&part) {
                    glyph(pad, 10 + part).to_owned()
                } else {
                    pages::input_label(u, source, key)
                };
                format!("{} · {}", name_of(source), detail)
            }
            _ => pages::input_label(u, source, key),
        };
        self.pick_text = fire.original(&tree, pre).unwrap_or("").to_owned();
        let raw = self.pick_text.split(',').next().unwrap_or("").trim();
        // Show the same player-facing names as the overview. Preserve a
        // known game action name instead of showing its raw command.
        let out = mapping_keys::macro_caption(u, raw)
            .map(|s| tr(&s))
            .or_else(|| {
                let mut titles = std::collections::HashMap::new();
                if let Some(id) = crate::profile::preset_id(raw)
                    && let Some(set) = p.sets.iter().find(|s| s.id.parse::<u32>() == Ok(id))
                {
                    titles.insert(id, crate::i18n::set_title(&set.title));
                }
                overview::command(&self.pick_text, &titles)
            })
            .unwrap_or_else(|| tr("未绑定"));
        self.pick = Some(fire);
        self.pick_label = self.pick_text.split(',').nth(1).unwrap_or("").trim().to_owned();
        self.alternate = Some(Alternate {
            source: source.to_owned(),
            part,
            press,
            populated,
            title: format!("{badge} + {label}  →  {out}"),
        });
        Ok(true)
    }
}

impl Desk {
    pub(super) fn refresh_shift_binding(&mut self, u: &Studio, state: &State) -> Result<()> {
        let editor = self.layout.as_ref().ok_or("目标已变化，请重新选择")?;
        let a = editor.alternate.as_ref().ok_or("未找到指令")?;
        let (filter, page) = (self.filter.clone(), self.command_page);
        self.focus_shift_key(u, state, a.part, a.press)?;
        if self.key_mode == 4 {
            self.filter = filter;
            self.command_page = page;
        }
        Ok(())
    }

    pub(in crate::desktop) fn focus_shift_key(
        &mut self,
        u: &Studio,
        state: &State,
        part: usize,
        press: usize,
    ) -> Result<()> {
        let e = self.layout.as_mut().ok_or("目标已变化，请重新选择")?;
        let fresh = e.alternate.is_none();
        let resolved = if e.menu_picker() {
            let p = &state.borrow().profile;
            e.rebuild(u, p)?;
            e.menu_key(u, p, part, press)?
        } else {
            e.resolve_shift_key(u, &state.borrow().profile, part, press)?
        };
        if resolved {
            if fresh {
                self.sub = 1;
            }
            self.popup = "picker".into();
            self.key_mode = 4;
        } else {
            // Ambiguous bindings stay on their input page. A non-key region
            // opens the alternate parameters without selecting a normal row.
            if matches!(e.page, Page::Source(_)) {
                let source = e.active.strip_prefix("shift:").ok_or("目标已变化，请重新选择")?.to_owned();
                return self.open_layout(u, state, &format!("settings:shift:{source}"));
            }
            self.popup = "layoutedit".into();
            self.key_mode = 0;
            e.alternate = None;
        }
        self.filter.clear();
        self.command_page = 0;
        self.listen = false;
        u.set_entry(e.pick_label.as_str().into());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_press_and_shifted_sectors_have_distinct_destinations() {
        for (mode, keys) in [
            (
                "four_buttons",
                ["button_y", "button_a", "button_x", "button_b"],
            ),
            (
                "dpad",
                ["dpad_north", "dpad_south", "dpad_west", "dpad_east"],
            ),
        ] {
            for src in [
                "button_diamond",
                "dpad",
                "joystick",
                "right_joystick",
                "left_trackpad",
                "right_trackpad",
            ] {
                for (index, key) in keys.iter().enumerate() {
                    assert_eq!(key_at(src, mode, index + 1), Some(*key));
                }
            }
        }
        for src in ["left_trigger", "right_trigger"] {
            assert_eq!(key_at(src, "trigger", 0), Some("click"));
            assert_eq!(key_at(src, "trigger", 5), Some("edge"));
            assert!(key_at(src, "trigger", 1).is_none());
        }
        assert_eq!(key_at("joystick", "dpad", 0), Some("click"));
        assert!(key_at("joystick", "joystick_mouse", 1).is_none());
        assert!(key_at("button_diamond", "four_buttons", 0).is_none());
    }

    #[test]
    fn alternate_press_preserves_existing_names_timing_and_unrelated_actions() {
        let tree=crate::vdf::read(r#"controller_mappings { activators {
            Full_Press { bindings { binding "key_press Q, first, icon.png, keep" } settings { toggle 1 } }
            Hold_Press { bindings { binding "key_press N, second, , " } settings { fire_start_delay 15 } }
            release_press { bindings { binding "key_press H, , " } }
            Start_Press { settings { cycle 1 } }
        } }"#).unwrap();
        let input = Zone::Source("button_diamond".into(), true)
            .node()
            .child("inputs")
            .child("button_a");
        let (normal, tabs) = target(&input, Some(&tree), 0).unwrap();
        assert_eq!(tabs, [true, false, true, true, true, false]);
        let acts = input.child("activators");
        assert_eq!(
            normal,
            Fire::Replace(acts.child("Full_Press").child("bindings").child("binding"))
        );
        for (slot, key) in [(2, "Hold_Press"), (4, "release_press")] {
            assert_eq!(
                target(&input, Some(&tree), slot).unwrap().0,
                Fire::Replace(acts.child(key).child("bindings").child("binding"))
            );
        }
        assert_eq!(
            target(&input, Some(&tree), 1).unwrap().0,
            Fire::New(input.clone(), "Double_Press".into())
        );
        assert_eq!(
            target(&input, Some(&tree), 3).unwrap().0,
            Fire::Extra(acts.child("Start_Press"))
        );
    }

    #[test]
    fn a_shortcut_never_overwrites_ambiguous_or_protected_commands() {
        let input = Zone::Source("joystick".into(), true)
            .node()
            .child("inputs")
            .child("click");
        for text in [
            r#"Full_Press { bindings { binding "key_press Q" binding "key_press T" } }"#,
            r#"Full_Press { bindings { binding "key_press Q" } } full_press { bindings { binding "key_press T" } }"#,
            r#"Full_Press { bindings { binding "mode_shift dpad 20, ," } }"#,
            r#"Full_Press { bindings { binding "controller_action add_layer 3, ," } }"#,
            r#"Full_Press { bindings {} bindings {} }"#,
        ] {
            let tree = crate::vdf::read(&format!(
                "controller_mappings {{ activators {{ {text} }} }}"
            ))
            .unwrap();
            assert!(target(&input, Some(&tree), 0).is_none(), "{text}");
            assert!(matches!(
                target(&input, Some(&tree), 2),
                Some((Fire::New(..), _))
            ));
        }
    }
}

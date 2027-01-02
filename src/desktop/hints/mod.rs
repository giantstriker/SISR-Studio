//! One cancellable dwell timer per window. Resolve help only after the
//! pointer settles. No lookup, disk access or VDF parsing on a paint tick.
use super::*;
use crate::{i18n::tr, ui::HelpCard};
use slint::{Timer, TimerMode};
use std::{cell::RefCell, rc::Rc, time::Duration};
mod actions;
mod fields;

const DWELL: Duration = Duration::from_millis(700);

pub(super) fn wire(u: &Studio, desk: &Rc<RefCell<Desk>>) {
    let weak = u.as_weak();
    let owner = Rc::downgrade(desk);
    let timer = Timer::default();
    u.on_hover_help(move |slot| {
        timer.stop();
        let Some(u) = weak.upgrade() else { return };
        u.set_help_slot(-1);
        if slot < 0 || u.get_busy() || u.get_pointer_owner() != 0 {
            return;
        }
        let Some(item) = u.get_tiles().row_data(slot as usize) else {
            return;
        };
        let id = action(&item);
        if plain(id) {
            return;
        }
        let weak = weak.clone();
        let owner = owner.clone();
        timer.start(TimerMode::SingleShot, DWELL, move || {
            let (Some(u), Some(d)) = (weak.upgrade(), owner.upgrade()) else {
                return;
            };
            if u.get_hover_slot() != slot
                || u.get_busy()
                || u.get_pointer_owner() != 0
                || !u.get_startup_check().is_empty()
                || !u.window().is_visible()
            {
                return;
            }
            let Some(now) = u.get_tiles().row_data(slot as usize) else {
                return;
            };
            if action(&now) != action(&item)
                || now.label != item.label
                || (now.x, now.y, now.w, now.h) != (item.x, item.y, item.w, item.h)
            {
                return;
            }
            let Ok(d) = d.try_borrow() else { return };
            if let Some(card) = explain(&d, &u, &now) {
                u.set_help_card(card);
                u.set_help_slot(slot);
            }
        });
    });
}
fn action(t: &Tile) -> &str {
    if t.help_key.is_empty() {
        t.action.as_str()
    } else {
        t.help_key.as_str()
    }
}
fn plain(id: &str) -> bool {
    matches!(
        id.split(':').next().unwrap_or(""),
        "" | "title"
            | "block"
            | "dismiss"
            | "closequick"
            | "pad"
            | "key"
            | "source"
            | "bind"
            | "qbind"
            | "keys"
            | "hot"
            | "picktab"
            | "qinput"
            | "gyrodir"
            | "qpad"
            | "qcenter"
    )
}

pub(super) fn card(title: &str, what: &str, scope: &str, duration: &str) -> HelpCard {
    HelpCard {
        title: tr(title).into(),
        what: tr(what).into(),
        scope: tr(scope).into(),
        duration: tr(duration).into(),
    }
}

fn explain(d: &Desk, u: &Studio, t: &Tile) -> Option<HelpCard> {
    let id = action(t);
    let (op, value) = id.split_once(':').unwrap_or((id, ""));
    let part = value.split(':').next().unwrap_or("");
    match op {
        "le" => actions::explain(id)
            .or_else(|| {
                id.rsplit_once(':')
                    .and_then(|(prefix, _)| actions::explain(prefix))
            })
            .or_else(|| d.layout.as_ref().or(d.menu_panel.as_ref())?.explain(value)),
        "option_to" => field(&d.option).or_else(|| actions::explain("option")),
        "mslide" | "slide" | "mvalue" | "mlist" | "mselect" | "mnumber" | "field" | "flag"
        | "numeric" => field(part),
        "timing" | "rawtime" => field(part).or_else(|| actions::explain(op)),
        "laneflag" => {
            let mut card = field(value.split(':').nth(1)?)?;
            card.scope = tr("只改变当前序列，其他行各自设置。").into();
            Some(card)
        }
        "apply" if document::copy_only(u) => actions::explain("copylayout"),
        "shift" if part == "choose" => {
            let index = value.split_once(':')?.1.parse().ok()?;
            let Some(mode) = d.shifts.behavior(index) else {
                return actions::explain("shift:choose");
            };
            let mut card = behavior(mode)?;
            card.duration = tr("按住激活键时换用第二种映射，松开恢复。").into();
            Some(card)
        }
        "qvalue" => {
            let source = super::behavior::source(&u.get_input_name())?;
            let mode = crate::advanced::quick_modes(source)
                .get(part.parse::<usize>().ok()?)?
                .0;
            behavior(mode)
        }
        "special" if d.sub == 4 && part == "7" => actions::explain("le:remove"),
        _ => actions::explain(id)
            .or_else(|| {
                id.rsplit_once(':')
                    .and_then(|(prefix, _)| actions::explain(prefix))
            })
            .or_else(|| actions::explain(op)),
    }
}
pub(super) fn action_help(key: &str) -> Option<HelpCard> {
    actions::explain(key)
}
pub(super) fn field(key: &str) -> Option<HelpCard> {
    fields::explain(key)
}
pub(super) fn behavior(key: &str) -> Option<HelpCard> {
    actions::explain(&format!("beh:{key}")).or_else(|| actions::explain("qbehavior"))
}
pub(super) fn binding(cmd: &str) -> Option<HelpCard> {
    if let Some(i) = picker::system_view().position(|(_, label)| cmd.eq_ignore_ascii_case(label)) {
        return actions::explain(&format!("syscmd:{i}"));
    }
    if cmd.starts_with("controller_action CHANGE_PRESET ") {
        return actions::explain("commandset");
    }
    actions::explain("le:binding")
}

impl Desk {
    // Record only public control names from the portable smoke fixtures.
    // Ordinary bindings are intentionally excluded from teaching cards.
    pub(crate) fn check_hints(&self, u: &Studio, file: &str) -> Vec<(String, String, bool)> {
        u.get_tiles()
            .iter()
            .filter_map(|t| {
                let id = action(&t);
                if plain(id) {
                    return None;
                }
                let resolved = explain(self, u, &t);
                if let Some(c) = &resolved {
                    assert!(
                        !c.title.is_empty()
                            && !c.what.is_empty()
                            && !c.scope.is_empty()
                            && !c.duration.is_empty(),
                        "incomplete hint for {id} in {file}"
                    );
                }
                Some((id.to_owned(), t.label.to_string(), resolved.is_some()))
            })
            .collect()
    }
}

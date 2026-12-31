//! Keyboard navigation over the same visible actions used by pointer input.
//! Only scan on Tab. Discard stale focus when tiles move or a dialog opens.
use super::*;

fn boundary(t: &Tile, w: i32, h: i32) -> bool {
    (t.w >= w * 3 / 4
        && t.h >= h / 2
        && matches!(t.action.as_str(), "dismiss" | "block" | "mlist:"))
        || t.kind == 19
}

fn eligible(t: &Tile, w: i32, h: i32) -> bool {
    if t.crop_top > 0 || t.crop_bottom > 0 || t.x < 0 || t.y < 0 || t.x + t.w > w + 1 || t.y + t.h > h + 1 || t.h < 12 || t.w < 12 {
        return false;
    }
    // A shifted stick has no press action. Its settings badge remains tabbable.
    !(t.kind == 9 && t.shift_copy)
        && !matches!(t.kind, 2 | 4 | 14 | 15 | 19)
        && !matches!(
            t.action.as_str(),
            "" | "block" | "title" | "livepane" | "snappane" | "mlist:"
        )
        && !((t.h > 60 || t.w > 300) && matches!(t.action.as_str(), "dismiss" | "closequick"))
}

fn next<'a>(
    tiles: impl Iterator<Item = (usize, Tile)> + 'a,
    w: i32,
    h: i32,
    current: i32,
    reverse: bool,
) -> i32 {
    let mut list = Vec::new();
    let mut ids = std::collections::HashSet::new();
    for (index, t) in tiles {
        if boundary(&t, w, h) {
            // An idle transparent menu shield is also used as a stable
            // rendering slot. Nothing behind an actual modal is tabbable.
            if t.kind != 19 {
                list.clear();
                ids.clear();
            }
            continue;
        }
        if eligible(&t, w, h) && ids.insert(t.action.to_string()) {
            list.push((index as i32, t.y, t.x));
        }
    }
    // Natural reading order makes the top bar accessible first.
    list.sort_by_key(|&(_, y, x)| (y / 12, x, y));
    if reverse {
        list.reverse();
    }
    if list.is_empty() {
        return -1;
    }
    let pos = list
        .iter()
        .position(|t| t.0 == current)
        .map_or(0, |i| (i + 1) % list.len());
    list[pos].0
}

pub(super) fn wire(w: &Studio) {
    let weak = w.as_weak();
    w.on_step_focus(move |direction| {
        let Some(u) = weak.upgrade() else { return };
        if u.get_busy() || u.get_pointer_owner() != 0 {
            return;
        }
        let model = u.get_tiles();
        let len = model.row_count();
        let width = u.get_frame_w();
        let height = u.get_frame_h();
        let start = if u.get_modal() || u.get_panel_prompt() != 0 || u.get_timeline() {
            (0..len)
                .rev()
                .find(|&n| {
                    model.row_data(n).is_some_and(|t| {
                        (t.kind != 19 || u.get_modal()) && boundary(&t, width, height)
                    })
                })
                .map_or(0, |i| i + 1)
        } else {
            0
        };
        let index = next(
            model.iter().enumerate().skip(start),
            width,
            height,
            u.get_focus_slot(),
            direction < 0,
        );
        u.set_focus_slot(index);
    });
}

pub(super) fn validate(u: &Studio, f: &Frame) {
    let hover = u.get_hover_slot();
    if hover >= 0 {
        let i = hover as usize;
        if !f.v.get(i).is_some_and(|t| {
            u.get_tiles().row_data(i).is_some_and(|old| {
                (old.x, old.y, old.w, old.h, &old.action, &old.label, &old.help_key) == (t.x, t.y, t.w, t.h, &t.action, &t.label, &t.help_key)
            })
        }) || ((u.get_modal() || u.get_panel_prompt() != 0 || u.get_timeline())
            && f.v
                .iter()
                .skip(i + 1)
                .any(|t| (t.kind != 19 || u.get_modal()) && boundary(t, f.w, f.h)))
        {
            u.set_hover_slot(-1);
        }
    }
    let slot = u.get_focus_slot();
    if slot < 0 {
        return;
    }
    let i = slot as usize;
    if !f.v.get(i).is_some_and(|t| {
        eligible(t, f.w, f.h)
            && u.get_tiles()
                .row_data(i)
                .is_some_and(|old| (old.x, old.y, &old.action) == (t.x, t.y, &t.action))
    }) || ((u.get_modal() || u.get_panel_prompt() != 0 || u.get_timeline())
        && f.v
            .iter()
            .skip(i + 1)
            .any(|t| (t.kind != 19 || u.get_modal()) && boundary(t, f.w, f.h)))
    {
        u.set_focus_slot(-1);
    }
}

#[test]
fn tab_respects_modal_scope_and_wraps_both_ways() {
    let mut f = Frame {
        w: 1120,
        h: 720,
        ..Default::default()
    };
    f.btn(200, 55, 130, 30, "应用到 Steam", "apply", BLUE);
    f.dialog(300, 200, "确认");
    f.btn(475, 385, 85, 32, "取消", "dismiss", KEY);
    f.btn(575, 385, 85, 32, "确定", "ok", BLUE);
    let step = |i, rev| next(f.v.iter().cloned().enumerate(), f.w, f.h, i, rev);
    let first = step(-1, false);
    assert_eq!(f.v[first as usize].action, "dismiss");
    let second = step(first, false);
    assert_eq!(f.v[second as usize].action, "ok");
    assert_eq!(step(first, true), second);
    assert_eq!(step(second, false), first);
}

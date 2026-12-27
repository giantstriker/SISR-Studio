//! Drag previews use immutable press-time geometry, never the reflowing rectangles.
use super::*;
use crate::ui::MacroPiece;
use slint::VecModel;

type Cell = (usize, usize);
type Slot = (usize, Vec<usize>);

#[derive(Clone, Copy)]
struct Bounds {
    left: i32,
    width: i32,
}
impl Bounds {
    fn right(self) -> i32 {
        self.left + self.width
    }
}

struct Chip {
    bounds: Bounds,
    label: SharedString,
}

pub(super) struct Drag {
    from: Cell,
    tiles: ModelRc<Tile>,
    grip: i32,
    edges: Vec<Option<(i32, i32)>>,
    rows: Vec<Vec<Chip>>,
    page: usize,
    scroll: i32,
    width: i32,
    last: Option<Slot>,
    visible: Vec<Cell>,
    model: Rc<VecModel<MacroPiece>>,
}

impl Drag {
    pub(super) fn start(u: &Studio, t: &timeline::Timeline, tile: &Tile, x: i32) -> Option<Self> {
        let from = (tile.lane as usize, tile.seq as usize);
        let rows: Vec<Vec<Chip>> = t
            .view()
            .into_iter()
            .map(|(_, items)| {
                let mut left = 0;
                items
                    .into_iter()
                    .map(|(label, _)| {
                        let bounds = Bounds {
                            left,
                            width: block_width(&label),
                        };
                        left = bounds.right() + GAP;
                        Chip {
                            bounds,
                            label: label.into(),
                        }
                    })
                    .collect()
            })
            .collect();
        rows.get(from.0)?.get(from.1)?;
        let group = t.selected(from.0, from.1);
        // A marquee may cover different columns on rows of unequal widths.
        // Measure every selected row from its own original edges.
        let edges = rows
            .iter()
            .enumerate()
            .map(|(r, lane)| {
                let mut chosen = lane
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| (r, *i) == from || (group && t.selected(r, *i)));
                let first = chosen.next()?.1.bounds;
                let last = chosen.next_back().map_or(first, |(_, c)| c.bounds);
                Some((first.left, last.right()))
            })
            .collect();
        Some(Self {
            from,
            tiles: u.get_tiles(),
            grip: x,
            edges,
            rows,
            page: from.0 / 4 * 4,
            scroll: u.get_macro_pos(),
            width: u.get_macro_width(),
            last: None,
            visible: Vec::new(),
            model: Rc::new(VecModel::default()),
        })
    }

    // The leading edge must pass the next stationary chip's midpoint. This
    // is independent of which pixel was grabbed, including a clipped chip.
    fn target(&self, x: i32, y: i32) -> Option<Slot> {
        if !(0..self.width).contains(&x) || !(0..TRACK_HEIGHT).contains(&y) {
            return None;
        }
        let to = self.page + (y / ROW_HEIGHT) as usize;
        let dx = x - self.grip;
        let previous = self.last.as_ref().filter(|(lane, _)| *lane == to);
        let slots = self
            .rows
            .iter()
            .enumerate()
            .map(|(r, row)| {
                let probe = if to == self.from.0 {
                    let Some((left, right)) = self.edges[r] else {
                        return 0;
                    };
                    if dx < 0 { left + dx } else { right + dx }
                } else {
                    x + self.scroll
                };
                let midpoint = |c: &Chip| c.bounds.left + c.bounds.width / 2;
                let slot = row.partition_point(|c| midpoint(c) <= probe);
                // Resist a couple of pixels of hand jitter at a slot boundary.
                if let Some((_, old)) = previous {
                    let last = old[r];
                    if slot.abs_diff(last) == 1
                        && (probe - midpoint(&row[slot.min(last)])).abs() <= 2
                    {
                        return last;
                    }
                }
                slot
            })
            .collect();
        Some((to, slots))
    }

    pub(super) fn commit(
        &self,
        u: &Studio,
        t: &mut timeline::Timeline,
        x: i32,
        y: i32,
    ) -> Result<bool, String> {
        if self.tiles != u.get_tiles() {
            return Ok(false);
        }
        let Some((to, slots)) = self.target(x, y) else {
            return Ok(false);
        };
        t.drop_at(self.from, to, &slots)?;
        Ok(true)
    }

    fn hide(&mut self, u: &Studio, reason: String) {
        self.visible.clear();
        self.model.set_vec(Vec::new());
        u.set_macro_rejection(reason.into());
        u.set_macro_target(-1);
    }

    fn update(&mut self, u: &Studio, t: &timeline::Timeline, x: i32, y: i32) {
        let target = self.target(x, y);
        if self.last == target {
            return;
        }
        self.last = target;
        let Some((to, slots)) = &self.last else {
            return self.hide(u, String::new());
        };
        let plan = match t.plan_drop(self.from, *to, slots) {
            Ok(plan) => plan,
            Err(err) => return self.hide(u, err),
        };
        let chip = |(r, i): Cell| &self.rows[r][i];
        let longest = plan
            .order
            .iter()
            .map(|row| {
                row.iter()
                    .map(|&id| chip(id).bounds.width + GAP)
                    .sum::<i32>()
            })
            .max()
            .unwrap_or_default();
        // Match the post-drop scrollbar clamp when the longest row shrinks.
        let scroll = self.scroll.min((longest - self.width).max(0));
        let mut displayed = Vec::new();
        for (lane, row) in plan.order.iter().enumerate().skip(self.page).take(4) {
            let mut left = -scroll;
            let mut previous_moving = false;
            for (index, &id) in row.iter().enumerate() {
                if left >= self.width {
                    break;
                }
                let c = chip(id);
                let w = c.bounds.width;
                let moving = plan.moved.contains(&(lane, index));
                if left + w > 0 {
                    let chosen = t.selected(id.0, id.1);
                    let item = MacroPiece {
                        x: left,
                        y: BLOCK_TOP + (lane - self.page) as i32 * ROW_HEIGHT,
                        w,
                        label: c.label.clone(),
                        clock: c.label.ends_with("ms"),
                        bg: col(if chosen {
                            SELECTED
                        } else {
                            block_color(&c.label)
                        }),
                        ink: col(if chosen || moving { WHITE } else { INK }),
                        edge: col(if moving || chosen { ACTIVE_EDGE } else { 0 }),
                        moving,
                        lead: moving && !previous_moving,
                    };
                    displayed.push((id, item));
                }
                left += w + GAP;
                previous_moving = moving;
            }
        }
        // Keep the same Slint element for each neighbour across a swap; the
        // carried cells paint last and do not interpolate through other rows.
        displayed.sort_unstable_by_key(|(cell, item)| (item.moving, *cell));
        let (ids, pieces): (Vec<_>, Vec<_>) = displayed.into_iter().unzip();
        if self.visible == ids {
            for (i, item) in pieces.into_iter().enumerate() {
                if self.model.row_data(i).as_ref() != Some(&item) {
                    self.model.set_row_data(i, item);
                }
            }
        } else {
            self.visible = ids;
            self.model.set_vec(pieces);
        }
        u.set_macro_rejection("".into());
        u.set_macro_target((*to - self.page) as i32);
    }
}

pub(super) fn wire(
    w: &Studio,
    timeline: Rc<RefCell<timeline::Timeline>>,
) -> Rc<RefCell<Option<Drag>>> {
    let session = Rc::new(RefCell::new(None::<Drag>));
    let active = session.clone();
    let weak = w.as_weak();
    w.on_macro_motion(move |sx, sy, x, y| {
        let Some(u) = weak.upgrade() else { return };
        if !u.get_timeline() || u.get_modal() || u.get_pointer_owner() != 1 {
            return;
        }
        let Ok(t) = timeline.try_borrow() else { return };
        let mut state = active.borrow_mut();
        if state.is_none() {
            let Some(tile) = hit(&u, sx, sy) else { return };
            let Some(drag) = Drag::start(&u, &t, &tile, sx) else {
                return;
            };
            u.set_macro_pieces(drag.model.clone().into());
            *state = Some(drag);
        }
        if let Some(drag) = state.as_mut() {
            if drag.tiles != u.get_tiles() {
                drop(state);
                u.invoke_cancel_interaction();
                return;
            }
            drag.update(&u, &t, x, y);
        }
    });
    let weak = w.as_weak();
    let stop = session.clone();
    w.on_macro_stop(move || {
        stop.borrow_mut().take();
        if let Some(u) = weak.upgrade() {
            u.set_macro_pieces(ModelRc::default());
            u.set_macro_target(-1);
            u.set_macro_rejection("".into());
        }
    });
    session
}

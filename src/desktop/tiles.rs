//! The host and in-game view share one Slint repeater. Preserve delegates
//! across repaints, including the entire unchanged prefix below a pop-up.
use super::Tile;
use slint::{Model, ModelNotify, ModelTracker};
use std::cell::RefCell;

#[derive(Default)]
pub(super) struct Tiles {
    rows: RefCell<Vec<Tile>>,
    notify: ModelNotify,
}

impl Model for Tiles {
    type Data = Tile;
    fn row_count(&self) -> usize {
        self.rows.borrow().len()
    }
    fn row_data(&self, row: usize) -> Option<Tile> {
        self.rows.borrow().get(row).cloned()
    }
    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}

impl Tiles {
    pub(super) fn patch(&self, start: usize, next: &mut [Tile]) {
        for (i, tile) in next.iter_mut().enumerate() {
            let row = start + i;
            {
                let mut rows = self.rows.borrow_mut();
                if rows[row] == *tile { continue; }
                std::mem::swap(&mut rows[row], tile);
            }
            self.notify.row_changed(row);
        }
    }

    pub(super) fn submit(&self, next: Vec<Tile>) -> Vec<Tile> {
        // Publish before notifying. A notification may synchronously read
        // the model, so never keep a RefCell borrow across one.
        let mut old = self.rows.replace(next);
        let before = old.len();
        let after = self.row_count();
        if before > after {
            self.notify.row_removed(after, before - after);
        } else if after > before {
            self.notify.row_added(before, after - before);
        }
        for (i, tile) in old.iter().take(after).enumerate() {
            if self.rows.borrow()[i] != *tile {
                self.notify.row_changed(i);
            }
        }
        old.clear();
        // Don't retain a rare oversized frame after leaving a large editor.
        if old.capacity() > 4096 {
            Vec::new()
        } else {
            old
        }
    }
}

#[test]
fn tile_edits_append_remove_and_replace_without_reordering() {
    let model = Tiles::default();
    let tile = |x| Tile {
        x,
        ..Default::default()
    };
    for row in [
        vec![],
        vec![0, 1, 2],
        vec![0, 3, 2, 4],
        vec![5, 3],
        vec![5, 3],
        vec![],
    ] {
        let next = row.iter().copied().map(tile).collect();
        assert!(model.submit(next).is_empty());
        assert_eq!(model.iter().map(|t| t.x).collect::<Vec<_>>(), row);
        assert!(model.row_data(row.len()).is_none());
    }
}

#[test]
fn travel_patch_keeps_adjacent_controls_in_place() {
    let model = Tiles::default();
    let tile = |x| Tile { x, ..Default::default() };
    model.submit(vec![tile(1), tile(2), tile(3), tile(4)]);
    model.patch(1, &mut [tile(20), tile(3)]);
    assert_eq!(model.iter().map(|t| t.x).collect::<Vec<_>>(), [1, 20, 3, 4]);
}

//! Edit whole gestures against a draft. Commit only once every lane validates.
use super::{Event, Timeline};
use std::collections::{BTreeSet, HashMap};
type Cell = (usize, usize);
type Group = BTreeSet<Cell>;

#[derive(Clone)]
pub(super) struct Clipboard {
    rows: Vec<Vec<Event>>,
    steps: Vec<super::Step>,
}
impl Timeline {
    pub fn can_paste(&self) -> bool {
        self.clipboard.is_some()
    }
    pub(super) fn copy_blocks(&mut self) -> Result<(), String> {
        let cells = if self.selection.is_empty() {
            let i = self.at.ok_or("请先选择按键、延迟或框选区域")?;
            self.paired(Group::from([(self.line, i)]))
        } else {
            self.selection.clone()
        };
        let first = cells.first().ok_or("未选择宏块")?.0;
        let mut rows = vec![vec![]; cells.last().unwrap().0 - first + 1];
        let mut ids = HashMap::new();
        let mut steps = vec![];
        for (row, col) in cells {
            let mut e = self.lanes[row][col].clone();
            if let Event::Down(i) | Event::Up(i) = &mut e {
                *i = *ids.entry(*i).or_insert_with(|| {
                    steps.push(self.steps[*i].clone());
                    steps.len() - 1
                });
            }
            rows[row - first].push(e);
        }
        self.clipboard = Some(Clipboard { rows, steps });
        Ok(())
    }
    pub(super) fn paste_blocks(&mut self) -> Result<(), String> {
        let clip = self.clipboard.as_ref().ok_or("请先复制宏块")?;
        let base = self.selection.first().map_or(self.line, |v| v.0);
        if base + clip.rows.len() > self.lanes.len().max(3) {
            return Err("目标序列不足，请选择更靠上的序列".into());
        }
        let mut draft = self.clone();
        let offset = draft.steps.len();
        draft.steps.extend(clip.steps.iter().cloned());
        let mut pasted = Group::new();
        for (r, events) in clip.rows.iter().enumerate() {
            let row = base + r;
            if row >= draft.lanes.len() {
                draft.lanes.push(vec![]);
            }
            let lane = &mut draft.lanes[row];
            let at = if !self.selection.is_empty() {
                self.selection
                    .range((row, 0)..=(row, usize::MAX))
                    .next_back()
                    .map_or(lane.len(), |v| v.1 + 1)
            } else if row == self.line {
                self.at.map_or(lane.len(), |i| match lane[i] {
                    Event::Down(k) => lane.iter().position(|e| *e == Event::Up(k)).unwrap_or(i) + 1,
                    _ => i + 1,
                })
            } else {
                lane.len()
            };
            let items = events.iter().cloned().map(|mut e| {
                if let Event::Down(i) | Event::Up(i) = &mut e {
                    *i += offset;
                }
                e
            });
            lane.splice(at..at, items);
            pasted.extend((0..events.len()).map(|j| (row, at + j)));
        }
        self.commit_group(draft, pasted)
    }

    pub fn selected(&self, row: usize, i: usize) -> bool {
        self.selection.contains(&(row, i))
    }
    pub fn selected_count(&self) -> usize {
        self.selection.len()
    }

    fn paired(&self, mut cells: Group) -> Group {
        let mut ids = BTreeSet::new();
        for &(r, i) in &cells {
            if let Some(Event::Down(id) | Event::Up(id)) = self.lanes.get(r).and_then(|l| l.get(i))
            {
                ids.insert(*id);
            }
        }
        for (r, lane) in self.lanes.iter().enumerate() {
            for (i, e) in lane.iter().enumerate() {
                if matches!(e,Event::Up(id)|Event::Down(id) if ids.contains(id)) {
                    cells.insert((r, i));
                }
            }
        }
        cells
    }

    pub fn mark(&mut self, cells: Vec<Cell>) {
        self.selection = self.paired(cells.into_iter().collect());
        self.combo = None;
        self.at = None;
        if let Some(&(r, i)) = self.selection.last() {
            self.line = r;
            self.at = Some(i);
        }
    }

    fn commit_group(&mut self, mut draft: Self, selected: Group) -> Result<(), String> {
        draft.combo = None;
        draft.times()?;
        draft.at = None;
        if let Some(&(r, i)) = selected.last() {
            draft.line = r;
            draft.at = Some(i);
        }
        draft.selection = selected;
        *self = draft;
        Ok(())
    }

    pub(super) fn batch(&mut self, op: i32, delta: i32) -> Result<(), String> {
        let mut draft = self.clone();
        let mut selected = Group::new();

        for (r, lane) in self.lanes.iter().enumerate() {
            let chosen: Vec<_> = lane
                .iter()
                .enumerate()
                .filter(|(i, _)| self.selected(r, *i))
                .collect();
            let Some(&(last, _)) = chosen.last() else {
                continue;
            };
            let out = &mut draft.lanes[r];
            match op {
                5 => {
                    for &(i, _) in chosen.iter().rev() {
                        out.remove(i);
                    }
                }
                8 => {
                    if delta == 0
                        || (delta < 0 && chosen[0].0 == 0)
                        || (delta > 0 && last + 1 == lane.len())
                    {
                        return Ok(());
                    }
                    let mut indices: Vec<_> = chosen.iter().map(|v| v.0).collect();
                    if delta > 0 {
                        indices.reverse();
                    }
                    for i in indices {
                        let dst = if delta > 0 { i + 1 } else { i - 1 };
                        out.swap(i, dst);
                        selected.insert((r, dst));
                    }
                }
                _ => return Err("不支持的批量操作".into()),
            }
        }
        self.commit_group(draft, selected)
    }

    // Destination slots refer to the original lanes, before removal.
    pub fn drop_at(&mut self, from: Cell, to: usize, slots: &[usize]) -> Result<(), String> {
        let (r, i) = from;
        if self.lanes.get(r).and_then(|l| l.get(i)).is_none()
            || to >= self.lanes.len()
            || slots.len() != self.lanes.len()
        {
            return Err("请在现有序列内放下".into());
        }
        let group = self.selection.contains(&from);
        let mut cells = if group {
            self.selection.clone()
        } else {
            Group::from([from])
        };
        if r != to {
            cells = self.paired(cells);
        }
        let mut draft = self.clone();
        let mut selected = Group::new();
        for &(row, col) in cells.iter().rev() {
            draft.lanes[row].remove(col);
        }
        for row in 0..self.lanes.len() {
            let subset: Vec<_> = cells
                .range((row, 0)..=(row, usize::MAX))
                .map(|&(_, j)| self.lanes[row][j].clone())
                .collect();
            if subset.is_empty() {
                continue;
            }
            let dest = row as isize + to as isize - r as isize;
            if dest < 0 || dest as usize >= self.lanes.len() {
                return Err("目标序列不足，请先添加序列".into());
            }
            let dest = dest as usize;
            let slot = slots[dest].min(self.lanes[dest].len());
            let at = slot - cells.range((dest, 0)..(dest, slot)).count();
            for j in 0..subset.len() {
                selected.insert((dest, at + j));
            }
            draft.lanes[dest].splice(at..at, subset);
        }
        self.commit_group(draft, selected)?;
        if !group {
            self.selection.clear();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Event::*;
    fn sample() -> Timeline {
        let mut d = Timeline {
            lanes: vec![vec![], vec![], vec![]],
            ..Default::default()
        };
        d.add("F2".into(), "key_press F2".into()).unwrap();
        d.lanes[0].insert(1, Delay(100));
        d
    }
    #[test]
    fn clipboard_survives_deletion_and_repeated_paste() {
        let mut d = sample();
        d.mark(vec![(0, 0), (0, 1)]);
        d.copy_blocks().unwrap();
        d.batch(5, 0).unwrap();
        d.line = 1;
        d.paste_blocks().unwrap();
        d.paste_blocks().unwrap();
        assert!(d.lanes[0].is_empty());
        assert_eq!(d.times().unwrap(), vec![(1, 0, 100), (2, 100, 100)]);
        d.steps[1].labels[0] = "other".into();
        assert_eq!(d.steps[2].label(), "F2");
    }
    #[test]
    fn box_copy_move_delete() {
        let mut d = sample();
        d.mark(vec![(0, 0), (0, 1)]);
        assert_eq!(d.selected_count(), 3);
        d.copy_blocks().unwrap();
        assert_eq!(d.count(), 1);
        d.paste_blocks().unwrap();
        assert_eq!(d.times().unwrap(), vec![(0, 0, 100), (1, 100, 100)]);
        d.drop_at((0, 4), 1, &[0, 0, 0]).unwrap();
        assert_eq!(d.lanes[1], vec![Down(1), Delay(100), Up(1)]);
        d.batch(5, 0).unwrap();
        assert_eq!(d.times().unwrap(), vec![(0, 0, 100)]);
    }
    #[test]
    fn drag_pair_or_delay_and_reject_invalid_order() {
        let mut d = sample();
        assert!(d.drop_at((0, 0), 0, &[3, 0, 0]).is_err());
        d.drop_at((0, 2), 1, &[0, 0, 0]).unwrap();
        assert_eq!(d.lanes[1], vec![Down(0), Up(0)]);
        d.drop_at((0, 0), 1, &[0, 1, 0]).unwrap();
        assert_eq!(d.times().unwrap(), vec![(0, 0, 100)]);
    }
    #[test]
    fn preserve_rows_and_reject_out_of_range() {
        let mut d = sample();
        d.lanes[1].push(Delay(20));
        d.mark(vec![(0, 0), (0, 1), (1, 0)]);
        let old = d.lanes.clone();
        assert!(d.drop_at((0, 0), 2, &[0, 0, 0]).is_err());
        assert_eq!(old, d.lanes);
        d.drop_at((0, 0), 1, &[0, 0, 0]).unwrap();
        assert_eq!(d.lanes[2], vec![Delay(20)]);
        assert_eq!(d.lanes[1], old[0]);
    }
}

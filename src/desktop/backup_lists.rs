use super::{Desk, Frame, catalog, col, CYAN, DIM, INK, KEY, MUTED, ROW, SURF};
use std::path::{Path, PathBuf};

const MANUAL: usize = 0;
const DELETED: usize = 1;
const LEGACY: usize = 2;
const TITLES: [&str; 3] = ["手动备份", "已删除备份", "非规范布局"];

#[derive(Default)]
struct Lane {
    indices: Vec<usize>,
    first: usize,
    selected: Option<PathBuf>,
    file: Option<PathBuf>,
    file_scroll: i32,
}

#[derive(Default)]
pub(super) struct Lists {
    lanes: [Lane; 3],
    legacy: bool,
}

fn group(dir: &Path, base: &Path) -> usize {
    if dir.parent() == Some(base.join("Deleted").as_path()) {
        DELETED
    } else if dir.parent() == Some(base.join("NonStandard").as_path()) {
        LEGACY
    } else {
        MANUAL
    }
}

pub(super) fn middle(h: i32) -> i32 {
    (h.max(720) - 178) / 2 + 117
}

fn bounds(h: i32, lane: usize) -> (i32, i32, usize) {
    let first = middle(h) + 12;
    let end = h.max(720) - 45;
    let split = (first + end) / 2;
    let (top, bottom) = if lane == DELETED { (split + 5, end) } else { (first, split - 5) };
    (top, bottom - top, ((bottom - top - 38) / 31).max(1) as usize)
}

impl Lists {
    fn upper(&self) -> usize {
        if self.legacy { LEGACY } else { MANUAL }
    }

    pub(super) fn wheel(&mut self, h: i32, y: i32, dy: i32) {
        for lane in [self.upper(), DELETED] {
            let (top, height, _) = bounds(h, lane);
            if (top..top + height).contains(&y) {
                self.scroll(h, lane, dy);
                break;
            }
        }
    }

    pub(super) fn scroll(&mut self, h: i32, lane: usize, dy: i32) {
        let Some(list) = self.lanes.get_mut(lane) else { return };
        let max = list.indices.len().saturating_sub(bounds(h, lane).2);
        list.first = list.first.min(max).saturating_add_signed(dy as isize).min(max);
    }
}

impl Desk {
    pub(super) fn remember_snapshot(&mut self) {
        if let Some(row) = self.snapshots.get(self.snap as usize) {
            let lane = group(&row.dir, &self.settings.backup());
            let list = &mut self.backup_lists.lanes[lane];
            list.selected = Some(row.dir.clone());
            list.file = self.selected_backup.clone();
            list.file_scroll = self.file_scroll;
        }
    }

    pub(super) fn snapshots(&mut self) {
        self.remember_snapshot();
        self.copied = None;
        let active = self.snapshots.get(self.snap as usize).map(|s| s.dir.clone());
        let base = self.settings.backup();
        self.snapshots = catalog::snapshot::list(&base, None);
        for list in &mut self.backup_lists.lanes {
            list.indices.clear();
        }
        for (i, row) in self.snapshots.iter().enumerate() {
            self.backup_lists.lanes[group(&row.dir, &base)].indices.push(i);
        }
        for list in &mut self.backup_lists.lanes {
            if let Some(selected) = &list.selected
                && !list.indices.iter().any(|&i| &self.snapshots[i].dir == selected)
            {
                list.selected = None;
                list.file = None;
                list.file_scroll = 0;
            }
            list.first = list.first.min(list.indices.len().saturating_sub(1));
        }
        self.snap = -1;
        self.snapshot_files.clear();
        if let Some(dir) = active {
            self.selected_backup = None;
            self.file_scroll = 0;
            if let Some(i) = self.snapshots.iter().position(|s| s.dir == dir) {
                self.select_snapshot(i);
            }
        }
    }

    pub(super) fn select_snapshot(&mut self, i: usize) {
        self.remember_snapshot();
        let Some(row) = self.snapshots.get(i) else { return };
        self.copied = None;
        let lane = group(&row.dir, &self.settings.backup());
        let list = &mut self.backup_lists.lanes[lane];
        self.snapshot_files = catalog::snapshot::files(&row.dir);
        if list.selected.as_ref() != Some(&row.dir) {
            list.selected = Some(row.dir.clone());
            list.file = None;
            list.file_scroll = 0;
        }
        self.snap = i as i32;
        self.selected_backup = list.file.clone().filter(|p| self.snapshot_files.contains(p));
        self.file_scroll = list.file_scroll.min(self.snapshot_files.len().saturating_sub(1) as i32);
    }

    pub(super) fn checked_snapshot(&self) -> Result<&Path, String> {
        let snap = self.snapshots.get(self.snap as usize).ok_or("快照已改变")?;
        if self.snapshot_files.is_empty() || catalog::snapshot::files(&snap.dir) != self.snapshot_files {
            return Err("快照文件已变化，请刷新后重新选择".into());
        }
        Ok(&snap.dir)
    }

    pub(super) fn show_legacy(&mut self, legacy: bool) {
        self.backup_lists.legacy = legacy;
        let list = &self.backup_lists.lanes[self.backup_lists.upper()];
        let target = list.indices.iter().copied().find(|&i| {
            list.selected.as_ref() == Some(&self.snapshots[i].dir)
        }).or_else(|| list.indices.get(list.first).copied());
        if let Some(i) = target {
            self.select_snapshot(i);
        } else if self.snap >= 0 {
            self.remember_snapshot();
            self.snap = -1;
            self.snapshot_files.clear();
            self.file_scroll = 0;
            self.selected_backup = None;
        }
    }

    pub(super) fn draw_snapshots(&self, f: &mut Frame) {
        for lane in [self.backup_lists.upper(), DELETED] {
            let (y, height, rows) = bounds(f.h, lane);
            let list = &self.backup_lists.lanes[lane];
            let total = list.indices.len();
            let first = list.first.min(total.saturating_sub(rows));
            let end = (first + rows).min(total);
            f.boxy(209, y, 368, height, SURF);
            f.boxy(209, y, 368, 34, ROW);
            f.text(224, y, 86, 34, TITLES[lane], 12, INK).bold = true;
            let range = if total <= rows {
                format!("{total} 份")
            } else {
                format!("{}–{end} / {total}", first + 1)
            };
            f.text(311, y, 87, 34, range, 11, DIM);
            if lane != DELETED {
                let (label, action) = if lane == LEGACY {
                    ("返回手动备份".to_owned(), "snapmanual")
                } else {
                    (format!("非规范布局 {}", self.backup_lists.lanes[LEGACY].indices.len()), "snaplegacy")
                };
                f.btn(402, y + 5, 98, 24, label, action, KEY).font = 11;
            }
            for (x, text, action, enabled) in [
                (507, "↑", "snapup", first > 0),
                (539, "↓", "snapdown", end < total),
            ] {
                let id = if enabled { format!("{action}:{lane}") } else { String::new() };
                let t = f.btn(x, y + 5, 28, 24, text, id, if enabled { KEY } else { ROW });
                if !enabled { t.ink = col(MUTED); }
            }
            if total == 0 {
                let hint = match lane {
                    MANUAL => "点击「立即备份全部配置」创建手动备份",
                    DELETED => "删除的本地布局会保留在这里",
                    _ => "暂无规范化前的原始布局",
                };
                f.text(224, y + 40, 340, height - 45, hint, 12, DIM).align = 1;
            }
            for (n, &i) in list.indices[first..end].iter().enumerate() {
                let row = &self.snapshots[i];
                let label = row.label.split_once(" · ").map_or(row.label.as_str(), |(_, date)| date);
                let active = i as i32 == self.snap;
                let t = f.btn(213, y + 37 + n as i32 * 31, 360, 30, label, format!("snap:{i}"),
                    if active { 0x224a6b } else { SURF });
                if !active && list.selected.as_ref() == Some(&row.dir) {
                    t.ink = col(CYAN);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_list_has_room_and_scrolls_independently() {
        for h in [720, 880, 1080] {
            let mut lists = Lists::default();
            for lane in &mut lists.lanes {
                lane.indices = (0..100).collect();
            }
            let (top, height, rows) = bounds(h, MANUAL);
            let (lower, height2, rows2) = bounds(h, DELETED);
            assert!(rows >= 3 && rows2 >= 3);
            assert!(top + height < lower && lower + height2 <= h - 45);
            lists.wheel(h, top + 38, 2);
            lists.wheel(h, lower + 38, 3);
            lists.legacy = true;
            lists.wheel(h, top + 38, 200);
            assert_eq!(lists.lanes[LEGACY].first, 100 - rows);
            assert_eq!(lists.lanes[MANUAL].first, 2);
            assert_eq!(lists.lanes[DELETED].first, 3);
        }
    }
}

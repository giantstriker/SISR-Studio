use super::{Desk, Frame, catalog, col, BASE, CYAN, DIM, EDGE, INK, KEY, MUTED, ROW, SURF, WHITE};
use std::path::{Path, PathBuf};

const MANUAL: usize = 0;
const DELETED: usize = 1;
const LEGACY: usize = 2;
const TITLES: [&str; 3] = ["手动备份", "已删除备份", "旧版原件"];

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
    let usable = h.max(720) - 162;
    117 + usable * 56 / 100
}

// Shared hit-test and drawing geometry:
// Left column holds 游戏配置清单 (top) + 已删除备份 (bottom).
// Right area is divided into 3 equal-width full-height vertical panes:
// 当前配置 | 手动备份(或旧版原件) | 快照配置.
pub(super) fn columns(w: i32) -> [(i32, i32); 4] {
    let room = w.max(1120) - 230;
    let nav = (room * 24 / 100).clamp(224, 300);
    let right_room = room - nav - 36;
    let base = right_room / 3;
    let rem = right_room % 3;
    let live = base + i32::from(rem > 0);
    let manual = base + i32::from(rem > 1);
    let snapshot = base;
    let x0 = 209;
    let x1 = x0 + nav + 12;
    let x2 = x1 + live + 12;
    let x3 = x2 + manual + 12;
    [(x0, nav), (x1, live), (x2, manual), (x3, snapshot)]
}

pub(super) const FILE_TOP: i32 = 214;
pub(super) const FILE_PITCH: i32 = 38;

pub(super) fn capacity(h: i32) -> usize {
    ((h.max(720) - 96 - FILE_TOP) / FILE_PITCH).max(1) as usize
}

fn bounds(h: i32, lane: usize) -> (i32, i32, usize) {
    let end = h.max(720) - 45;
    if lane == DELETED {
        let top = middle(h) + 12;
        let height = end - top;
        (top, height, ((height - 38) / 31).max(1) as usize)
    } else {
        (117, end - 117, capacity(h))
    }
}

impl Lists {
    fn upper(&self) -> usize {
        if self.legacy { LEGACY } else { MANUAL }
    }

    pub(super) fn wheel_deleted(&mut self, h: i32, dy: i32) {
        self.scroll(h, DELETED, dy);
    }

    pub(super) fn wheel_upper(&mut self, h: i32, dy: i32) {
        self.scroll(h, self.upper(), dy);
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
        self.snapshot_groups.clear();
        if let Some(dir) = active {
            self.selected_backup = None;
            self.file_scroll = 0;
            if let Some(i) = self.snapshots.iter().position(|s| s.dir == dir) {
                self.select_snapshot(i);
                return;
            }
        }
        if let Some(&i) = self.backup_lists.lanes[self.backup_lists.upper()].indices.first()
            .or_else(||self.backup_lists.lanes[DELETED].indices.first()) {
            self.select_snapshot(i);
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
        self.group_snapshot();
    }

    pub(super) fn checked_snapshot(&self) -> Result<&Path, String> {
        let snap = self.snapshots.get(self.snap as usize).ok_or("快照已改变")?;
        if self.snapshot_files.is_empty() || catalog::snapshot::files(&snap.dir) != self.snapshot_files {
            return Err("快照文件已变化，请刷新后重新选择".into());
        }
        Ok(&snap.dir)
    }

    pub(super) fn latest_manual_label(&self) -> String {
        let Some(row) = self.backup_lists.lanes[MANUAL].indices.first().and_then(|&i| self.snapshots.get(i)) else {
            return crate::i18n::tr("暂无手动备份");
        };
        format!("{}  ·  {}", crate::i18n::tr("最近备份"), row.label)
    }

    pub(super) fn show_history(&mut self) {
        self.backup_lists.legacy = false;
        self.snapshots();
        let list = &mut self.backup_lists.lanes[MANUAL];
        list.first = 0;
        if let Some(&i) = list.indices.first() {
            self.select_snapshot(i);
        } else {
            self.show_legacy(false);
        }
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
            self.snapshot_groups.clear();
            self.file_scroll = 0;
            self.selected_backup = None;
        }
    }

    pub(super) fn draw_snapshots(&self, f: &mut Frame) {
        let [(nav_x, nav_w), _, (man_x, man_w), _] = columns(f.w);
        let h = f.h;

        // 1. Center right column: 手动备份 (or 旧版原件) — full height matching 当前配置 & 快照配置
        let upper = self.backup_lists.upper();
        {
            let (x, width) = (man_x, man_w);
            let (_, _, rows) = bounds(h, upper);
            let list = &self.backup_lists.lanes[upper];
            let total = list.indices.len();
            let first = list.first.min(total.saturating_sub(rows));
            let end = (first + rows).min(total);
            let accent = if upper == LEGACY { 0xf5c26b } else { 0x66b3ff };
            let (switch_label, switch_action, switch_w) = if upper == LEGACY {
                ("返回手动备份".to_owned(), "snapmanual", 92)
            } else {
                (
                    format!("旧版原件 {}", self.backup_lists.lanes[LEGACY].indices.len()),
                    "snaplegacy",
                    86,
                )
            };

            f.boxy(x, 117, width, h - 162, SURF);
            f.boxy(x, 117, width, 94, ROW);
            f.dot(x + 12, 134, accent);
            f.text(x + 25, 120, (width - switch_w - 40).max(60), 32, TITLES[upper], 14, WHITE)
                .bold = true;
            f.btn(x + width - switch_w - 10, 124, switch_w, 25, switch_label, switch_action, KEY)
                .font = 11;
            let subtitle = if upper == LEGACY {
                "旧版本留存的布局原件快照"
            } else {
                "单击备份在右侧查看或还原"
            };
            f.text(x + 12, 151, width - 24, 22, subtitle, 11, DIM);

            let range = if total > rows {
                format!("{}–{end} / {total}", first + 1)
            } else {
                format!("{total} 份")
            };
            let summary = if total == 0 {
                "暂无备份快照".into()
            } else if total <= rows {
                format!("共 {total} 份")
            } else {
                range.clone()
            };
            f.boxy(x + 10, 178, width - 78, 28, BASE);
            f.text(x + 19, 178, width - 94, 28, summary, 12, if total > 0 { accent } else { DIM })
                .bold = total > 0;
            for (bx, text, action, enabled) in [
                (x + width - 64, "↑", "snapup", first > 0),
                (x + width - 35, "↓", "snapdown", end < total),
            ] {
                let id = if enabled { format!("{action}:{upper}") } else { String::new() };
                let t = f.btn(bx, 178, 25, 28, text, id, if enabled { KEY } else { SURF });
                if !enabled {
                    t.ink = col(MUTED);
                }
            }

            if total == 0 {
                let hint = if upper == MANUAL {
                    "点击「立即备份全部配置」创建"
                } else {
                    "没有旧版本保存的布局原件"
                };
                f.text(x + 10, FILE_TOP + 27, width - 20, 29, hint, 13, INK).align = 1;
            }
            for (n, &i) in list.indices[first..end].iter().enumerate() {
                let row = &self.snapshots[i];
                let label = row.label.split_once(" · ").map_or(row.label.as_str(), |(_, date)| date);
                let y = FILE_TOP + n as i32 * FILE_PITCH;
                let active = i as i32 == self.snap;
                let t = f.btn(
                    x + 7,
                    y,
                    width - 16,
                    FILE_PITCH - 3,
                    label,
                    format!("snap:{i}"),
                    if active { 0x224a6b } else { ROW },
                );
                t.font = 12;
                t.bold = active;
                if active {
                    t.ink = col(WHITE);
                    f.tile(x + 7, y + 4, 3, FILE_PITCH - 11, accent).radius = 1;
                } else if list.selected.as_ref() == Some(&row.dir) {
                    t.ink = col(CYAN);
                }
            }
            if total > rows {
                let track = h - 96 - FILE_TOP;
                let thumb = (track * rows as i32 / total as i32).max(18);
                let offset = (track - thumb) * first as i32 / (total - rows) as i32;
                f.tile(x + width - 6, FILE_TOP + offset, 3, thumb, MUTED).radius = 1;
            }
            f.tile(x + 9, h - 96, width - 18, 1, EDGE);
            let footer = if total == 0 {
                "0 份 · 等待备份".into()
            } else {
                format!("{range} · 单击查看快照")
            };
            f.text(x + 11, h - 91, width - 22, 42, footer, 11, DIM);
        }

        // 2. Left column bottom: 已删除备份
        {
            let (x, width) = (nav_x, nav_w);
            let edge = x + width;
            let (y, height, rows) = bounds(h, DELETED);
            let list = &self.backup_lists.lanes[DELETED];
            let total = list.indices.len();
            let first = list.first.min(total.saturating_sub(rows));
            let end = (first + rows).min(total);
            f.boxy(x, y, width, height, SURF);
            f.boxy(x, y, width, 34, ROW);
            f.text(x + 10, y, 68, 34, TITLES[DELETED], 12, INK).bold = true;
            let range = if total <= rows {
                format!("{total} 份")
            } else {
                format!("{}–{end} / {total}", first + 1)
            };
            f.text(x + 80, y, (width - 146).max(40), 34, range, 11, DIM);
            for (bx, text, action, enabled) in [
                (edge - 62, "↑", "snapup", first > 0),
                (edge - 33, "↓", "snapdown", end < total),
            ] {
                let id = if enabled { format!("{action}:{DELETED}") } else { String::new() };
                let t = f.btn(bx, y + 5, 25, 24, text, id, if enabled { KEY } else { ROW });
                if !enabled {
                    t.ink = col(MUTED);
                }
            }
            if total == 0 {
                f.text(x + 10, y + 40, width - 20, height - 45, "删除的本地布局会保留在这里", 12, DIM)
                    .align = 1;
            }
            for (n, &i) in list.indices[first..end].iter().enumerate() {
                let row = &self.snapshots[i];
                let label = row.label.split_once(" · ").map_or(row.label.as_str(), |(_, date)| date);
                let active = i as i32 == self.snap;
                let t = f.btn(
                    x + 4,
                    y + 37 + n as i32 * 31,
                    width - 8,
                    30,
                    label,
                    format!("snap:{i}"),
                    if active { 0x224a6b } else { SURF },
                );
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
    fn live_manual_and_snapshot_panes_are_three_equal_columns_at_all_widths() {
        for width in [1120, 1121, 1280, 1400, 1920] {
            let [(x, nav), (c1x, live), (c2x, manual), (c3x, snapshots)] = columns(width);
            assert!(nav >= 224 && live >= 210 && manual >= 210 && snapshots >= 210);
            assert!((live - manual).abs() <= 1);
            assert!((manual - snapshots).abs() <= 1);
            assert!((live - snapshots).abs() <= 1);
            assert_eq!(x + nav + 12, c1x);
            assert_eq!(c1x + live + 12, c2x);
            assert_eq!(c2x + manual + 12, c3x);
            assert_eq!(c3x + snapshots, width - 21);
        }
        for height in [720, 721, 880, 1080] {
            assert!(capacity(height) >= 10);
            assert!(FILE_TOP + capacity(height) as i32 * FILE_PITCH <= height - 96);
        }
    }
    #[test]
    fn every_list_has_room_and_scrolls_independently() {
        for h in [720, 880, 1080] {
            let mut lists = Lists::default();
            for lane in &mut lists.lanes {
                lane.indices = (0..100).collect();
            }
            let (top, height, rows) = bounds(h, MANUAL);
            let (lower, height2, rows2) = bounds(h, DELETED);
            assert_eq!(top, 117);
            assert_eq!(top + height, h - 45);
            assert_eq!(rows, capacity(h));
            assert!(rows >= 10 && rows2 >= 6);
            assert!(lower > middle(h) && lower + height2 == h - 45);
            lists.wheel_upper(h, 2);
            lists.wheel_deleted(h, 3);
            lists.legacy = true;
            lists.wheel_upper(h, 200);
            assert_eq!(lists.lanes[LEGACY].first, 100 - rows);
            assert_eq!(lists.lanes[MANUAL].first, 2);
            assert_eq!(lists.lanes[DELETED].first, 3);
        }
    }
}

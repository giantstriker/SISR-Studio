use super::*;

impl Desk {
    pub(super) fn group_snapshot(&mut self) {
        self.snapshot_groups.clear();
        self.snapshot_group = 0;
        let Some(row) = self.snapshots.get(self.snap as usize) else {
            return;
        };
        let mut groups = std::collections::BTreeMap::<PathBuf, Vec<usize>>::new();
        for (i, path) in self.snapshot_files.iter().enumerate() {
            if let Some(parent) = path.parent() {
                groups.entry(parent.into()).or_default().push(i);
            }
        }
        for (dir, indices) in groups {
            let id = catalog::snapshot::folder_id(&row.dir, &self.snapshot_files[indices[0]])
                .unwrap_or_else(|| {
                    dir.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                });
            let folder_name = dir.file_name().unwrap_or_default().to_string_lossy();
            let name = if folder_name.as_ref() != id {
                folder_name.into_owned()
            } else {
                self.destinations
                    .borrow()
                    .iter()
                    .find(|(_, p)| p.file_name() == Some(id.as_ref()))
                    .map(|(title, _)| title.clone())
                    .unwrap_or_else(|| catalog::title(&id))
            };
            self.snapshot_groups.push((id, name, indices));
        }
        self.snapshot_groups
            .sort_by_key(|(_, name, _)| name.to_lowercase());
        if let Some(path) = &self.selected_backup
            && let Some(i) = self.snapshot_groups.iter().position(|(_, _, indices)| {
                indices.iter().any(|&j| self.snapshot_files[j] == *path)
            })
        {
            self.snapshot_group = i;
        } else {
            self.match_snapshot_game();
        }
    }

    pub(super) fn snapshot_indices(&self) -> Vec<usize> {
        self.snapshot_groups
            .get(self.snapshot_group)
            .map(|g| g.2.clone())
            .unwrap_or_default()
    }

    pub(super) fn snapshot_game_title(&self) -> String {
        self.snapshot_groups
            .get(self.snapshot_group)
            .map(|g| g.1.clone())
            .unwrap_or_default()
    }

    pub(super) fn choose_snapshot_game(&mut self, i: usize) {
        if i != self.snapshot_group && i < self.snapshot_groups.len() {
            self.snapshot_group = i;
            self.file_scroll = 0;
            self.selected_backup = None;
            self.copied = None;
        }
    }

    pub(super) fn match_snapshot_game(&mut self) {
        let index = self
            .destinations
            .borrow()
            .get(self.folder as usize)
            .and_then(|(_, p)| {
                let id = p.file_name()?.to_str()?;
                self.snapshot_groups
                    .iter()
                    .position(|g| g.0.eq_ignore_ascii_case(id))
            });
        if let Some(i) = index {
            self.choose_snapshot_game(i);
        }
    }

    pub(super) fn snapshot_paste_target(&self) -> Option<(&Path, PathBuf, String)> {
        let row = self.snapshots.get(self.snap as usize)?;
        if row.dir.parent() == Some(self.settings.backup().join("NonStandard").as_path()) {
            return None;
        }
        let (_, title, indices) = self.snapshot_groups.get(self.snapshot_group)?;
        let folder = self.snapshot_files.get(*indices.first()?)?.parent()?.to_path_buf();
        Some((row.dir.as_path(), folder, title.clone()))
    }

    pub(super) fn can_paste_live(&self, u: &Studio) -> bool {
        self.clipboard.is_some() && self.current_directory(u).is_some()
    }

    pub(super) fn can_paste_snapshot(&self) -> bool {
        self.clipboard.is_some() && self.snapshot_paste_target().is_some()
    }

    pub(super) fn copy_live_layout(&mut self, u: &Studio) -> Result<(), String> {
        let live_indices = self.current_indices(u);
        let live = self.files.borrow();
        let src = self
            .selected_current
            .as_ref()
            .filter(|p| {
                live_indices
                    .iter()
                    .any(|&i| live.get(i).map(|(_, path)| path) == Some(*p))
            })
            .cloned()
            .ok_or("请先在「当前配置」中选择一份布局")?;
        drop(live);
        let name = src
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.clipboard = Some(CopiedLayout::Live(src));
        crate::notify(
            u,
            0,
            format!("已复制「{name}」，可在「当前配置」或「快照配置」粘贴"),
        );
        Ok(())
    }

    pub(super) fn copy_snapshot_layout(&mut self, u: &Studio) -> Result<(), String> {
        let snap = self.checked_snapshot()?.to_path_buf();
        let src = self
            .selected_backup
            .as_ref()
            .filter(|p| {
                self.snapshot_indices()
                    .iter()
                    .any(|&i| self.snapshot_files.get(i) == Some(*p))
            })
            .cloned()
            .ok_or("请先在「快照配置」中选择一份布局")?;
        let name = src
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.clipboard = Some(CopiedLayout::Snapshot { snap, file: src });
        crate::notify(
            u,
            0,
            format!("已复制「{name}」，可在「当前配置」或「快照配置」粘贴"),
        );
        Ok(())
    }

    pub(super) fn paste_into_live(&mut self, u: &Studio) -> Result<(), String> {
        if self.pending_mode.get().is_some() {
            return Err("请等待手柄类型切换完成".into());
        }
        let item = self
            .clipboard
            .clone()
            .ok_or("请先在「当前配置」或「快照配置」中复制布局")?;
        let (name, dest) = self
            .destinations
            .borrow()
            .get(self.folder as usize)
            .cloned()
            .ok_or("请先在左侧选择目标游戏")?;
        if self.current_directory(u).as_ref() != Some(&dest) {
            return Err("目标游戏已改变，请重新选择".into());
        }
        let doc = match item {
            CopiedLayout::Live(src) => catalog::paste_layout(&src, &dest, u.get_mode())?,
            CopiedLayout::Snapshot { snap, file } => {
                catalog::paste_snapshot(&snap, &file, &dest, u.get_mode())?
            }
        };
        if let Some(path) = &doc.path {
            catalog::remember_paste(path);
        }
        self.pages.clear();
        self.visible_files.get_mut().rows.clear();
        u.invoke_refresh();
        self.folder = self
            .destinations
            .borrow()
            .iter()
            .position(|(_, p)| p == &dest)
            .unwrap_or(0) as i32;
        self.folder_scroll = self.folder_scroll.min(self.folder);
        self.selected_current = doc.path;
        let pos = self
            .current_indices(u)
            .iter()
            .position(|&i| self.layout_path(i).ok() == self.selected_current)
            .unwrap_or(0);
        self.current_scroll =
            pos.saturating_sub(backup_lists::capacity(u.get_frame_h()) - 1) as i32;
        crate::notify(u, 1, format!("已粘贴「{}」到「{name}」", doc.file));
        Ok(())
    }

    pub(super) fn paste_into_snapshot(&mut self, u: &Studio) -> Result<(), String> {
        let item = self
            .clipboard
            .clone()
            .ok_or("请先在「当前配置」或「快照配置」中复制布局")?;
        let dest_snap = self.checked_snapshot()?.to_path_buf();
        if dest_snap.parent() == Some(self.settings.backup().join("NonStandard").as_path()) {
            return Err("旧版原件快照不支持粘贴，请切换到手动备份快照".into());
        }
        let (_, dest_folder, group_title) = self
            .snapshot_paste_target()
            .ok_or("请先选择目标快照与快照中的游戏")?;
        let created = match item {
            CopiedLayout::Live(src) => {
                catalog::paste_to_snapshot(None, &src, &dest_snap, &dest_folder)?
            }
            CopiedLayout::Snapshot { snap, file } => {
                catalog::paste_to_snapshot(Some(&snap), &file, &dest_snap, &dest_folder)?
            }
        };
        let file_name = created
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.selected_backup = Some(created.clone());
        self.snapshots();
        let pos = self
            .snapshot_indices()
            .iter()
            .position(|&i| self.snapshot_files.get(i) == Some(&created))
            .unwrap_or(0);
        self.file_scroll = pos.saturating_sub(backup_lists::capacity(u.get_frame_h()) - 1) as i32;
        crate::notify(
            u,
            1,
            format!("已粘贴「{file_name}」到快照「{group_title}」"),
        );
        Ok(())
    }
}

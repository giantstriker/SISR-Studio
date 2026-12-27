//! Layout selection, backup removal and assignment operations.
use super::*;

impl Desk {
    pub(super) fn visible_layout(&self, u: &Studio, i: usize, label: &str) -> bool {
        let files = self.files.borrow();
        let Some((name, path)) = files.get(i) else {
            return false;
        };
        let matches_folder = if u.get_game_mode() {
            let target = u.get_layout_game_id();
            target > 0
                && path
                    .parent()
                    .and_then(Path::file_name)
                    .is_some_and(|n| n == target.to_string().as_str())
        } else {
            label
                .split_once("   /   ")
                .is_some_and(|(name, _)| display_title(name) == crate::PRODUCT_NAME)
        };
        name == label
            && matches_folder
            && self
                .visible_files
                .borrow_mut()
                .visible(i, path, u.get_mode())
    }
    pub(super) fn check_layout_pick(&self, u: &Studio, index: usize) -> Result<(), String> {
        let path = self.layout_path(index)?;
        let listed = self
            .visible_files
            .borrow()
            .lookup(index, &path, u.get_mode());
        if listed != Some(true)
            || !u
                .get_catalog()
                .row_data(index)
                .is_some_and(|label| self.visible_layout(u, index, &label))
        {
            return Err("手柄类型或配置列表已改变，请重新选择布局".into());
        }
        Ok(())
    }
    pub(super) fn layout_path(&self, index: usize) -> Result<PathBuf, String> {
        self.files
            .borrow()
            .get(index)
            .map(|(_, path)| path.clone())
            .ok_or_else(|| "列表已改变，请重新选择布局".into())
    }
    pub(super) fn pick_layout(
        &mut self,
        u: &Studio,
        state: &State,
        choice: LayoutChoice,
    ) -> Result<(), String> {
        if u.get_dirty() || u.get_timeline() {
            return Err("请先保存或撤销当前布局的修改".into());
        }
        if self.pending_mode.get().is_some() {
            return Err("请等待手柄类型切换完成".into());
        }
        let game = u.get_game_mode();
        let (doc, created) = match choice {
            LayoutChoice::Import => {
                let Some(src) = choose() else {
                    return Ok(());
                };
                catalog::select_layout(&src, game, true)?
            }
            LayoutChoice::Apply(index) => {
                let path = self.layout_path(index)?;
                if u.get_page() == 0 && !catalog::is_current_layout(&path, game) {
                    return Err("当前游戏或布局目录已变化，请重新选择".into());
                }
                catalog::select_layout(&path, game, false)?
            }
            LayoutChoice::Open(index) => {
                if !self.current_indices(u).contains(&index) {
                    return Err("游戏配置清单已变化，请重新选择文件".into());
                }
                (Editor::load(&self.layout_path(index)?)?, false)
            }
            LayoutChoice::Snapshot(index) => {
                self.checked_snapshot()?;
                if !self.snapshot_indices().contains(&index) {
                    return Err("快照分组已变化，请重新选择文件".into());
                }
                let path = self.snapshot_files.get(index).ok_or("快照不可用")?;
                (Editor::load(path)?, false)
            }
        };
        let current = matches!(choice, LayoutChoice::Open(_))
            && doc
                .path
                .as_deref()
                .is_some_and(|p| catalog::is_current_layout(p, game));
        let apply = choice.applies(current);
        let (doc, adapted) = if apply {
            catalog::for_selection(&doc, u.get_mode(), game)?
        } else {
            // Neither automatic sync nor a later Ctrl+S may write a preview
            // back to the source game or its snapshot.
            self.live.borrow_mut().cancel();
            (detach_preview(doc), false)
        };
        if created || adapted {
            u.invoke_refresh();
        }
        let mut ed = state.borrow_mut();
        *ed = doc;
        u.set_sync_result(0);
        ed.draw(u, 0);
        u.set_page(0);
        self.scroll = 0;
        if apply {
            self.live.borrow_mut().select(u, &ed, created);
        } else {
            crate::notify_layout(u, 0, format!("{} · 未切换 Steam 布局，可另存副本", ed.file));
        }
        Ok(())
    }
    pub(super) fn stage_removal(&mut self, snapshot: bool) -> Result<(), String> {
        let index = self.copied.ok_or("请先选择布局")?;
        let snap = if snapshot {
            Some(
                self.snapshots
                    .get(self.snap as usize)
                    .ok_or("快照已改变")?
                    .dir
                    .as_path(),
            )
        } else {
            None
        };
        let path = if snapshot {
            self.snapshot_files.get(index).ok_or("快照已改变")?.clone()
        } else {
            self.layout_path(index)?
        };
        let plan = catalog::removal::Plan::prepare(&path, snapshot)?;
        self.removal = Some(Removal::File {
            plan,
            snapshot: snap.map(Path::to_path_buf),
        });
        Ok(())
    }
    pub(super) fn trash_layout(
        &mut self,
        u: &Studio,
        state: &State,
        plan: catalog::removal::Plan,
        snap: Option<&Path>,
    ) -> Result<(), String> {
        let current = state
            .borrow()
            .path
            .as_ref()
            .is_some_and(|p| plan.contains(p));
        if current && (u.get_dirty() || u.get_timeline()) {
            return Err("此布局有未保存的修改，请先保存或撤销".into());
        }
        if plan
            .entries
            .iter()
            .any(|(p, _)| self.live.borrow().busy_with(p))
        {
            return Err("正在向 Steam 提交此布局，请稍后再删除".into());
        }
        let backups = self.settings.backup();
        let root = catalog::apps().ok_or("无法识别当前 Steam 账号")?;
        // Retention changes are drafts until the user saves the settings.
        let saved_keep = prefs()["Retention"].as_i64().unwrap_or(30).clamp(1, 100) as i32;
        let warning = plan.execute(&root, &backups, snap, saved_keep)?;
        if current {
            self.live.borrow_mut().cancel();
            let mut ed = state.borrow_mut();
            ed.path = None;
            ed.file = format!("{}（已删除，仅预览）", ed.file);
            ed.version = version();
            ed.draw(u, 0);
        }
        self.copied = None;
        if self.clipboard.as_ref().is_some_and(|c| match c {
            CopiedLayout::Live(p) => plan.contains(p),
            CopiedLayout::Snapshot { file, .. } => plan.contains(file),
        }) {
            self.clipboard = None;
        }
        if snap.is_some() {
            self.selected_backup = None;
            self.file_scroll = 0;
        } else {
            self.selected_current = None;
            self.current_scroll = 0;
            let dir = self.current_directory(u);
            u.invoke_refresh();
            self.folder = self
                .destinations
                .borrow()
                .iter()
                .position(|(_, path)| Some(path) == dir.as_ref())
                .unwrap_or(0) as i32;
            self.folder_scroll = self.folder_scroll.min(self.folder);
        }
        self.snapshots();
        if let Some(warning) = warning {
            notify(u, -1, format!("已删除布局，归档未完成 · {warning}"));
        } else {
            notify(
                u,
                1,
                if snap.is_some() {
                    "已从快照删除所选文件，当前配置未更改"
                } else {
                    "已删除所选布局，可在「已删除备份」中恢复"
                },
            );
        }
        Ok(())
    }
    pub(super) fn prompt(&mut self, u: &Studio, cmd: &str, title: &str, value: &str) {
        self.edit_cmd = cmd.into();
        self.edit = title.into();
        u.set_entry(value.into())
    }
    pub(super) fn prompt_mouse(&mut self, u: &Studio, state: &State, label: &str, cmd: &str) {
        // The active mapping is independent of the command dialog's last tab.
        // Never borrow coordinates from another action or an unrelated macro.
        let current = if !u.get_timeline() && self.key_mode != 3 && u.get_selected() >= 0 {
            let profile = &state.borrow().profile;
            let (raw, _) = profile.command_label(u.get_set_index() as usize, u.get_selected() as usize);
            picker::mouse_motion(&raw).filter(|(kind, ..)| *kind == cmd)
        } else {
            None
        };
        let (x, y) = current.map(|(_, x, y)| (x, y)).unwrap_or_default();
        self.listen = false;
        self.prompt(u, cmd, label, &format!("{x}, {y}"));
    }
    pub(super) fn assign(
        &mut self,
        u: &Studio,
        state: &State,
        label: &str,
        cmd: &str,
    ) -> Result<(), String> {
        let set = u.get_set_index() as usize;
        let row = u.get_selected();
        let name = u.get_input_name();
        let trig = u.get_trigger_index();
        if u.get_timeline() {
            let mut t = self.timeline.borrow_mut();
            if self.key_mode == 1 || self.key_mode == 2 {
                t.modify(u, label, cmd, if self.key_mode == 2 { 1 } else { 0 })?
            } else {
                t.key(u, label.into(), cmd.into())
            }
        } else if self.key_mode == 3 {
            apply_change(u, state, set, |p| {
                p.virtual_edit(set, self.selected_menu, self.selected_item, "vmpick", cmd)
            })?;
            if behavior::source(&name).is_some() {
                u.invoke_hot(name);
            }
        } else {
            let display = u.get_entry().to_string();
            let rename = self.popup == "picker" && self.edit.is_empty() && !display.trim().is_empty();
            let mut idx = row;
            apply_change(u, state, set, |p| {
                let next = if row >= 0 {
                    if let Some(next) = p.editable_group(set, &name)? {
                        next.replace(set, row as usize, cmd)?
                    } else {
                        p.replace(set, row as usize, cmd)?
                    }
                } else {
                    let next = p.add(set, &name, trig as usize, cmd)?;
                    idx = next.sets[set]
                        .rows
                        .iter()
                        .rposition(|b| {
                            b.source == name.as_str()
                                && Some(&b.trigger.as_str()) == edit::LABELS.get(trig as usize)
                        })
                        .map_or(-1, |n| n as i32);
                    next
                };
                let next = if trig == 5 && row < 0 {
                    next.write_setting(
                        set,
                        idx as usize,
                        "",
                        "chord_button",
                        CHORD[self.modifier].0,
                    )?
                } else {
                    next
                };
                if rename {
                    next.update_cmd(set, idx as usize, "renamecmd", display.trim())
                } else {
                    Ok(next)
                }
            })?;
            if idx >= 0 {
                u.invoke_select_row(idx)
            }
        }
        self.key_mode = 0;
        self.listen = false;
        self.popup.clear();
        self.filter.clear();
        Ok(())
    }
}

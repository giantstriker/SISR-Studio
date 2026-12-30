//! Layout selection, backup removal and assignment operations.
use super::*;

impl Desk {
    pub(super) fn visible_layout(&self, u: &Studio, i: usize, label: &str) -> bool {
        let files = self.files.borrow();
        let Some((name, path)) = files.get(i) else {
            return false;
        };
        let game = u.get_game_mode().then(|| u.get_layout_game_id().to_string());
        name == label
            && library::in_folder(label, path, game.as_deref(), catalog::shared::folder().as_deref())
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
                if !game && u.get_page() == 0 && catalog::shared::attached() {
                    return catalog::shared::choose(u, &mut state.borrow_mut(), &mut self.live.borrow_mut(), &path);
                }
                if u.get_page() == 0 && !catalog::is_current_layout(&path, game) {
                    return Err("当前游戏或布局目录已变化，请重新选择".into());
                }
                catalog::select_layout(&path, game, false)?
            }
            LayoutChoice::Open(index) => {
                if !self.current_indices(u).contains(&index) {
                    return Err("游戏配置清单已变化，请重新选择文件".into());
                }
                let path = self.layout_path(index)?;
                let doc = if catalog::is_current_layout(&path, game) {
                    Editor::load(&path)?
                } else {
                    Editor::read_original(&path)?
                };
                (doc, false)
            }
            LayoutChoice::Snapshot(index) => {
                self.checked_snapshot()?;
                if !self.snapshot_indices().contains(&index) {
                    return Err("快照分组已变化，请重新选择文件".into());
                }
                let path = self.snapshot_files.get(index).ok_or("快照不可用")?;
                (Editor::read_original(path)?, false)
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
            let mut preview = detach_preview(doc);
            if matches!(choice, LayoutChoice::Snapshot(_)) {
                if let Origin::Preview(src) = preview.origin {
                    preview.origin = Origin::Backup(src);
                }
            }
            (preview, false)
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
            #[cfg(test)]
            if catalog::GAME_FIXTURE.with_borrow(|f| f.is_some()) {return Ok(())}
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
            ed.origin = Origin::Removed;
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
        if self.commands_open() { self.command_name = u.get_entry().to_string(); }
        self.edit_cmd = cmd.into();
        self.edit = title.into();
        u.set_entry(value.into())
    }
    pub(super) fn prompt_mouse(&mut self, u: &Studio, state: &State, label: &str, cmd: &str) {
        // The active mapping is independent of the command dialog's last tab.
        // Never borrow coordinates from another action or an unrelated macro.
        let current = if self.key_mode == 4 {
            self.layout.as_ref().and_then(|editor|picker::mouse_parameters(editor.pick_text.split(',').next()?.trim()))
                .filter(|(kind, ..)| *kind==cmd)
        } else if !u.get_timeline() && self.key_mode != 3 && u.get_selected() >= 0 {
            let profile = &state.borrow().profile;
            let (raw, _) = profile.command_label(u.get_set_index() as usize, u.get_selected() as usize);
            picker::mouse_parameters(&raw).filter(|(kind, ..)| *kind == cmd)
        } else {
            None
        };
        let (x, y, restore) = current.map(|(_, x, y, restore)| (x, y, restore)).unwrap_or_default();
        self.mouse_restore = restore;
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
        if self.key_mode==4 {return self.assign_layout(u,state,cmd);}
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
            let display = if self.edit.is_empty() { u.get_entry().to_string() } else { self.command_name.clone() };
            let rename = self.commands_open() && !display.trim().is_empty();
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

impl Desk {
    pub(super) fn linked_to(&self, exe: &str, path: &Path) -> bool {
        self.bindings[exe].as_array().is_some_and(|paths| paths.iter().any(|v|
            v.as_str().is_some_and(|s| Path::new(s) == path)))
    }

    pub(super) fn group_action(&mut self,u:&Studio,state:&State,k:&str,j:usize)->Result<(),String>{
        self.check_layout_pick(u,j)?;
        let path=self.layout_path(j)?;
        let exe=self.group_exe.clone();
        if u.get_game_mode() || catalog::shared::attached() || !catalog::is_current_layout(&path,false)
            || !game_panel::listed(&self.custom_games,&exe)
            || (u.get_panel_app()!=0 && (u.get_panel_app()!=-1 || self.overlay_exe!=exe)) {
            return Err("当前游戏或布局目录已变化，请重新选择".into());
        }
        let linked=self.linked_to(&exe,&path);
        if k=="usegroup" {
            let panel=u.get_panel_app()==-1;
            if !linked || (!panel && self.live.borrow().pending_write())
                || self.live.borrow().editing_in_steam() || state.borrow().sync_blocked {
                return Err("请先完成当前布局的编辑和同步".into());
            }
            let home=self.custom_return.as_ref().map(|t|t.1.clone()).or_else(||state.borrow().path.clone());
            // No desktop layout yet: the first explicit selection becomes the baseline.
            let home=home.filter(|p|catalog::is_current_layout(p,false) && p.is_file())
                .unwrap_or_else(||path.clone());
            self.pick_layout(u,state,LayoutChoice::Apply(j))?;
            if panel && let Some(active)=state.borrow().path.clone(){
                self.live.borrow_mut().custom_pin=Some(active.clone());
                self.custom_return=Some((exe.clone(),home,active));
            } else { self.custom_return=None; }
            // The first linked path for this account is its last explicit selection.
            let mut next=self.bindings.clone();
            if let Some(paths)=next[&exe].as_array_mut()
                && let Some(index)=paths.iter().position(|v|v.as_str().is_some_and(|p|Path::new(p)==path))
                && index>0 {
                let selected=paths.remove(index);
                paths.insert(0,selected);
                update_setting(&root().join("Data"),"GamePanelBindings",next.clone())?;
                self.pages.clear();
                self.bindings=next;
            }
            return Ok(());
        }
        self.set_association(&exe, &path, k == "bindfile")
    }

    pub(super) fn enter_custom(&mut self,u:&Studio,state:&State,image:&str)->Result<(),String>{
        if self.custom_return.is_some() || u.get_game_mode() || !game_panel::can_follow(u)
            || u.get_paused() || !game_panel::listed(&self.custom_games,image) {return Ok(())}
        let exe=game_panel::normalized(image);
        let Some(paths)=self.bindings[&exe].as_array() else{return Ok(())};
        let Ok(mut ed)=state.try_borrow_mut() else{return Ok(())};
        if ed.sync_blocked || ed.profile.text!=ed.base || ed.profile.text!=ed.saved {return Ok(())}
        let Ok(mut sync)=self.live.try_borrow_mut() else{return Ok(())};
        if sync.pending_write() || sync.editing_in_steam(){return Ok(())}

        let Some(path)=paths.iter().filter_map(|v|v.as_str()).map(PathBuf::from)
            .find(|p|catalog::visible_for_mode(p,u.get_mode())
            && p.is_file() && catalog::is_current_layout(p,false)) else{return Ok(())};
        let home=ed.path.clone().filter(|p|catalog::is_current_layout(p,false) && p.is_file())
            .unwrap_or_else(||path.clone());
        let next=catalog::for_output(&catalog::mapped(&path)?,u.get_mode(),false)?.0;
        self.custom_return=Some((exe,home,path.clone()));
        sync.custom_pin=Some(path);
        *ed=next;
        ed.draw(u,0);
        u.set_scan_requested(true);
        #[cfg(test)]
        if catalog::GAME_FIXTURE.with_borrow(|f| f.is_some()) {return Ok(())}
        sync.select(u,&ed,false);
        Ok(())
    }

    pub(super) fn restore_custom(&mut self,u:&Studio,state:&State,image:&str)->Result<(),String>{
        let Some((exe,home,active))=&self.custom_return else{return Ok(())};
        let Ok(mut ed)=state.try_borrow_mut() else{return Ok(())};
        if u.get_game_mode() || ed.path.as_ref()!=Some(active) {
            self.live.borrow_mut().custom_pin=None;
            self.custom_return=None;
            return Ok(());
        }
        if game_panel::normalized(image)==*exe || !game_panel::can_follow(u) || ed.sync_blocked || ed.profile.text!=ed.base {return Ok(())}
        let Ok(mut sync)=self.live.try_borrow_mut() else{return Ok(())};
        if sync.pending_write() || sync.editing_in_steam(){return Ok(())}
        if active==home {
            self.custom_return=None;
            sync.custom_pin=None;
            return Ok(())
        }
        if !catalog::is_current_layout(home,false){return Err("Steam 账号或布局目录已改变".into())}
        *ed=catalog::for_output(&catalog::mapped(home)?,u.get_mode(),false)?.0;
        self.custom_return=None;
        sync.custom_pin=None;
        ed.draw(u,0);
        u.set_scan_requested(true);
        #[cfg(test)]
        if catalog::GAME_FIXTURE.with_borrow(|f| f.is_some()) {return Ok(())}
        sync.select(u,&ed,false);
        Ok(())
    }
}

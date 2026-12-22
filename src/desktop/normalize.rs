use super::*;

impl Desk {
    pub(super) fn normalize_layouts(&mut self, u: &Studio, state: &State) -> Result<(), String> {
        let mut ed = state
            .try_borrow_mut()
            .map_err(|_| "正在编辑布局，请稍后重试")?;
        if u.get_dirty()
            || u.get_timeline()
            || ed.sync_blocked
            || ed.base != ed.profile.text
            || ed.saved != ed.profile.text
        {
            return Err("请先保存或撤销当前修改，再规范化布局".into());
        }
        if self.pending_mode.get().is_some() || self.live.borrow().pending_write() {
            return Err("正在切换手柄或提交布局，请稍后再规范化".into());
        }
        let folder = u.get_folders().row_data(self.folder as usize);
        let report = catalog::startup::manual(&self.settings.backup())?;
        let mut summary = report.summary();
        let mut warning = !report.errors.is_empty();
        if let Some(src) = ed.path.clone()
            && let Some(path) = report.replacement(&src, u.get_mode())
        {
            self.live.borrow_mut().cancel();
            match Editor::load(&path) {
                Ok(next) => {
                    *ed = next;
                    u.set_sync_result(0);
                    ed.draw(u, u.get_set_index() as usize);
                    self.live.borrow_mut().follow();
                }
                Err(e) => {
                    warning = true;
                    summary.push_str(&format!(" · 无法加载新布局，保留预览 · {e}"));
                    ed.path = None;
                    ed.version = version();
                    ed.draw(u, 0);
                }
            }
        } else if ed.path.as_ref().is_some_and(|p| !p.exists()) {
            self.live.borrow_mut().cancel();
            ed.path = None;
            ed.version = version();
            ed.file = format!("{}（仅预览）", ed.file);
            ed.draw(u, 0);
        }
        if ed.legacy.as_ref().is_some_and(|(p, _)| !p.exists()) {
            ed.legacy = None;
        }
        self.live.borrow_mut().migration.merge_moves(report);
        drop(ed);
        self.copied = None;
        self.removal = None;
        self.visible_files.get_mut().rows.clear();
        self.file_scroll = 0;
        u.invoke_refresh();
        self.folder = u
            .get_folders()
            .iter()
            .position(|s| Some(&s) == folder.as_ref())
            .unwrap_or(0) as i32;
        self.folder_scroll = self.folder_scroll.min(self.folder);
        self.snapshots();
        notify(u, if warning { -1 } else { 1 }, summary);
        Ok(())
    }
}

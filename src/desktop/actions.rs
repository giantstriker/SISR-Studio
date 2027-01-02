//! Dispatch desktop commands from the current UI state.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum PauseStatus { Idle, Waiting, Failed, Resuming(std::time::Instant) }

thread_local! {
    // UI-thread intent survives stopping the engine to change controller access.
    pub(super) static MAPPING_REQUESTED: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    pub(super) static PAUSE: std::cell::Cell<PauseStatus> = const { std::cell::Cell::new(PauseStatus::Idle) };
}

impl Desk {
    fn request_resume(&mut self, u: &Studio) -> Result<(),String> {
        if PAUSE.get() == PauseStatus::Waiting || u.get_stopping() { return Ok(()); }
        crate::engine::confirm_release_for_retry(u)?;
        MAPPING_REQUESTED.set(true);
        PAUSE.set(PauseStatus::Resuming(std::time::Instant::now()));
        crate::hid::winusb::stop_input(false);
        self.prepare_access(u);
        Ok(())
    }

    pub(super) fn poll_resume(&mut self, u: &Studio, state: &State) {
        let PauseStatus::Resuming(since) = PAUSE.get() else { return };
        if u.get_game_mode() || crate::hid::winusb::input_stopped() {
            PAUSE.set(PauseStatus::Idle);
            return;
        }
        if crate::hid::switcher::transitioning() {
            PAUSE.set(PauseStatus::Resuming(std::time::Instant::now()));
            return;
        }
        if crate::hid::switcher::blocks_output() || u.get_stopping() {
            if since.elapsed() >= std::time::Duration::from_secs(15) {
                PAUSE.set(PauseStatus::Idle);
                crate::hid::winusb::stop_input(true);
                notify(u, -1, "中转手柄未就绪，映射仍暂停，请重新连接后重试");
            }
            return;
        }
        PAUSE.set(PauseStatus::Idle);
        self.start_mapping(u, state);
    }

    fn start_mapping(&mut self, u: &Studio, state: &State) {
        if let Some(family) = crate::ps::family_of(u.get_paused_device()) {
            u.set_mode(family);
        }
        u.set_paused(false);
        self.prepare_access(u);
        if !u.get_running() { u.invoke_toggle(); }
        if !u.get_running() {
            u.set_paused(true);
            crate::hid::winusb::stop_input(true);
            return;
        }
        if let Ok(ed) = state.try_borrow()
            && ed.base == ed.profile.text
            && let Some(path) = &ed.path {
            self.live.borrow_mut().send(u, path, ed.version);
        }
        let weak = u.as_weak();
        std::thread::spawn(move || {
            if let Err(e) = crate::steam::output_gate(false) {
                let _ = weak.upgrade_in_event_loop(move |u| {
                    notify(&u, -1, format!("恢复 Steam 输入状态未确认 · {e}"));
                });
            }
        });
    }

    fn stop_mapping(&mut self, u: &Studio) {
        MAPPING_REQUESTED.set(false);
        crate::hid::winusb::stop_input(true);
        let weak = u.as_weak();
        if !u.get_game_mode() && u.get_paused_device() < 0 {
            u.set_paused_device(crate::ps::wanted(output_mode(u)));
        }
        PAUSE.set(PauseStatus::Waiting);
        self.live.borrow_mut().cancel();
        u.set_paused(true);
        u.set_sync_result(0);
        if u.get_running() && !u.get_stopping() { u.invoke_toggle(); }
        std::thread::spawn(move || {
            let gate = crate::steam::output_gate(true);
            if crate::hid::winusb::input_stopped() {
                let _ = std::fs::write(crate::root().join("Data/mapping-stop.log"),
                    format!("time={:?} relay_active={} steam_pause_confirmed={}\n",
                        std::time::SystemTime::now(), crate::hid::mapped::started(), gate.is_ok()));
            }
            let _ = weak.upgrade_in_event_loop(move |u| {
                PAUSE.set(if gate.is_err() { PauseStatus::Failed } else { PauseStatus::Idle });
                if !u.get_paused() { return; }
                if let Err(e) = gate {
                    notify(
                        &u,
                        -1,
                        format!("已请求停止虚拟手柄，Steam 原生映射暂停未确认 · {e}"),
                    );
                } else {
                    notify(&u, 0, "已暂停本应用的 Steam 输入，正在停止虚拟手柄");
                }
            });
        });
    }

    pub(super) fn action(
        &mut self,
        u: &Studio,
        state: &State,
        id: &str,
        mouse: i32,
    ) -> Result<(), String> {
        let parent = self.popup.clone();
        let anchor = self.menu_xy;
        let scroll = self.menu_scroll;
        let editing = !self.edit.is_empty();
        self.dispatch_action(u, state, id, mouse)?;
        if parent == self.popup && editing == !self.edit.is_empty() {
            return Ok(());
        }
        let closing = matches!(id, "dismiss" | "escape" | "cancelentry");
        if closing && self.popup.is_empty() && self.edit.is_empty()
            && self.popup_parents.last().is_some_and(|(child, ..)| child == &parent)
        {
            if let Some((_, previous, xy, first)) = self.popup_parents.pop() {
                self.popup = previous;
                self.menu_xy = xy;
                self.menu_scroll = first;
            }
        } else if !parent.is_empty() && !editing && (
            matches!((parent.as_str(), self.popup.as_str()),
                ("files", "filemenu" | "linked" | "newlayout" | "linkadd" | "linkremove")
                | ("linked", "linkadd" | "linkremove")
                | ("filemenu" | "onefile" | "copy" | "pickdelete" | "setmenu" | "sets", "confirmremove")
                | ("sets", "setmenu" | "pickdelete" | "fromset")
                | ("setmenu", "pickdelete" | "fromset")
                | ("customgames", "associations")
                | ("syncinfo" | "lastissue", "details")
                | ("props", "actkind" | "chord")
                | ("group", "gyroopts"))
            || (self.popup.is_empty() && !self.edit.is_empty() && matches!(parent.as_str(),
                "files" | "filemenu" | "sets" | "setmenu" | "props" | "group" | "customgames"))
        ) {
            self.popup_parents.push((self.popup.clone(), parent, anchor, scroll));
        } else if let Some(i) = self.popup_parents.iter().rposition(|(_, p, ..)| p == &self.popup) {
            self.popup_parents.truncate(i);
        } else if self.popup != parent || self.edit.is_empty() {
            self.popup_parents.clear();
        }
        Ok(())
    }

    fn dispatch_action(&mut self, u: &Studio, state: &State, id: &str, mouse: i32) -> Result<(), String> {
        if self.physical_prompt.is_some() && u.get_panel_prompt() == 0 {
            match id {
                "escape" | "dismiss" | "cancelentry" => {
                    self.physical_prompt = None;
                    return Ok(());
                }
                "physicalconfirm" if mouse != 2 => {
                    let prompt = self.physical_prompt.take().unwrap();
                    if !prompt.valid(state, u) {
                        return Err("手柄列表已变化，请重新选择".into());
                    }
                    return self.physical_action(u, state, id, &prompt.key);
                }
                "min" | "max" | "quit" => {}
                _ => return Ok(()),
            }
        }
        if id == "stoprecord" {
            u.set_panel_recording(false);
            u.set_stop_recording(!u.get_stop_recording());
            return Ok(());
        }
        if u.get_stop_recording() {
            u.set_stop_recording(false);
            if let Some(text) = id.strip_prefix("stopkey:") {
                return game_panel::assign_stop(u, text, mouse);
            }
        }
        if id == "mappingtoggle" {
            if u.get_game_mode() { return Ok(()); }
            match shell_view::mapping_status(u) {
                shell_view::MappingStatus::On | shell_view::MappingStatus::Resuming | shell_view::MappingStatus::Blocked => {
                    // Capture before stopping the reader: it can clear physical_kind immediately.
                    if let Some(pad) = crate::pads::detected_controller(u) {
                        u.set_paused_input(pad as i32);
                    }
                    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::ClipCursor(std::ptr::null()); }
                    self.stop_mapping(u);
                }
                shell_view::MappingStatus::Stopping => {}
                _ if u.get_startup_check().is_empty() && !u.get_running() => {
                    if !crate::engine::steam_session() { return shortcut::start(u); }
                    self.request_resume(u)?;
                }
                _ => {}
            }
            return Ok(());
        }
        if !u.get_startup_check().is_empty() && !matches!(id, "quit" | "min" | "max") {
            return Ok(());
        }
        if u.get_panel_recording() && !matches!(id, "panelrecord" | "paneldefault") && !id.starts_with("panelkey:") {
            u.set_panel_recording(false);
        }
        if u.get_panel_app() != 0 {
            // Any further editing action cancels the optional automatic
            // return, without cancelling the Steam request itself.
            self.return_after_apply = None;
            if id == "stay" { return Ok(()); }
            if game_panel::prompt_action(u,id) { return Ok(()); }
            if id.starts_with("nav:") || matches!(id,"game"|"global"|"mode"|"min"|"max"|"quit"|"register"|"open")
                || (id.starts_with("selectgame:") && id != format!("selectgame:{}",u.get_panel_app())) {
                return Ok(());
            }
        }
        if u.get_busy() {
            return Ok(());
        }
        let (k, v) = id.split_once(':').unwrap_or((id, ""));
        // The keyboard callback passes modifier bits instead of a mouse button.
        if matches!(k, "panelkey" | "paneldefault") && u.get_page() == 3 {
            if k == "panelkey" && !u.get_panel_recording() { return Ok(()); }
            u.set_panel_recording(false);
            game_panel::assign((k == "panelkey").then_some((v, mouse)))?;
            u.set_panel_conflict(false);
            return Ok(());
        }
        if u.get_timeline() && !matches!(k, "preview" | "lane" | "block" | "delaybase") {
            self.preview = None;
        }
        let n = v.parse::<i32>().unwrap_or_default();
        let j = n as usize;
        let row = u.get_selected() as usize;
        if mouse == 2 && !matches!(k, "block" | "layout" | "snapfile") {
            return Ok(());
        }
        let extra_button = k == "source" && matches!(v, "PS / HOME" | "左背键" | "右背键" | "截屏键");
        if mouse == 1
            && !extra_button
            && !matches!(
                k,
                "livepane"
                    | "snappane"
                    | "layout"
                    | "snapfile"
                    | "pick"
                    | "set"
                    | "sets"
                    | "pad"
                    | "row"
                    | "bind"
            )
        {
            return Ok(());
        }
        if !u.get_layout_loaded()
            && matches!(
                k,
                "sets" | "setmenu" | "set" | "pickdelete" | "fromset"
            )
        {
            return Ok(());
        }
        if self.ms_calib_open {
            // The same modal belongs to quick layout, the motion monitor and
            // MS settings. Closing it must leave the underlying page intact.
            match id {
                "escape" | "dismiss" | "cancelentry" | "msbtn:close_calib" => {
                    return self.ms_extra_action(u, "msbtn", "close_calib");
                }
                "msbtn:start_calib" | "msbtn:clear_calib" => return self.ms_extra_action(u, k, v),
                "min" | "max" | "quit" => {}
                _ => return Ok(()),
            }
        }
        if self.ms_reset.is_some() {
            match id {
                "escape" | "dismiss" | "cancelentry" => {
                    self.ms_reset = None;
                    return Ok(());
                }
                "msbtn:confirm_defaults" | "min" | "max" | "quit" => {}
                _ => return Ok(()),
            }
        }
        if matches!(k, "physicalpick" | "physicalpage") {
            return self.physical_action(u, state, k, v);
        }
        if id == "msbtn:open_calib" && self.edit.is_empty() && self.popup.is_empty()
            && (u.get_page() == motion_view::PAGE
                || (u.get_page() == 0 && u.get_input_name() == "陀螺仪" && !u.get_timeline()))
        {
            return self.ms_extra_action(u, k, v);
        }
        if k == "credit" && u.get_page() == credits::PAGE && self.popup.is_empty() && self.edit.is_empty() {
            return credits::activate(v);
        }
        if id == "idle_gyro" && u.get_page() == motion_view::PAGE
            && self.popup.is_empty() && self.edit.is_empty()
        {
            let on = !crate::motion_ms::idle_enabled();
            crate::motion_ms::save_idle_calibration(on)?;
            let text = if !on {
                "已关闭闲置校准，保留手动校准"
            } else if crate::motion_ms::output_bias_active() {
                "手动校准优先，清除偏移或重新连接后启用闲置校准"
            } else {
                "开启中转后，手柄静置 1 分钟自动校准一次，无需开始采样"
            };
            notify(u, 1, text);
            return Ok(());
        }
        if k == "scope" && u.get_page() == motion_view::PAGE && self.popup.is_empty() {
            if let Some(monitor) = &mut self.scope {
                monitor.action(u, v, self.scope_owner.clone());
            }
            return Ok(());
        }
        if k == "rumb" && u.get_page() == rumble::PAGE && self.popup.is_empty() {
            return self.rumble_action(u, k, v);
        }
        // A docked alternate leaves the physical controller and navigation live.
        if self.shift_docked() && self.edit.is_empty()
            && !matches!(k, "le" | "block" | "pageup" | "pagedown"
                | "escape" | "dismiss" | "ok" | "cancelentry")
        {
            self.clear_layout(u);
        }
        if self.hold_action(u,state,k,v)? { return Ok(()); }
        if self.overview_action(u,state,id)? { return Ok(()); }
        if self.shift_action(u,state,k,v)? { return Ok(()); }
        if k == "inline" {
            return self.inline_action(u, state, v);
        }
        if self.layout_event(u,state,k,v)? { return Ok(()); }
        if self.popup == "newlayout" {
            return self.template_action(u, state, k, v);
        }
        if k == "mousereturn" && !self.edit.is_empty() && self.edit_cmd == picker::MOUSE_POSITION {
            self.mouse_restore = match v {
                "on" => Some(true),
                "off" => Some(false),
                "unset" => None,
                _ => return Ok(()),
            };
            return Ok(());
        }
        if !self.edit.is_empty() && !matches!(k, "ok" | "escape" | "cancelentry" | "dismiss") {
            return Ok(());
        }
        if matches!(k, "rename" | "cloneset" | "newset" | "clearset" | "fromset") && !v.is_empty() {
            u.invoke_change_set(n);
        }
        let i = u.get_set_index() as usize;
        if k == "region-guide" {
            if self.edit.is_empty() && (self.popup == "group" && self.motion_advanced
                && motion::region_values(&state.borrow().profile, i, &self.group).is_some()
                || self.popup.is_empty() && self.inline.region())
            {
                self.guide.enabled = !self.guide.enabled;
                if !self.guide.enabled {
                    self.guide.hide();
                }
            }
            return Ok(());
        }
        if k == "savelabel" && self.commands_open() && self.edit.is_empty() {
            let entry = u.get_entry();
            let label = entry.trim();
            match self.key_mode {
                4 => self.rename_layout_binding(u, state, label)?,
                0 if u.get_selected() >= 0 => {
                    apply_change(u, state, i, |p| p.update_cmd(i, row, "renamecmd", label))?;
                    u.invoke_select_row(row as i32);
                }
                _ => return Err("请先选择要绑定的指令，再保存显示名".into()),
            }
            u.set_entry(label.into());
            u.set_status(if label.is_empty() { "已清除显示名" } else { "显示名已更新到当前布局" }.into());
            return Ok(());
        }
        let old = self.popup.clone();
        let ms_panel = old == "group" || (old.is_empty() && self.edit.is_empty() && self.inline.ms());
        let in_group_sync = old == "group"
            && matches!(
                k,
                "sync" | "savechanges" | "apply" | "retrylayout" | "undo" | "redo"
            );
        let return_gyro = u.get_input_name() == "陀螺仪"
            && (matches!(k, "gyrokey" | "gyrobehavior")
                || (self.group == "gyro"
                    && (in_group_sync
                        || matches!(
                            k,
                            "slide" | "mslide" | "mselect" | "option_to" | "resetgroup" | "ok"
                        ))));
        // Group settings redraw the editor. Keep the movement tab open on dismissal.
        let return_input = (in_group_sync
            || matches!(
                k,
                "slide" | "mslide" | "mselect" | "option_to" | "resetgroup"
            )
            || (k == "ok"
                && (self.edit_cmd.starts_with("numeric:")
                    || self.edit_cmd.starts_with("mnumber:"))))
        .then(|| u.get_input_name())
        .filter(|input| behavior::source(input) == Some(self.group.as_str()));
        if !in_group_sync
            && !(old == "props" && matches!(k, "sync" | "savechanges" | "apply" | "retrylayout"))
            && !matches!(
                k,
                "ok" | "cancelentry"
                    | "dismiss"
                    | "escape"
                    | "picktab"
                    | "cmdpage"
                    | "layercmd"
                    | "commandset"
                    | "listen"
                    | "picksearch"
                    | "key"
                    | "single"
                    | "special"
                    | "syscmd"
                    | "flag"
                    | "numeric"
                    | "mnav"
                    | "mlist"
                    | "mslide"
                    | "mvalue"
                    | "mselect"
                    | "mscurve"
                    | "msbtn"
                    | "pageup"
                    | "pagedown"
                    | "slide"
                    | "gyrokey"
                    | "gyrobehavior"
                    | "resetgroup"
                    | "timing"
                    | "renamecmd"
                    | "savelabel"
            )
        {
            self.popup.clear()
        }
        let submenu=matches!(old.as_str(),"linked"|"linkadd"|"linkremove");
        let virtual_child = (k=="qlink" && matches!(old.as_str(),"qbehavior"|"qlink"))
            || (old=="qlink" && matches!(k,"escape"|"dismiss"));
        if (k=="gamegroup" && old=="files") || (k=="qlink" && old=="qbehavior") {
            self.group_scroll=self.menu_scroll;
        }
        if virtual_child || (u.get_panel_app()==-1 && matches!(k,"linkadd"|"linkremove")) || k=="gamegroup" || (submenu && matches!(k,"files"|"linkadd"|"linkremove"|"linked"|"bindfile"|"unbindfile")) {
            // Keep the original toolbar anchor for both columns.
        } else if mouse == 1
            && matches!(k, "pick" | "layout" | "snapfile" | "livepane" | "snappane")
            && u.get_context_x() >= 0
            && u.get_context_y() >= 0
        {
            self.menu_xy = (u.get_context_x(), u.get_context_y());
        } else if let Some(t) = u.get_tiles().iter().find(|t| t.action == id) {
            self.menu_xy = (t.x, t.y + t.h)
        }
        let mut menu = String::new();
        if k == "pick" {
            self.check_layout_pick(u, j)?;
        } else if old == "filemenu" && matches!(k, "applyfile" | "openlayoutdir" | "trash") {
            self.check_layout_pick(u, self.copied.ok_or("请先选择布局")?)?;
        }
        let had_choice = !self.motion_choice.is_empty();
        if k != "mlist" && k != "mselect" {
            self.motion_choice.clear();
        }
        match k {
            "mnav" | "mlist" | "mslide" | "mvalue" | "mselect" if old == "group" => {
                self.motion_action(u, state, i, k, v)?
            }
            "msbtn" if ms_panel && matches!(v, "reset_defaults" | "confirm_defaults") => {
                self.ms_reset_action(u, &state.borrow().profile, v)?;
            }
            "mscurve" | "msbtn" if ms_panel => self.ms_extra_action(u, k, v)?,
            "pageup" | "pagedown" => {
                if self.edit.is_empty() && !self.ms_calib_open {
                    let dir = if k == "pageup" { -1 } else { 1 };
                    if self.inline_scrollable(u) {
                        let step = (self.inline.viewport().1 - 50).max(1);
                        self.inline.scroll_to(self.inline.pos() + dir * step);
                        return Ok(());
                    }
                    let page_step = (u.get_frame_h() - 120).max(240);
                    let max = match self.popup.as_str() {
                        "group" => {
                            self.motion_max(&state.borrow().profile, u)
                                .unwrap_or_else(|| {
                                    (advanced::controls(&self.group).len() as i32 * 74 + 510
                                        - u.get_frame_h())
                                    .max(0)
                                })
                        }
                        "props" => (1300 - u.get_frame_h()).max(0),
                        _ => 0,
                    };
                    if max > 0 {
                        self.menu_scroll = (self.menu_scroll + dir * page_step).clamp(0, max);
                    }
                }
            }
            "min" => {
                if let Some(monitor) = &mut self.scope {
                    monitor.stop(u);
                }
                u.window().set_minimized(true);
            }
            "max" => u.window().set_maximized(!u.window().is_maximized()),
            "quit" if crate::tray::enabled() => {
                if !crate::tray::hide(u) {
                    u.window().set_minimized(true);
                    notify(u, -1, "无法创建托盘图标，已最小化到任务栏");
                }
            }
            "quit" => unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                    GetActiveWindow(),
                    0x10,
                    0,
                    0,
                );
            },
            "escape" | "dismiss" | "cancelentry" => {
                if !self.edit.is_empty() {
                    self.edit.clear();
                    u.set_entry(if self.commands_open() { self.command_name.as_str() } else { "" }.into())
                } else if self.listen {
                    self.listen = false
                } else if k == "escape" && self.popup.is_empty() && self.inline.collapse_choice() {
                    // Close just the expanded choices, keeping the current control.
                } else if matches!(k, "escape" | "dismiss") && had_choice {
                    // Closed only the open dropdown menu inside group settings.
                } else if !self.popup.is_empty() {
                    self.removal = None;
                    self.popup.clear();
                    self.filter.clear();
                    self.key_mode = 0;
                } else if u.get_timeline() {
                    u.invoke_macro_action(1, 0);
                    self.scroll = 0
                } else if u.get_panel_app()!=0 && u.get_input_name().is_empty() {
                    u.set_panel_return(true);
                } else {
                    u.set_input_name("".into());
                    u.set_selected(-1);
                }
            }
            "output" if u.get_game_mode() => return Err("Steam 游戏模式使用 Steam 原生输入".into()),
            "output"
                if !u.get_running()
                    && !u.get_game_mode()
                    && !["SteamAppId", "SteamGameId"]
                        .iter()
                        .any(|k| std::env::var(k).is_ok_and(|v| !v.is_empty())) =>
            {
                shortcut::start(u)?
            }
            "register" => shortcut::start(u)?,
            "output" => {
                if u.get_stopping() {
                    return Ok(());
                }
                if u.get_running() {
                    self.stop_mapping(u);
                } else {
                    self.request_resume(u)?;
                }
            }
            "skin" => {
                if !u.get_game_mode() {
                    u.invoke_change_mode(n);
                }
            }
            "psmodels" => {
                if !u.get_game_mode() {
                    menu = "psmodels".into();
                }
            }
            "psmodel" if old == "psmodels" => {
                if u.get_game_mode() {
                    return Ok(());
                }
                if u.get_stopping() || self.pending_mode.get().is_some() {
                    return Err("手柄正在切换或停止，请稍后再选择型号".into());
                }
                {
                    let ed = state.borrow();
                    if u.get_dirty() || ed.sync_blocked || ed.profile.text != ed.base {
                        return Err("请先保存或撤销当前修改，再切换 PS 手柄型号".into());
                    }
                }
                ps_model::select(v)?;
                if u.get_mode() != 1 || crate::ps::changed(u.get_game_mode()) {
                    u.invoke_change_mode(1);
                }
            }
            "nsmodels" => {
                if !u.get_game_mode() {
                    menu = "nsmodels".into();
                }
            }
            "nsmodel" if old == "nsmodels" => {
                if u.get_game_mode() {
                    return Ok(());
                }
                if u.get_stopping() || self.pending_mode.get().is_some() {
                    return Err("手柄正在切换或停止，请稍后再选择型号".into());
                }
                {
                    let ed = state.borrow();
                    if u.get_dirty() || ed.sync_blocked || ed.profile.text != ed.base {
                        return Err("请先保存或撤销当前修改，再切换 NS 手柄型号".into());
                    }
                }
                ps_model::ns_select(v)?;
                if u.get_mode() != 2 || crate::ps::ns_changed(u.get_game_mode()) {
                    u.invoke_change_mode(2);
                }
            }
            "help" | "guide" | "guidegame" | "skiphelp" => {
                return self.guide_action(u, state, k, v);
            }
            "duplicatehelp" if u.get_page() == 1 => menu = k.into(),
            "lastissue" if !u.get_last_issue().is_empty() => {
                if u.get_notice_kind()<0 {u.set_notice("".into());}
                menu = k.into();
            }
            "clearissue" if old=="lastissue" => u.set_last_issue("".into()),
            "details" | "syncinfo" => menu = k.into(),
            "ackconflict" => {
                let mut ed=state.borrow_mut();
                ed.conflict = None;
                ed.describe_conflict(u);
                menu = "details".into();
            }
            "copyinfo" => {
                self.copy_details(u, v)?;
                if matches!(old.as_str(), "help" | "details" | "syncinfo" | "lastissue") { menu = old.clone(); }
            }
            "nav" => {
                u.set_page(n);
                self.scroll = 0;
                if n == 1 {
                    self.access.refresh()
                }
                if n == 2 {
                    u.invoke_refresh();
                    self.snapshots()
                }
                if n == 3 {
                    self.polling.refresh();
                }
                if n == 4 {
                    self.detect()
                }
            }
            "refresh" => {
                if u.get_page() == 1 {
                    self.access.refresh()
                }
                self.detect();
                u.invoke_refresh();
                self.snapshots()
            }
            "view" if n == 0 => {
                if n == 0 && state.borrow().profile.layer.is_some() {
                    u.invoke_change_set(0)
                }
                self.scroll = 0;
                self.filter.clear()
            }
            "gamegroup" if old=="files" || submenu => {
                let path=self.custom_games.get(j).ok_or("当前游戏或布局目录已变化，请重新选择")?;
                self.group_exe=game_panel::normalized(path);
                menu="linked".into();
            }
            "linked" | "linkadd" | "linkremove" => menu=k.into(),
            "bindfile" | "unbindfile" | "usegroup" => {
                self.group_action(u,state,k,j)?;
                if k!="usegroup" {menu=if u.get_panel_app()==-1 {"files"} else {"linked"}.into();}
            }
            "files" => {
                if u.get_panel_app()==-1 { self.group_exe=self.overlay_exe.clone(); }
                self.request_files(u);
                // Page indices are keyed by the catalog model and scope.
                // Only a row drawn in this opening may be activated.
                self.visible_files.get_mut().rows.clear();
                menu = k.into()
            }
            "mode" => {
                if self.background_scan {self.request_files(u);}
                else {self.running_games=catalog::running_games();}
                menu = k.into();
            }
            "gyroopts" | "actkind" | "vmbind" | "fromset" => menu = k.into(),
            "sets" => {
                self.context_set = None;
                menu = if mouse == 1 { "setmenu" } else { "sets" }.into()
            }
            "selectgame" | "game" | "global" => {
                if u.get_stopping() || self.pending_mode.get().is_some() {
                    return Err("正在切换或释放手柄，请稍后再切换工作模式".into());
                }
                let unsaved = {
                    let ed = state.borrow();
                    ed.saved != ed.profile.text
                };
                if u.get_dirty() || u.get_timeline() || unsaved {
                    return Err("请先保存、另存或撤销当前布局的修改".into());
                }
                let game = k != "global";
                if !game {
                    crate::engine::confirm_release_for_retry(u)?;
                }
                let target = match k {
                    "selectgame" => Some(
                        v.parse::<u32>()
                            .ok()
                            .filter(|id| *id > 0)
                            .ok_or("无效的游戏编号")?,
                    ),
                    "game" if !u.get_game_mode() => Some(0),
                    _ => None,
                };
                let prior = target.map(|_| catalog::selected_game().unwrap_or(0));
                if let Some(id) = target {
                    catalog::select_game(id)?;
                }
                let load = || {
                    if game { u.set_paused_device(-1); u.set_paused_input(-1); }
                    if game && u.get_paused() {
                        MAPPING_REQUESTED.set(true);
                        crate::hid::winusb::stop_input(false);
                        u.set_paused(false);
                        std::thread::spawn(|| {
                            let _ = crate::steam::output_gate(false);
                        });
                    }
                    if let Some(id) = target
                        && id != 0
                        && !catalog::still_selected(id)
                    {
                        return Err("所选游戏已退出，请重新选择正在运行的游戏。".into());
                    }
                    load_mode(
                        u,
                        &mut state.borrow_mut(),
                        &mut self.live.borrow_mut(),
                        game,
                    )
                };
                if let Err(e) = load() {
                    if let Some(id) = prior {
                        let _ = catalog::select_game(id);
                    }
                    return Err(e);
                }
                if game {
                    if u.get_running() && !u.get_stopping() {
                        u.invoke_toggle();
                    }
                    self.access.enter_game_mode(u);
                }
                remember(u, "GameMode", game);
                if k == "global" && crate::engine::steam_session() {
                    let shielding = self.access.enter_global_mode(u);
                    if !shielding && !u.get_running() {
                        u.set_paused(false);
                        if !crate::hid::mapped::source_bridge() {
                            self.prepare_access(u);
                        }
                        u.invoke_toggle();
                        let weak = u.as_weak();
                        std::thread::spawn(move || {
                            if let Err(e) = crate::steam::output_gate(false) {
                                let _ = weak.upgrade_in_event_loop(move |u| {
                                    notify(&u, -1, format!("恢复 Steam 输入状态未确认 · {e}"));
                                });
                            }
                        });
                    }
                }
            }
            "create" => self.open_template_dialog(u)?,
            "undo" | "redo" if !u.get_timeline() => {
                // A revision redraw clears the input. Keep a scrolled sidebar only
                // if the same action set and behavior are still being edited.
                let keep = (old.is_empty() && self.inline.viewport().1 > 0)
                    .then(|| {
                        let set = state.borrow().profile.sets.get(i)?.id.clone();
                        Some((set, u.get_gyro(), layout_editor::Selection::read(u)))
                    })
                    .flatten();
                if k == "undo" {
                    if !state.borrow().history.is_empty() {
                        u.invoke_undo();
                    }
                } else {
                    let mut e = state.borrow_mut();
                    if e.restore_revision(true)? {
                        e.persist_delays(u);
                        e.draw(u, i);
                        u.set_status("已重做".into());
                    }
                }
                if let Some((set, gyro, selection)) = keep
                    && u.get_input_name().is_empty()
                    && u.get_set_index() as usize == i
                    && (self.inline.group() != "gyro" || u.get_gyro() == gyro)
                {
                    let same = {
                        let e = state.borrow();
                        e.profile.sets.get(i).is_some_and(|s| s.id == set)
                            && e.profile.quick_mode(i, self.inline.group()) == self.inline.quick
                    };
                    if same {
                        selection.restore(u);
                    }
                }
            }
            "retrylayout" => {
                let mut ed = state.borrow_mut();
                let path = ed.path.clone().ok_or("请先选择布局")?;
                if ed.profile.text != ed.base
                    || !catalog::is_current_layout(&path, u.get_game_mode())
                    || std::fs::read_to_string(&path).ok().as_ref() != Some(&ed.base)
                {
                    return Err("布局已改变，请先检查并保存当前配置".into());
                }
                if self.live.borrow().editing_in_steam() {
                    return Err("请先在 Steam 完成编辑".into());
                }
                ed.sync_blocked = false;
                self.live.borrow_mut().send(u, &path, ed.version);
            }
            "sync" => u.invoke_sync_toggle(),
            "open" => {
                let version = state.borrow().version;
                u.invoke_open_file();
                if state.borrow().version != version {
                    self.live.borrow_mut().cancel();
                    u.set_sync_result(0);
                }
            }
            "pick" if mouse == 1 => {
                self.copied = Some(j);
                menu = "filemenu".into()
            }
            "openlayoutdir" | "reveal" | "revealbackup" => {
                let index = self.copied.ok_or("请先选择布局")?;
                let path = if k == "revealbackup" {
                    self.snapshot_files.get(index).ok_or("快照已改变")?.clone()
                } else {
                    self.layout_path(index)?
                };
                open(path.parent().ok_or("布局目录不存在")?)?;
            }
            "pick" => self.pick_layout(u, state, LayoutChoice::Apply(j))?,
            "import" => self.pick_layout(u, state, LayoutChoice::Import)?,
            "applyfile" => self.pick_layout(
                u,
                state,
                LayoutChoice::Apply(self.copied.ok_or("请选择布局")?),
            )?,
            "trash" if matches!(old.as_str(), "onefile" | "copy" | "filemenu") => {
                self.stage_removal(old == "onefile")?;
                menu = "confirmremove".into();
            }
            "confirmdelete" if old == "confirmremove" => {
                match self.removal.take().ok_or("请重新选择要删除的项目")? {
                    Removal::File { plan, snapshot } => {
                        self.trash_layout(u, state, plan, snapshot.as_deref())?
                    }
                    Removal::Set { id, name, version } => {
                        let mut ed = state.borrow_mut();
                        if ed.version != version {
                            return Err("布局已改变，请重新选择操作集".into());
                        }
                        let target = ed
                            .profile
                            .sets
                            .iter()
                            .position(|s| s.id == id)
                            .ok_or("操作集已改变")?;
                        let next = ed.profile.manage_set(target, 2, "")?;
                        let index = if i == target {
                            0
                        } else {
                            i - usize::from(target < i)
                        };
                        ed.apply(u, index, Ok(next), "已删除操作集");
                        notify(u, 1, format!("已删除操作集「{name}」 · 可按 Ctrl+Z 撤销"));
                    }
                }
            }
            "save" => u.invoke_save(),
            "savechanges" | "apply" | "applyreturn" => {
                let back = k == "applyreturn";
                if back && (u.get_panel_app()==0 || u.get_timeline() || document::copy_only(u)
                    || u.get_target_mode() >= 0 || self.live.borrow().pending_write()
                    || (u.get_game_mode() && u.get_panel_app()!=u.get_layout_game_id())) {
                    return Err("请先核对当前布局并等待上一次操作结束".into());
                }
                let apply = k != "savechanges";
                if !apply && self.live.borrow().pending_write() {
                    return Err("正在提交布局，请稍后再保存".into());
                }
                if u.get_timeline() {
                    u.invoke_macro_action(2, 0)
                } else if state.borrow().path.is_none() {
                    u.invoke_save()
                } else {
                    let mut e = state.borrow_mut();
                    if !self.settings.confirm_before_save()
                        || ask(&format!(
                            "是否将更改保存到 {}？首次保存前将自动备份原文件。",
                            u.get_file()
                        ))
                    {
                        if u.get_game_mode()
                            && u.get_layout_game_id()
                                != catalog::selected_game().unwrap_or(0) as i32
                        {
                            return Err("原游戏已退出，请另存布局副本".into());
                        }
                        if self.live.borrow().editing_in_steam() {
                            return Err("请先在 Steam 完成编辑，再保存 Studio 草稿".into());
                        }
                        let change = catalog::save_family(
                            &mut e,
                            u.get_game_mode(),
                            u.get_mode(),
                            &self.settings.backup().join("session"),
                        ).inspect_err(|_| e.describe(u))?;
                        let protected = e.persist_delays(u);
                        u.invoke_refresh();
                        if matches!(change, crate::sync::Change::Read) {
                            if !u.get_syncing() || !u.get_extended_sequences() { e.delays.cancel(); }
                            self.live.borrow_mut().cancel();
                            u.set_sync_result(0);
                            u.set_status("已加载磁盘上的更新版本，未向 Steam 回写".into());
                        } else if apply {
                            u.set_status("文件已保存，正在请求 Steam 应用布局".into());
                        } else {
                            self.live.borrow_mut().cancel();
                            u.set_sync_result(0);
                            u.set_status("已保存到本地，未向 Steam 请求应用".into());
                            if protected { notify(u, 1, format!("{} · {}",
                                u.get_file(), crate::i18n::tr("文件已保存，本次未提交到 Steam"))); }
                        }
                        if matches!(change, crate::sync::Change::Read) {
                            e.draw_external(u,i);
                        } else {
                            e.draw(u,i);
                            // Clear the previous target's badge before dispatching.
                            if apply && let Some(p) = &e.path {
                                self.live.borrow_mut().send(u, p, e.version);
                                if back && u.get_sync_result() == 2 {
                                    self.return_after_apply = Some(game_panel::PendingReturn::new(u, e.version));
                                }
                            }
                        }
                    }
                }
            }
            "reload" | "revert" => {
                let mut e = state.borrow_mut();
                let warning = format!("{} «{}»\n\n{}", crate::i18n::tr("重新载入布局"), u.get_file(),
                    crate::i18n::tr("当前布局未写回原件的修改将被丢弃。已有的导出副本不受影响。是否继续？"));
                if !(u.get_dirty() || u.get_document_changed()) || ask(&warning)
                {
                    if let Some(path) = e.path.as_ref() {
                        *e = Editor::load(path)?
                    } else {
                        e.profile = Profile::parse(e.saved.clone())?;
                        e.history.clear();
                        e.redo.clear();
                        e.version = version();
                        e.edited_at = Some(std::time::SystemTime::now());
                    }
                    self.live.borrow_mut().cancel();
                    e.draw(u, i);
                    u.set_sync_result(0);
                    u.set_status("已重新载入布局，未提交到 Steam".into());
                }
            }
            "qcenter" => u.invoke_hot("中触控板".into()),
            "qpad" => u.invoke_hot("左触控板".into()),
            "qbind" | "qdevice" | "qbehavior" | "qinput"
            | "qvalue" | "qnew" | "qlink"
            | "qunlink" | "qlinkto" | "qslot" | "qadd" | "qremove" => {
                self.behavior_action(u, state, k, v, j, &mut menu)?
            }
            "pad" => {
                let name = NAMES[j];
                if j >= stick::FIRST
                    && let Some(g) = behavior::source(name)
                {
                    let mode = state.borrow().profile.quick_mode(i, g).unwrap_or_default();
                    u.invoke_hot(behavior::selection(g, &mode, name).into());
                } else {
                    u.invoke_hot(name.into());
                }
                if mouse == 1 && behavior::source(name).is_none() {
                    menu = "picker".into();
                }
            }
            "source" | "newcmd" => {
                u.invoke_hot(v.into());
                if mouse == 1 && extra_button {
                    menu = "picker".into();
                }
                if k == "newcmd" {
                    u.set_selected(-1);
                    menu = "picker".into()
                }
            }
            "row" | "props" | "bind" => {
                u.invoke_select_row(n);
                if mouse == 1 || k == "props" {
                    menu = "props".into()
                } else if k == "bind" {
                    menu = "picker".into()
                }
            }
            "chord" => menu = k.into(),
            "modifier" => {
                let Some(&(button, _)) = CHORD.get(j) else { return Ok(()) };
                self.modifier = j;
                if u.get_trigger_index() == 5 && u.get_selected() >= 0 {
                    apply_change(u, state, i, |p| {
                        p.write_setting(i, row, "", "chord_button", button)
                    })?;
                    u.invoke_select_row(row as i32)
                }
            }
            "trig" => {
                u.invoke_choose_trigger(n);
                if n == 5 {
                    self.modifier = chord_key(&state.borrow().profile, i, u.get_selected() as usize)
                        .and_then(|s| CHORD.iter().position(|c| s.eq_ignore_ascii_case(c.0)))
                        .unwrap_or(if u.get_input_name() == "左肩键" {
                            1
                        } else {
                            0
                        });
                }
            }
            "keys" => u.invoke_switch_tab(n),
            "listen" => self.listen = !self.listen,
            "closequick" => {
                u.set_input_name("".into());
                u.set_selected(-1);
                self.listen = false
            }
            "clear" => {
                let name = u.get_input_name();
                let trigger = u.get_trigger_index();
                let version = state.borrow().version;
                u.invoke_clear();
                if state.borrow().version != version {
                    notify(u, 0, "已清除这条绑定。按 Ctrl+Z 可撤销，其他按法不变。");
                }
                u.set_input_name(name);
                u.invoke_choose_trigger(trigger.clamp(0, 5))
            }
            "extra" => {
                if u.get_input_name().is_empty() {
                    return Err("请先选择按键".into());
                }
                u.set_selected(-1);
                menu = "picker".into()
            }
            "qsystem" | "pair" if !u.get_timeline() && !u.get_input_name().is_empty() => {
                self.listen = false;
                self.key_mode = 0;
                self.sub = if k == "pair" { 4 } else { 5 };
                self.popup = "picker".into();
                self.command_page = 0;
                self.filter.clear();
                u.set_entry("".into());
            }
            "syscmd" if old == "picker" => {
                let (label, cmd) = v.parse::<usize>().ok()
                    .and_then(|index| picker::system_view().nth(index))
                    .ok_or("无效的系统或视角指令")?;
                if cmd == picker::PLAYER_NUMBER {
                    let current = if self.key_mode == 4 {
                        self.layout.as_ref().and_then(|editor| {
                            picker::player_number(editor.pick_text.split(',').next()?)
                        })
                    } else if !u.get_timeline() && self.key_mode != 3 && u.get_selected() >= 0 {
                        picker::player_number(&state.borrow().profile.command_label(i, row).0)
                    } else { None };
                    self.listen = false;
                    self.prompt(u, cmd, "选择 1 至 4 号玩家", &current.unwrap_or(1).to_string());
                } else if let Some(kind) = picker::camera_index(cmd) {
                    // A repeated pick must not strip a configured angle, duration or
                    // direction. Brand new quick mappings retain the old shortcut.
                    let previous = if self.key_mode == 4 {
                        self.layout.as_ref().map(|editor| editor.pick_text.to_string())
                    } else if !u.get_timeline() && self.key_mode != 3 && u.get_selected() >= 0 {
                        Some(state.borrow().profile.command_label(i, row).0.to_string())
                    } else { None };
                    let value = previous.as_deref().and_then(|s| s.split(',').next())
                        .map(str::trim).filter(|s| picker::camera_index(s) == Some(kind))
                        .unwrap_or(cmd);
                    self.assign(u, state, label, value)?
                } else {
                    self.assign(u, state, label, cmd)?
                }
            }
            "picker" => menu = k.into(),
            "picktab" if (old == "picker" || u.get_timeline()) && (j < 6 || j == 6 && u.get_timeline()) => {
                if old != "picker" {
                    self.key_mode = 0;
                    u.set_entry("".into());
                }
                self.popup = "picker".into();
                self.listen = false;
                self.sub = j;
                self.command_page = 0;
                self.filter.clear()
            }
            "cmdpage" if old == "picker" => {
                self.command_page = if v == "next" { self.command_page.saturating_add(1) }
                    else { self.command_page.saturating_sub(1) };
            }
            "commandset" if old == "picker" && self.sub == 4 => {
                let id = {
                    let e = state.borrow();
                    e.profile.sets.get(j).filter(|_| j < e.profile.base_set_count())
                        .and_then(|s| s.id.parse::<u32>().ok()).and_then(|n| n.checked_add(1))
                        .ok_or("操作集已变化，请重新选择")?
                };
                let flags = if self.key_mode == 4 { "0 0" } else { "1 1" };
                self.assign(u, state, "切换操作集", &format!("controller_action CHANGE_PRESET {id} {flags}"))?;
            }
            "layercmd" if old == "picker" && self.sub == 4 && self.key_mode != 4 => {
                let (which, id) = v.split_once(':').ok_or("无效指令")?;
                let index = which.parse::<usize>().ok().filter(|n| (4..=6).contains(n)).ok_or("无效指令")?;
                {
                    let e = state.borrow();
                    let p = &e.profile;
                    let parent = p.sets.get(i).ok_or("操作集已变化，请重新选择")?;
                    if !p.layers(&parent.id).iter().any(|(key,_)|key==id) {return Err("操作集层已变化，请重新选择".into());}
                }
                let (label,cmd,..) = picker::TABS[4][index];
                let target = id.parse::<u32>().ok().and_then(|n|n.checked_add(1)).ok_or("编号溢出")?;
                self.assign(u, state, label, &format!("{cmd} {target}"))?;
            }
            "picksearch" | "search" => self.prompt(u, k, "搜索按键或指令", &self.filter.clone()),
            "key" => {
                let (label, cmd) = all_choices(output_mode(u))
                    .get(j)
                    .cloned()
                    .ok_or("无效指令")?;
                self.assign(u, state, &label, &cmd)?
            }
            "mousecoord" if !u.get_timeline() && u.get_category() == 1 => {
                let &(label, cmd, ..) = picker::MOUSE_MOTIONS.get(j).ok_or("无效鼠标指令")?;
                self.prompt_mouse(u, state, label, cmd);
            }
            "special" => {
                let &(label, cmd, ..) = picker::TABS.get(self.sub)
                    .and_then(|tab| tab.get(j))
                    .ok_or("无效指令")?;
                match (self.sub, j) {
                    (3, _) if matches!(cmd, picker::MOUSE_POSITION | picker::MOUSE_DELTA) => {
                        self.prompt_mouse(u, state, label, cmd)
                    }
                    (4, 7) if state.borrow().profile.layer.is_some() => self.assign(u,state,label,cmd)?,
                    (4, _) => return Err("请先选择操作集".into()),
                    _ => self.assign(u, state, label, cmd)?,
                }
            }
            "single" => {
                let target = state.borrow().profile.sets[j]
                    .id
                    .parse::<u32>()
                    .map_err(|_| "操作集编号无效")?
                    .checked_add(1)
                    .ok_or("编号超出范围")?;
                self.assign(
                    u,
                    state,
                    "切换操作集",
                    &format!("controller_action CHANGE_PRESET {target} 0 0"),
                )?
            }

            "quickgyro" | "gyro" => {
                u.set_input_name("陀螺仪".into());
                u.set_selected(-1);
            }
            "sensor" => u.set_passthrough(!u.get_passthrough()),
            "gyrokey" | "gyrobehavior"
                if u.get_gyro() > 0
                    && (u.get_input_name() == "陀螺仪"
                        || (old == "group" && self.group == "gyro")) =>
            {
                apply_change(u, state, i, |p| {
                    if k == "gyrokey" {
                        gyro::edit(p, i, gyro::source(u), v)
                    } else if matches!(v, "0" | "1" | "2") {
                        p.write_setting(i, 0, "gyro", "gyro_button_invert", v)
                    } else {
                        Err("无效的陀螺仪启动行为".into())
                    }
                })?;
            }
            "gyrodir" if u.get_gyro() == 6 => u.invoke_hot(format!("陀螺仪{v}").into()),
            "gmode" => {
                let quick = u.get_input_name() == "陀螺仪";
                u.invoke_gyro_mode(n);
                if quick && n == 6 && u.get_gyro() == 6 {
                    u.invoke_hot("陀螺仪上".into());
                } else if quick {
                    u.set_input_name("陀螺仪".into());
                    u.set_selected(-1);
                }
            }
            "pairto" => u.invoke_pair(n),
            "unpair" => apply_change(u, state, i, |p| p.unpair(i, &u.get_input_name()))?,
            "layer" => {
                let mut e = state.borrow_mut();
                e.profile = Profile::parse_selected(e.profile.text.clone(), Some(v))?;
                e.draw(u, e.profile.sets.len() - 1);
                self.scroll = 0;
                u.set_status("正在编辑操作集层".into())
            }
            "set" | "setmenu" => {
                if mouse == 1 || k == "setmenu" {
                    self.context_set = if v.is_empty() { None } else { Some(j) };
                    menu = "setmenu".into()
                } else if !v.is_empty() {
                    u.invoke_change_set(n);
                }
                self.scroll = 0;
            }
            "pickdelete" => menu = k.into(),
            "rename" => self.prompt(u, k, "重命名操作集", &state.borrow().profile.sets[i].title),
            "newset" | "cloneset" | "addlayer" => {
                if state.borrow().profile.layer.is_some() {
                    return Err("请先选择主操作集".into());
                }
                if k == "addlayer" {
                    u.invoke_change_set(n)
                }
                self.prompt(
                    u,
                    k,
                    match k {
                        "cloneset" => "复制为新操作集",
                        "addlayer" => "添加操作集层",
                        _ => "新建空白操作集",
                    },
                    "",
                )
            }
            "resetpad" | "resetfps" => {
                let target = if v.is_empty() { i } else { j };
                let fps = k == "resetfps";
                let version = {
                    let ed = state.borrow();
                    if ed.profile.layer.is_some() {
                        return Err("请先退出操作集层编辑".into());
                    }
                    ed.profile.sets.get(target).ok_or("操作集不存在")?;
                    ed.version
                };
                let msg = if fps {
                    "将所选操作集重置为标准fps手柄（WASD 移动、鼠标瞄准）？原映射将被替换，可撤销。"
                } else {
                    "将所选操作集重置为默认手柄？原映射将被替换，可撤销。"
                };
                if ask(msg) {
                    if state.borrow().version != version {
                        return Err("布局已变化，请重试".into());
                    }
                    apply_change(u, state, target, |p| p.reset_bindings(target, fps))?;
                }
            }
            "clearset" => {
                if ask("是否清空当前操作集的所有按键映射？") {
                    apply_change(u, state, i, |p| p.clear_set(i))?
                }
            }
            "copyfrom" => {
                if ask("是否将所选操作集的映射复制到当前操作集？") {
                    apply_change(u, state, i, |p| p.copy_into(i, j))?
                }
            }
            "delset" => {
                let target = if v.is_empty() { i } else { j };
                let ed = state.borrow();
                let set = ed.profile.sets.get(target).ok_or("操作集不存在")?;
                if set.id == "0" || ed.profile.sets.len() < 2 {
                    return Err("请保留默认操作集".into());
                }
                if ed.profile.layer.is_some() {
                    return Err("请先退出操作集层编辑".into());
                }
                self.removal = Some(Removal::Set {
                    id: set.id.clone(),
                    name: set.title.clone(),
                    version: ed.version,
                });
                menu = "confirmremove".into();
            }
            "option" => {
                self.option = v.into();
                menu = k.into()
            }
            "groupmode" => {
                self.group = v.to_owned();
                menu = k.into()
            }
            "groupvalue" => {
                let (mode, _) = advanced::MODES.get(j).ok_or("不支持所选模式")?;
                apply_change(u, state, i, |p| {
                    p.write_setting(i, row, &self.group, "mode", mode)
                })?
            }
            "vibration" => menu = k.into(),
            "vibrate" => {
                apply_change(u, state, i, |p| {
                    p.write_setting(i, row, "", "haptic_intensity", v)
                })?;
                u.invoke_select_row(row as i32);
                menu = "props".into()
            }
            "option_to" => {
                apply_change(u, state, i, |p| {
                    p.write_setting(i, row, &self.group, &self.option, v)
                })?;
                menu = "group".into()
            }
            "group" | "advanced" => {
                self.motion_advanced = k == "advanced";
                self.group = v.to_owned();
                menu = "group".into()
            }
            "resetgroup" => apply_change(u, state, i, |p| {
                let mut q = Profile::parse(p.text.clone())?;
                for &(_, key, def, _) in advanced::controls(&self.group) {
                    q = q.write_setting(i, row, &self.group, key, &def.to_string())?
                }
                Ok(q)
            })?,
            "flag" => {
                let (key, explicit) = v
                    .split_once(':')
                    .map_or((v, None), |(key, val)| (key, Some(val)));
                let current = state.borrow().profile.command_flag(i, row, key);
                let value = explicit.unwrap_or(if current { "0" } else { "1" });
                apply_change(u, state, i, |p| p.write_setting(i, row, "", key, value))?;
                u.invoke_select_row(row as i32)
            }
            "rawtime" => {
                let (key, val) = v.split_once(':').ok_or("时间参数无效")?;
                apply_change(u, state, i, |p| p.write_setting(i, row, "", key, val))?;
                u.invoke_select_row(row as i32);
                self.popup = "props".into()
            }
            "slide" => {
                let (name, val) = v.split_once(':').ok_or("无效参数")?;
                if name.starts_with("ms_") {
                    let num = val.parse::<i32>().map_err(|_| "选项无效")?;
                    ms_gyro_ui::write_ms_value(name, num, self.ms_selected_pt)?;
                    u.set_status("已更新 MS 鼠标输出曲线".into());
                } else {
                    apply_change(u, state, i, |p| {
                        p.write_setting(i, row, &self.group, name, val)
                    })?
                }
            }
            "timing" | "numeric" => {
                let val = state.borrow().profile.read_setting(
                    i,
                    row,
                    if k == "timing" { "" } else { &self.group },
                    v,
                );
                self.prompt(
                    u,
                    id,
                    "修改设置",
                    &val.unwrap_or_else(|| advanced::bounds(v).2.to_string()),
                )
            }
            "changeact" => {
                apply_change(u, state, i, |p| {
                    let q = p.update_cmd(i, row, k, v)?;
                    if j == 5 && p.sets.get(i).and_then(|s| s.rows.get(row))
                        .is_none_or(|b| b.chord_mask.is_none()) {
                        let default = if u.get_input_name() == "左肩键" { 1 } else { 0 };
                        let key = chord_key(p, i, row).unwrap_or(CHORD[default].0);
                        q.write_setting(i, row, "", "chord_button", key)
                    } else {
                        Ok(q)
                    }
                })?;
                u.invoke_select_row(row as i32);
                menu = "props".into()
            }
            "savelabel" | "ok" if self.edit.is_empty() && self.popup == "props" => {
                let value = u.get_entry();
                apply_change(u, state, i, |p| {
                    p.update_cmd(i, row, "renamecmd", value.trim())
                })?;
                u.invoke_select_row(row as i32)
            }
            "renamecmd" => self.prompt(u, k, "重命名指令", ""),
            "macro" => {
                self.scroll = 0;
                u.invoke_macro_action(0, 0)
            }

            "laneflag" if u.get_timeline() => {
                let (lane, key) = v.split_once(':').ok_or("未指定序列")?;
                let lane = lane.parse::<usize>().map_err(|_| "无效序列")?;
                self.timeline.borrow_mut().toggle_lane_flag(lane, key)?;
                u.set_status(format!("已修改序列 {} 的指令设置，保存宏后生效", lane + 1).into());
            }
            "delayadd" => u.invoke_macro_action(3, 0),
            "delaybase" => self.prompt(u, k, "默认延迟（毫秒）", &u.get_delay()),
            "ma" => {
                u.invoke_macro_action(n, 0);
                if n == 1 || n == 2 {
                    self.scroll = 0
                }
            }
            "lane" => u.invoke_macro_action(7, n),
            "preview" => {
                self.preview = if self.preview.is_some() { None }
                    else { Some(macro_view::Preview::start(&self.timeline.borrow())?) };
            }
            "block" if mouse == 2 => {
                if let Some(s) = u.get_blocks().row_data(u.get_block() as usize) {
                    if let Some(ms) = s.strip_suffix(" ms") {
                        self.prompt(u, "ms", "修改延迟（毫秒）", ms)
                    } else {
                        self.key_mode = 1;
                        menu = "picker".into()
                    }
                }
            }
            "simul" => {
                let block = u.get_blocks().row_data(u.get_block() as usize);
                if !block.is_some_and(|s| !s.ends_with(" ms")) {
                    return Err("请选择一个按键块".into());
                }
                self.key_mode = 2;
                menu = "picker".into()
            }
            "newmenu" => {
                self.active = j;
                self.prompt(u, k, "新建虚拟菜单", ["径向菜单", "触摸菜单", "快捷栏"][j])
            }
            "menu" => self.selected_menu = j,
            "vmrename" => self.prompt(u, k, "重命名虚拟菜单", ""),
            "vmpick" => {
                self.key_mode = 3;
                self.selected_item = j;
                menu = "picker".into()
            }
            "vmdel" | "vmadd" | "vmremove" | "vmup" | "vmdown" | "vmto" => {
                if k != "vmdel" || ask("是否删除此菜单及其所有绑定？") {
                    apply_change(u, state, i, |p| {
                        p.virtual_edit(i, self.selected_menu, j, k, v)
                    })?;
                    if k == "vmdel" {
                        self.selected_menu = 0
                    }
                }
            }

            "folder" => {
                self.folder = n;
                self.current_scroll = 0;
                self.selected_current = None;
                if self.selected_backup.is_none() {
                    self.match_snapshot_game();
                }
            }
            "livepane" if mouse == 1 => menu = "pastelive".into(),
            "livepane" => {}
            "snappane" if mouse == 1 => menu = "pastesnap".into(),
            "snappane" => {}
            "snapgame" => menu = "snapgames".into(),
            "snapgroup" => self.choose_snapshot_game(j),
            "copylive" => self.copy_live_layout(u)?,
            "copysnap" => self.copy_snapshot_layout(u)?,
            "pastelive" => self.paste_into_live(u)?,
            "pastesnap" => self.paste_into_snapshot(u)?,
            "liveoptions" | "snapoptions" if u.get_page() == 2 => {
                if k == "liveoptions" {
                    if !self.current_indices(u).contains(&j) { return Err("列表已改变，请重新选择布局".into()); }
                    self.selected_current = Some(self.layout_path(j)?);
                    menu = "copy".into();
                } else {
                    if !self.snapshot_indices().contains(&j) { return Err("请重新选择快照文件".into()); }
                    self.selected_backup = Some(self.snapshot_files[j].clone());
                    menu = "onefile".into();
                }
                self.copied = Some(j);
            }
            "readbackup" if old == "onefile" && u.get_page() == 2 => {
                let i = self.copied.ok_or("请选择一份布局")?;
                self.pick_layout(u, state, LayoutChoice::Snapshot(i))?;
            }
            "history" if u.get_page() == 2 => {
                self.show_history();
                u.set_status(self.latest_manual_label().into());
            }
            "backupcurrent" | "backupone" if u.get_page() == 2 => {
                let path = if k == "backupone" && old == "copy" {
                    let i = self.copied.ok_or("请选择一份布局")?;
                    if !self.current_indices(u).contains(&i) { return Err("列表已改变，请重新选择布局".into()); }
                    self.layout_path(i)?
                } else {
                    if document::copy_only(u) { return Err("请先选择布局".into()); }
                    PathBuf::from(u.get_document_path().as_str())
                };
                if u.get_dirty() && Path::new(u.get_document_path().as_str()) == path
                    && !ask("备份磁盘上的已保存版本？当前未保存的修改将保留在编辑器中。") {
                    return Ok(());
                }
                let message = catalog::backup_layout(&path)?;
                self.show_history();
                u.set_status(message.into());
            }
            "layout" if mouse != 2 => {
                self.selected_current = Some(self.layout_path(j)?);
                if mouse == 1 {
                    self.copied = Some(j);
                    menu = "copy".into();
                }
            }
            "layout" => self.pick_layout(u, state, LayoutChoice::Open(j))?,
            "snapfile" if mouse != 2 => {
                if !self.snapshot_indices().contains(&j) {
                    return Err("请重新选择快照文件".into());
                }
                self.selected_backup = Some(self.snapshot_files[j].clone());
                if mouse == 1 {
                    self.copied = Some(j);
                    menu = "onefile".into();
                }
            }
            "snapfile" => self.pick_layout(u, state, LayoutChoice::Snapshot(j))?,
            "backup" => {
                u.invoke_manage(2);
                self.snapshots()
            }
            "snap" => self.select_snapshot(j),
            "snaplegacy" | "snapmanual" => self.show_legacy(k == "snaplegacy"),
            "snapup" | "snapdown" => {
                self.backup_lists
                    .scroll(u.get_frame_h(), j, if k == "snapup" { -1 } else { 1 });
            }
            "delsnap" => {
                if let Some(row) = self.snapshots.get(self.snap as usize)
                    && ask(&format!(
                        "是否归档「{}」？快照将移至备份目录下的 Archive 文件夹。",
                        row.label
                    ))
                {
                    let archived = row.dir.clone();
                    catalog::snapshot::archive_selected(
                        &self.settings.backup(),
                        self.checked_snapshot()?,
                    )?;
                    if matches!(&self.clipboard, Some(CopiedLayout::Snapshot { snap, .. }) if *snap == archived)
                    {
                        self.clipboard = None;
                    }
                    self.snapshots();
                    u.set_status("快照已归档".into());
                }
            }
            "restore" | "restoreone" | "restoreselected" if u.get_page() == 2 => {
                if !self.snapshot_files.is_empty() && self.snap >= 0 {
                    if u.get_dirty() || u.get_document_changed() || state.borrow().sync_blocked
                        || self.live.borrow().pending_write() || self.live.borrow().editing_in_steam() {
                        return Err("请先完成当前布局的编辑和同步".into());
                    }
                    let snap = self.checked_snapshot()?;
                    let dest = catalog::apps().ok_or("无法识别当前 Steam 账号")?;
                    let meta = catalog::snapshot::manifest(snap).ok_or("未找到有效快照清单")?;
                    let account = dest
                        .parent()
                        .and_then(Path::file_name)
                        .and_then(|s| s.to_str())
                        .ok_or("无法确认账号")?;
                    if meta["account"] != account || meta["files"] != self.snapshot_files.len() {
                        return Err("快照不完整或属于其他账号，未还原".into());
                    }
                    // Stage before the pre-restore backup can rotate the selected snapshot into Archive.
                    let files = if k != "restore" {
                        let chosen = self.selected_backup.as_deref().ok_or("请重新选择快照文件")?;
                        let index = self.snapshot_indices().into_iter()
                            .find(|&i| self.snapshot_files[i] == chosen).ok_or("快照已改变")?;
                        if k == "restoreone" && (old != "onefile" || self.copied != Some(index)) {
                            return Err("快照已改变".into());
                        }
                        std::slice::from_ref(&self.snapshot_files[index])
                    } else {
                        self.snapshot_files.as_slice()
                    };
                    let batch = catalog::stage_restore(snap, files, &dest)?;
                    let tr = crate::i18n::tr;
                    let (from, to) = if batch.len() == 1 { (files[0].as_path(), batch[0].0.as_path()) }
                        else { (snap, dest.as_path()) };
                    let confirm = format!("{}\n\n{}\n{}\n\n{}\n{}\n\n{}  {}\n{}",
                        tr("从备份恢复布局？"), tr("备份来源"), from.display(), tr("恢复到"), to.display(),
                        tr("布局数量"), batch.len(), tr("先备份当前配置，再覆盖同名文件。取消可保留现状。"));
                    if !ask(&confirm) { return Ok(()); }
                    if catalog::apps().as_deref() != Some(dest.as_path()) || self.checked_snapshot()? != snap {
                        return Err("快照或账号已改变，未还原".into());
                    }
                    catalog::backup_before_restore(&batch)?;
                    if catalog::apps().as_deref() != Some(dest.as_path()) {
                        return Err("快照或账号已改变，未还原".into());
                    }
                    let n = batch.len();
                    for (path, profile) in batch {
                        catalog::restore_file(
                            &path,
                            profile,
                            &self.settings.backup().join("session"),
                        )?
                    }
                    crate::motion_ms::reload_active_sidecar();
                    self.snapshots();
                    u.invoke_refresh();
                    u.set_status(format!("已还原 {n} 份布局").into())
                }
            }
            "manage" => {
                u.invoke_manage(n);
                self.settings.log = u.get_status().to_string()
            }
            "themes" if u.get_page()==3 => {
                if old != "themes" { menu = "themes".into(); }
            }
            "theme" if old=="themes" && u.get_page()==3 => {
                theme::select(u, v)?;
                u.set_status("主题已切换".into());
            }
            "languages" if u.get_page()==3 => {
                crate::i18n::reload(u);
                if old!="languages" { menu="languages".into(); }
            }
            "uilang" if old=="languages" && u.get_page()==3 => {
                crate::i18n::select(u,v)?;
                u.set_status("语言已切换".into());
            }
            "langdir" if u.get_page()==3 => {
                open(&crate::i18n::prepare_folder()?)?;
            }
            "customgames" if u.get_page() == 3 => {
                self.custom_first = 0;
                if old != "customgames" { menu = "customgames".into(); }
            }
            "links" if old == "customgames" && u.get_page() == 3 => {
                self.open_associations(v.parse().map_err(|_| "游戏列表已变化，请重新选择")?)?;
                menu = "associations".into();
            }
            "backgames" if old == "associations" && u.get_page() == 3 => menu = "customgames".into(),
            "linkprev" | "linknext" | "attach" | "detach" | "separate"
                if old == "associations" && u.get_page() == 3 =>
            {
                self.association_action(u, k, v);
                menu = "associations".into();
            }
            "gamepath" if old == "customgames" && u.get_page() == 3 => {
                if let Some(path) = v.parse::<usize>().ok().and_then(|i| self.custom_games.get(i)) {
                    use windows_sys::Win32::UI::WindowsAndMessaging::*;
                    let text: Vec<u16> = path.encode_utf16().chain([0]).collect();
                    let title = crate::dialog_title("完整路径");
                    unsafe { MessageBoxW(GetActiveWindow(), text.as_ptr(), title.as_ptr(), MB_OK); }
                }
                menu = "customgames".into();
            }
            "gameadd" | "gameremove" | "gameprev" | "gamenext" if old == "customgames" && u.get_page() == 3 => {
                let mut games = self.custom_games.clone();
                let size = game_panel::PAGE_SIZE;
                match k {
                    "gameadd" => {
                        if let Some(path) = crate::choose_file("exe", "游戏程序", "添加自定义游戏") {
                            let image = path.to_string_lossy().into_owned();
                            if !image.to_ascii_lowercase().ends_with(".exe") || !path.is_file() {
                                return Err("请选择游戏的 EXE 文件".into());
                            }
                            if !game_panel::listed(&games, &image) {
                                self.custom_first = (games.len() + 1).saturating_sub(size);
                                games.push(image);
                            }
                        }
                    }
                    "gameremove" => {
                        if let Ok(index) = v.parse::<usize>() && index < games.len()
                            && ask(&format!("{}\n\n{}", crate::i18n::tr("从自定义游戏列表移除该程序？不会删除文件。"), games[index])) {
                            games.remove(index);
                        }
                    }
                    "gameprev" => self.custom_first = self.custom_first.saturating_sub(size),
                    _ => self.custom_first += size,
                }
                if games != self.custom_games {
                    update_setting(&root().join("Data"), "GamePanelGames", serde_json::json!(games))?;
                    self.pages.clear();
                    self.custom_games = games;
                }
                self.custom_first = self.custom_first.min(self.custom_games.len().saturating_sub(size));
                menu = "customgames".into();
            }
            "panelscope" if u.get_page() == 3 => {
                if old != "panelscope" { menu = "panelscope".into(); }
            }
            "scopechoice" if old == "panelscope" && u.get_page() == 3 => {
                if let Ok(index @ 0..=1) = v.parse::<i32>() {
                    update_setting(&root().join("Data"), "GamePanelScope", index.into())?;
                    u.set_panel_scope(index);
                    u.set_panel_conflict(false);
                }
            }
            "panelrecord" if u.get_page() == 3 => {
                u.set_panel_recording(!u.get_panel_recording());
            }
            "gamepanel" if u.get_page()==3 => {
                let enabled=!u.get_panel_enabled();
                u.set_panel_enabled(enabled);
                remember(u,"GamePanel",enabled);
            }
            "extended_sequences" if u.get_page() == 3 && !u.get_timeline() => {
                let enabled = !u.get_extended_sequences();
                let mut ed = state.try_borrow_mut().map_err(|_| "布局正在更新，请稍后重试")?;
                let dir = self.fixture_settings.clone().unwrap_or_else(|| root().join("Data"));
                update_setting(&dir, "ExtendedSequences", enabled.into())?;
                // Neither turning the feature off nor turning it back on grants
                // permission to replay a truncation observed under the old policy.
                ed.delays.cancel();
                drop(ed);
                u.set_extended_sequences(enabled);
                u.set_status(if enabled {
                    "已允许所有布局编辑长延迟。Steam 可能限制实际时长。"
                } else {
                    "已暂停长延迟保护，原有延迟保持不变。"
                }.into());
            }
            "close_to_tray" if u.get_page() == 3 => {
                let enabled = !crate::tray::enabled();
                crate::tray::set(enabled);
                remember(u, "CloseToTray", enabled);
                self.last.clear();
            }
            "steam_polling" if u.get_page() == 3 => {
                self.polling.toggle()?;
            }
            "steam_polling_retry" if u.get_page() == 3 => {
                self.polling.retry();
            }
            "discardprefs" if u.get_page()==3 && self.settings.changed() => {
                if ask("放弃尚未保存的路径、备份数量和保存确认修改？立即生效的选项将保留。") {
                    self.settings.discard_edits();
                }
            }
            "saveprefs" => {
                self.settings.save()?;
                self.polling.refresh();
                self.detect();
                u.invoke_refresh();
                match catalog::snapshot::enforce_retention(
                    &self.settings.backup(),
                    self.settings.keep,
                ) {
                    Ok(()) => u.set_status("设置已保存".into()),
                    Err(e) => notify(u, -1, format!("设置已保存，备份归档未完成 · {e}")),
                }
                self.snapshots();
            }
            "detect" => {
                self.settings.steam = catalog::detected()
                    .unwrap_or_default()
                    .display()
                    .to_string();
                self.detect()
            }
            "browse" => {
                if let Some(path) = browse() {
                    if v == "steamdir" {
                        if !Path::new(&path).join("steam.exe").is_file() {
                            return Err("未找到 Steam 客户端".into());
                        }
                        self.settings.steam = path
                    } else {
                        self.settings.dir = path
                    }
                }
            }
            "steamdir" | "backupdir" => {
                let a = k;
                self.prompt(
                    u,
                    a,
                    "输入目录路径",
                    &if a == "steamdir" {
                        self.settings.steam.clone()
                    } else {
                        self.settings.dir.clone()
                    },
                )
            }
            "retention" => self.prompt(u, k, "保留快照份数", &self.settings.keep.to_string()),
            "keep" => self.settings.keep = n,
            "confirm" => self.settings.confirm = !self.settings.confirm,
            "kbm_toggle" => {
                let next = !kbm_enabled();
                if next && !crate::engine::USB_KBM_CAPABLE {
                    return Err("当前内嵌引擎不提供 USB 键鼠接管，Steam 键鼠映射可直接使用。".into());
                }
                if next && kbm_block_real_enabled() {
                    crate::hid::kbm_guard::start_120s()?;
                    u.set_status(
                        "已开启 VIIPER 键鼠接管，真实键鼠已屏蔽 120 秒（到期自动恢复）".into(),
                    );
                } else {
                    crate::hid::kbm_guard::stop()?;
                    u.set_status(
                        if next {
                            "已开启 VIIPER 虚拟 USB 键鼠接管（重启输出后生效）"
                        } else {
                            "已关闭 VIIPER 虚拟 USB 键鼠接管并恢复真实键鼠"
                        }
                        .into(),
                    );
                }
                set_kbm_enabled(next);
            }
            "kbm_block_toggle" => {
                if crate::hid::kbm_guard::recovery_pending() {
                    crate::hid::kbm_guard::stop()?;
                    set_kbm_block_real_enabled(false);
                    u.set_status("已恢复真实键鼠".into());
                    return Ok(());
                }
                let next = !kbm_block_real_enabled();
                if next && !crate::engine::USB_KBM_CAPABLE {
                    return Err("没有可用的 USB 键鼠接管通道，已保留实体键鼠输入。".into());
                }
                if next && kbm_enabled() {
                    crate::hid::kbm_guard::start_120s()?;
                    u.set_status("已开启 120 秒真实键鼠屏蔽，倒计时结束后自动恢复".into());
                } else if !next {
                    crate::hid::kbm_guard::stop()?;
                    u.set_status("已关闭 120 秒真实键鼠屏蔽".into());
                }
                set_kbm_block_real_enabled(next);
            }
            "gyro_direct" if u.get_page() == 0 && !u.get_game_mode()
                && u.get_input_name() == "陀螺仪" =>
            {
                self.access.process(u, "accessrecover", &self.pending_mode, None)?;
            }
            "ms_gyro_toggle" => {
                let next = !crate::motion_ms::enabled();
                crate::motion_ms::persist_enabled_flag(next)
                    .map_err(|e| format!("本次选择已生效，但未能保存偏好 · {e}"))?;
                notify(u, 0, if next { "已开启 MS 鼠标输出曲线，保留 Steam 布局" } else { "已关闭 MS 鼠标输出曲线，保留曲线参数" });
            }
            "open_ms_gyro" => {
                if !crate::motion_ms::enabled() { return Ok(()); }
                if !u.get_layout_loaded() || i >= state.borrow().profile.sets.len() {
                    return Err("请先加载布局".into());
                }
                u.set_page(0);
                self.scroll = 0;
                self.menu_scroll = 0;
                u.set_input_name("陀螺仪".into());
                u.set_selected(-1);
                // Opening the settings must never switch an active gyro group.
                if matches!(state.borrow().profile.gyro(i), 1 | 2 | 3 | 5) {
                    self.motion_advanced = true;
                    self.group = "gyro".into();
                    menu = "group".into();
                } else {
                    notify(u, 0, "请先选择陀螺仪转鼠标、转摇杆视角、转视角或转摇杆偏移");
                }
            }
            "steamfolder" => open(Path::new(self.settings.active_steam()))?,
            "clearlog" => { self.settings.log.clear(); self.install_log.clear(); }
            "cef" => {
                if !self.flags[3]
                    && ask(
                        "是否为布局同步启用 Steam 远程调试？本应用将在 Steam 目录中创建调试标记文件。重启 Steam 后生效。",
                    )
                {
                    let dir = catalog::steam().ok_or("没有找到 Steam")?;
                    fs::File::create_new(dir.join(".cef-enable-remote-debugging"))
                        .map_err(|e| e.to_string())?;
                    self.detect()
                }
            }
            "install" | "installusbip" | "repairusbip" | "installhidhide" | "repairhidhide" => {
                if self.installer.is_none() {
                    self.detect();
                    if !self.flags[1] {
                        return Err("请重新解压完整的便携包".into());
                    }
                    let is_hidhide = matches!(k, "installhidhide" | "repairhidhide");
                    let state = self.driver_states[usize::from(is_hidhide)];
                    if state == crate::driver_status::State::Restart {
                        return Err(components::REBOOT_USBIP.into());
                    }
                    if state == crate::driver_status::State::Unknown {
                        return Err("无法确认驱动状态，请重新检测。".into());
                    }
                    let ready = state == crate::driver_status::State::Ready;
                    if !components::needs_driver(ready, k.starts_with("repair")) {
                        return Ok(());
                    }
                    if crate::hid::switcher::taking() || crate::hid::switcher::is_hidhide_only() || crate::hid::switcher::transitioning()
                        || crate::hid::switcher::restoring() || crate::hid::kbm_guard::remaining_secs() > 0
                    {
                        return Err("请先恢复直接访问并结束键鼠屏蔽，再安装驱动。".into());
                    }
                    let repair = k.starts_with("repair") || state == crate::driver_status::State::Incomplete;
                    let ok_confirm = if repair && !is_hidhide {
                        ask("重新安装 USB/IP 会暂时中断虚拟手柄连接，是否继续？")
                    } else if repair {
                        ask("修复 HidHide 时手柄可能短暂断开。继续吗？")
                    } else {
                        true
                    };
                    if ok_confirm {
                        self.installing_index = usize::from(is_hidhide);
                        self.installer = Some(std::thread::spawn(move || {
                            if is_hidhide {
                                install_hidhide()
                            } else {
                                install_usbip()
                            }
                        }));
                        self.settings.log = if is_hidhide {
                            "正在离线安装/重装 HidHide 屏蔽驱动，请按系统提示确认。".into()
                        } else {
                            "正在离线安装/重装 USB/IP 虚拟总线驱动，请按系统提示确认。".into()
                        };
                    }
                }
            }
            "accessenable" | "accessrelease" | "accessrefresh" | "accessusb" | "accessrestore"
            | "accesssource" | "accesshidhide" | "accessrecover" | "accessforget" | "accessreconnect"
                if u.get_page() == 1 =>
            {
                let snapshot = if k == "accessusb" {
                    let editor = state.borrow();
                    editor.path.as_ref().map(|_| editor.profile.text.clone())
                } else {
                    None
                };
                self.access
                    .process(u, k, &self.pending_mode, snapshot.as_deref())?;
            }
            "ok" if !self.edit.is_empty() => {
                let cmd = self.edit_cmd.clone();
                let raw = u.get_entry();
                let value = raw.trim();
                let (cmd, param) = cmd.split_once(':').unwrap_or((&cmd, ""));
                if value.is_empty() && !matches!(cmd, "renamecmd" | "picksearch" | "search") {
                    return Err("请输入内容".into());
                }
                let num = || {
                    value
                        .parse::<i32>()
                        .ok()
                        .filter(|n| *n >= 0)
                        .ok_or("请输入非负整数")
                };
                match cmd {
                    picker::PLAYER_NUMBER => {
                        let player = num()?;
                        if !(1..=4).contains(&player) {
                            return Err("选择 1 至 4 号玩家".into());
                        }
                        self.assign(u, state, "更改玩家位置", &format!("{cmd} {player}"))?
                    }
                    picker::MOUSE_POSITION | picker::MOUSE_DELTA => {
                        let (x, y) = picker::mouse_pair(value)?;
                        let binding = picker::mouse_command(cmd, x, y, self.mouse_restore);
                        self.assign(u, state, "鼠标移动", &binding)?
                    }
                    "rename" => apply_change(u, state, i, |p| p.manage_set(i, 0, value))?,
                    "newset" | "cloneset" => {
                        let target = state.borrow().profile.sets.len();
                        apply_change(u, state, target, |p| {
                            let q = p.manage_set(i, 1, value)?;
                            if cmd == "newset" {
                                q.clear_set(target)
                            } else {
                                Ok(q)
                            }
                        })?
                    }
                    "addlayer" => apply_change(u, state, i, |p| p.add_layer(i, value))?,
                    "inumber" => self.inline_action(u, state, &format!("commit:{param}:{value}"))?,
                    "mnumber" => {
                        self.motion_action(u, state, i, cmd, &format!("{param}:{value}"))?
                    }
                    "timing" | "numeric" => {
                        let g = if cmd == "timing" { "" } else { &self.group };
                        let (min, max, _) = if g.is_empty() {
                            advanced::timing_bounds(param, u.get_trigger_index() == 1)
                        } else {
                            (
                                0,
                                advanced::controls(g)
                                    .iter()
                                    .find(|(_, k, _, _)| *k == param)
                                    .map_or(1000, |c| c.3),
                                0,
                            )
                        };
                        if !(min..=max).contains(&num()?) {
                            return Err(format!("请输入 {min}–{max} 之间的整数"));
                        }
                        apply_change(u, state, i, |p| p.write_setting(i, row, g, param, value))?;
                        if g.is_empty() {
                            u.invoke_select_row(row as i32)
                        }
                    }
                    "renamecmd" => {
                        apply_change(u, state, i, |p| p.update_cmd(i, row, cmd, value))?;
                        u.invoke_select_row(row as i32)
                    }
                    "search" | "picksearch" => {
                        self.filter = value.into();
                        self.command_page = 0;
                        if cmd == "search" { self.scroll = 0; }
                    }
                    "ms" | "delaybase" => {
                        let t = self.timeline.borrow().delay_ms(value)? as i32;
                        if cmd == "ms" {
                            u.invoke_macro_action(9, t)
                        } else {
                            u.set_delay(t.to_string().into())
                        }
                    }
                    "qnew" => self.quick_menu(u, state, i, value)?,
                    "newmenu" | "vmrename" => {
                        let idx = if cmd == "newmenu" {
                            self.active
                        } else {
                            self.selected_menu
                        };
                        apply_change(u, state, i, |p| p.virtual_edit(i, idx, 0, cmd, value))?;
                        if cmd == "newmenu" {
                            self.selected_menu =
                                state.borrow().profile.menus().len().saturating_sub(1)
                        }
                    }
                    "retention" => self.settings.keep = num()?.clamp(1, 100),
                    "steamdir" => {
                        if !Path::new(value).join("steam.exe").is_file() {
                            return Err("所选目录中未找到 Steam.exe".into());
                        }
                        self.settings.steam = value.into()
                    }
                    "backupdir" => {
                        if !Path::new(value).is_absolute() {
                            return Err("请输入完整的文件夹路径".into());
                        }
                        self.settings.dir = value.into()
                    }
                    _ => {}
                }
                self.edit.clear();
                u.set_entry(if self.commands_open() { self.command_name.as_str() } else { "" }.into())
            }
            _ => {}
        }
        if return_gyro {
            u.set_input_name("陀螺仪".into());
            u.set_selected(-1);
        }
        if let Some(input) = return_input
            && u.get_input_name().is_empty()
        {
            u.invoke_hot(input);
        }
        if (menu == "props" || self.popup == "props")
            && self.edit.is_empty()
            && u.get_selected() >= 0
        {
            let e = state.borrow();
            let (_, label) = e.profile.command_label(i, u.get_selected() as usize);
            u.set_entry(label.into())
        }
        if old=="qlink" && matches!(k,"escape"|"dismiss"|"qlink") {
            menu="qbehavior".into();
        }
        if !menu.is_empty() {
            if menu == "picker" {
                self.sub = if u.get_timeline() { 6 } else { 0 };
                self.listen = false;
                self.command_page = 0;
                self.filter.clear();
                let label = if self.key_mode == 0 && u.get_selected() >= 0 {
                    state.borrow().profile.command_label(i, u.get_selected() as usize).1
                } else { String::new() };
                u.set_entry(label.into())
            }
            self.menu_scroll = if (submenu && menu=="files") || (old=="qlink" && menu=="qbehavior") {self.group_scroll} else {0};
            self.popup = menu;
        }
        if old == "picker" && self.popup.is_empty() {
            self.key_mode = 0
        }
        Ok(())
    }
}

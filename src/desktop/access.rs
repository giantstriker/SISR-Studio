//! HidHide filters physical HID reads independently of the Steam output lifecycle.
use super::*;
use crate::hid::{gih, mapped, session, switcher, winusb};

fn selected_layout(snapshot: Option<&str>) -> (&str, &'static str) {
    match snapshot {
        Some(text) => (text, "当前编辑器布局快照（包含未保存的修改）"),
        None => (
            include_str!("../../templates/gamepad.vdf"),
            "内置标准手柄模板（当前未加载布局文件）",
        ),
    }
}

fn confirm_layout(
    snapshot: Option<&str>,
    ask: impl FnOnce(&str) -> bool,
) -> Result<Option<&str>, String> {
    use crate::hid::layout::Layout;
    let (text, source) = selected_layout(snapshot);
    let (chosen, detail) = match Layout::parse(text) {
        Ok(_) => (text, format!("本次使用{source}。后续编辑不会自动生效。")),
        Err(reason) if snapshot.is_some() => {
            let (template, _) = selected_layout(None);
            Layout::parse(template)?;
            let reason: String = reason
                .chars()
                .filter(|c| !c.is_control())
                .take(120)
                .collect();
            (
                template,
                format!(
                    "当前布局无法用于本地手柄输出。\n{reason}\n\n选择「是」仅本次使用内置标准手柄布局，当前自定义映射及键鼠动作均不生效。不会修改布局文件。\n选择「否」保留当前驱动和布局。"
                ),
            )
        }
        Err(e) => return Err(e),
    };
    let prompt = format!(
        "{detail}\n\n切换到 WinUSB 会更换 DS4 驱动，Steam 将无法继续读取实体手柄。Studio 在本地映射到虚拟 Xbox 手柄，不调用 Steam Input。\n\n请保持设备连接。可点击「恢复原生 HID」切回。是否继续？"
    );
    Ok(ask(&prompt).then_some(chosen))
}

pub(super) fn output_busy(u: &Studio) -> bool {
    u.get_running() || u.get_stopping() || u.get_output_active()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PollAction {
    None,
    ScrubSyncOnly,
    RestartOutputAndSync,
    FollowupSync,
}

fn transition_allowed(target: switcher::ShieldMode, pending_release: i32) -> bool {
    pending_release == 0 || target == switcher::ShieldMode::None
}

#[test]
fn release_failure_blocks_new_shielding_but_always_permits_restoration() {
    use switcher::ShieldMode::*;
    for target in [None, HidHide, Gih] {
        assert!(transition_allowed(target, 0));
        assert_eq!(transition_allowed(target, 1), target == None);
    }
}

#[derive(Default)]
pub(super) struct Panel {
    session: session::Access,
    compat: bool,
    pending_recovery: bool,
    source_cloaked: bool,
    pending_switch: Option<(switcher::ShieldMode, bool)>,
    target_in_flight: Option<switcher::ShieldMode>,
    scrub_sync_pending: bool,
    manual_native_override: bool,
    auto_shield_attempted: bool,
    subtitle: String,
    target_id: Option<String>,
    apps: Vec<String>,
    switch_status: Option<String>,
    mapped_status: Option<String>,
    ready: bool,
    direct: bool,
    physical_online: bool,
    connected: bool,
    available: bool,
    active: bool,
    message: String,
    checked: Option<Instant>,
    pending: Option<Instant>,
    resync_at: Vec<Instant>,
    was_stage4: bool,
}

impl Panel {
    pub(super) fn refresh(&mut self) {
        self.checked = Some(Instant::now());
        self.switch_status = switcher::status();
        self.subtitle = Self::detected_usb_subtitle();
        let usb = winusb::status();
        if usb.is_some() {
            self.update(usb, || (String::new(), false, false, false));
        } else {
            let status = if self.session.active() {
                session::Status::capture(&mut self.session)
            } else {
                session::Status::cached()
            };
            self.compat = status.compat;
            self.pending_recovery = status.pending;
            let target = status
                .devices
                .iter()
                .find(|d| d.id.to_ascii_uppercase().contains("VID_054C&PID_09CC"))
                .or_else(|| status.devices.first());
            self.target_id = target.map(|d| d.id.clone());
            let connected = !status.devices.is_empty();
            let active = self.session.active();
            let (apps, apps_err) = match status.apps {
                Ok(a) => (a, None),
                Err(e) => (Vec::new(), Some(e)),
            };
            self.apps = apps;
            let (message, available) = if active {
                let mode = if self.compat {
                    "HidHide 兼容模式"
                } else {
                    "GamepadHidHide"
                };
                (
                    format!("{mode}已隔离实体手柄，仅允许 Steam 与 SISR Studio 读取。"),
                    true,
                )
            } else if let Err(e) = status.current {
                (e, false)
            } else if let Some(e) = apps_err {
                (e, false)
            } else if !connected {
                ("未检测到已核验的物理手柄。".into(), false)
            } else {
                let mode = if self.compat {
                    "HidHide 兼容模式"
                } else {
                    "GamepadHidHide"
                };
                (
                    format!("{mode}就绪，开启后将仅允许 Steam 与 SISR Studio 读取实体手柄。"),
                    true,
                )
            };
            self.update(None, || (message, active, available, connected));
        }
        self.ready = self.direct && winusb::output_ready();
        self.physical_online = winusb::physical_connected();
        self.mapped_status = if self.direct { mapped::status() } else { None };
    }

    fn update(&mut self, usb: Option<String>, hid: impl FnOnce() -> (String, bool, bool, bool)) {
        self.direct = usb.is_some();
        self.connected = false;
        if let Some(message) = usb {
            self.available = false;
            self.message = message;
            self.pending = None;
            self.active = false;
        } else {
            (self.message, self.active, self.available, self.connected) = hid();
        }
    }

    fn is_transitioning(&self) -> bool {
        self.pending_switch.is_some()
            || self.target_in_flight.is_some()
            || switcher::transitioning()
    }

    fn begin_mode_transition(
        &mut self,
        u: &Studio,
        target: switcher::ShieldMode,
        clear_archive: bool,
    ) -> Result<(), String> {
        if !transition_allowed(target, u.get_pending_release_mask()) {
            return Err("上次虚拟手柄尚未释放，请检查设备后重试".into());
        }
        if self.is_transitioning() {
            return Err("屏蔽模式切换正在后台执行中，请稍候".into());
        }
        if !u.get_game_mode() {
            self.manual_native_override = target == switcher::ShieldMode::None;
            self.auto_shield_attempted = true;
            if let Err(e) = switcher::set_shield_mode(target) {
                u.set_status(format!("本次仍将切换，但未能保存屏蔽偏好 · {e}").into());
            }
        }
        let _ = self.release_all();
        self.source_cloaked = false;
        self.resync_at.clear();
        self.scrub_sync_pending = true;
        self.target_in_flight = Some(target);

        if u.get_running() || u.get_stopping() {
            if !u.get_stopping() {
                u.invoke_toggle();
            }
            self.pending_switch = Some((target, clear_archive));
            self.refresh();
            notify(u, 0, "正在后台清理旧屏蔽与缓存…");
            return Ok(());
        }

        if let Err(e) = switcher::transition_to(target, clear_archive) {
            self.target_in_flight = None;
            self.scrub_sync_pending = false;
            return Err(e);
        }
        self.refresh();
        notify(u, 0, "正在后台清理旧屏蔽与缓存…");
        Ok(())
    }

    pub(super) fn enter_game_mode(&mut self, u: &Studio) {
        self.pending_switch = None;
        self.target_in_flight = None;
        self.scrub_sync_pending = false;
        self.source_cloaked = false;
        self.resync_at.clear();
        let _ = self.release_all();
        if mapped::source_bridge()
            || winusb::attached()
            || switcher::taking()
            || switcher::transitioning()
        {
            mapped::disable_source_bridge();
            let _ = switcher::restore();
            notify(u, 0, "已切换至 Steam 游戏模式，正在后台恢复原生实体手柄…");
        }
    }

    pub(super) fn enter_global_mode(&mut self, u: &Studio) -> bool {
        self.manual_native_override = false;
        self.auto_shield_attempted = false;
        let pref = switcher::shield_mode();
        if pref != switcher::ShieldMode::None && super::drivers_ready() {
            self.auto_shield_attempted = true;
            if let Err(e) = self.begin_mode_transition(u, pref, false) {
                notify(u, -1, format!("自动开启屏蔽失败 · {e}"));
                return false;
            }
            return true;
        }
        false
    }

    /// Returns `(needs_repaint, sync_and_output_action)`.
    pub(super) fn poll(&mut self, u: &Studio) -> (bool, PollAction) {
        let mut action = if std::mem::take(&mut self.scrub_sync_pending) {
            PollAction::ScrubSyncOnly
        } else {
            PollAction::None
        };
        let now = Instant::now();
        let game_mode = u.get_game_mode();
        let pref = switcher::shield_mode();

        // 1. Auto-start saved shielding preference once initial hardware scan settles.
        if !game_mode
            && u.get_pending_release_mask() == 0
            && u.get_startup_check().is_empty()
            && pref != switcher::ShieldMode::None
            && !self.manual_native_override
            && !self.auto_shield_attempted
            && !mapped::source_bridge()
            && !winusb::attached()
            && !self.is_transitioning()
            && crate::hid::first_scan_done()
            && super::drivers_ready()
        {
            self.auto_shield_attempted = true;
            if let Err(e) = self.begin_mode_transition(u, pref, false) {
                self.manual_native_override = true;
                notify(u, -1, format!("自动开启屏蔽失败 · {e}"));
                return (true, PollAction::RestartOutputAndSync);
            }
            return (true, PollAction::ScrubSyncOnly);
        }

        // 2. Once `Engine` (Virtual Controller B) finishes stopping, launch the serialized background scrub + switch.
        if let Some((mut target, clear_archive)) = self.pending_switch {
            if !u.get_running() && !u.get_stopping() {
                self.pending_switch = None;
                if game_mode {
                    target = switcher::ShieldMode::None;
                }
                if !transition_allowed(target, u.get_pending_release_mask()) {
                    self.target_in_flight = None;
                    self.manual_native_override = true;
                    self.resync_at.clear();
                    notify(u, -1, "虚拟手柄释放未确认，已取消屏蔽切换，请检查设备后重试");
                    return (true, PollAction::ScrubSyncOnly);
                }
                match switcher::transition_to(target, clear_archive) {
                    Ok(()) => {
                        self.refresh();
                        notify(
                            u,
                            0,
                            match target {
                                switcher::ShieldMode::Gih => {
                                    "正在后台清理旧屏蔽与缓存，随后应用 GIH 屏蔽模式…"
                                }
                                switcher::ShieldMode::HidHide => {
                                    "正在后台清理旧屏蔽与缓存，随后应用 HIDHIDE 屏蔽模式…"
                                }
                                switcher::ShieldMode::None => {
                                    "正在后台清理旧屏蔽与缓存，恢复原生直连…"
                                }
                            },
                        );
                        return (true, PollAction::ScrubSyncOnly);
                    }
                    Err(e) => {
                        self.target_in_flight = None;
                        self.manual_native_override = true;
                        self.refresh();
                        notify(
                            u,
                            -1,
                            format!("启动后台模式切换失败 · {e}"),
                        );
                        return (true, PollAction::ScrubSyncOnly);
                    }
                }
            }
        }

        // 3. Handle completion of the background scrub + mode activation pipeline (zero app exit!).
        if let Some(outcome) = switcher::take_transition_result() {
            self.target_in_flight = None;
            self.refresh();
            if switcher::recovery_pending() {
                self.source_cloaked = false;
                self.manual_native_override = true;
                self.resync_at.clear();
                if u.get_running() && !u.get_stopping() {
                    u.invoke_toggle();
                }
                let err = outcome.err().unwrap_or_else(|| "屏蔽状态已变化".into());
                notify(u, -1, format!("{err} · 恢复尚未确认，已暂停输出，请重试取消屏蔽"));
                return (true, PollAction::ScrubSyncOnly);
            }
            if game_mode {
                if let Err(e) = &outcome {
                    notify(u, -1, format!("切换屏蔽模式失败 · {e}"));
                }
                self.source_cloaked = false;
                self.resync_at.clear();
                return (true, action);
            }
            if u.get_pending_release_mask() != 0 {
                self.source_cloaked = matches!(&outcome, Ok(switcher::ShieldMode::Gih | switcher::ShieldMode::HidHide));
                self.resync_at.clear();
                u.set_paused(true);
                let status = outcome.err().unwrap_or_else(|| "屏蔽切换完成".into());
                notify(u, -1, format!("{status} · 虚拟手柄释放未确认，输出保持暂停"));
                return (true, PollAction::ScrubSyncOnly);
            }
            match outcome {
                Ok(switcher::ShieldMode::Gih) => {
                    self.source_cloaked = true;
                    self.resync_at = vec![
                        now + std::time::Duration::from_millis(1500),
                        now + std::time::Duration::from_millis(3800),
                    ];
                    notify(u, 1, "已切换至 GIH 屏蔽模式，映射运行中");
                    return (true, PollAction::RestartOutputAndSync);
                }
                Ok(switcher::ShieldMode::HidHide) => {
                    self.source_cloaked = true;
                    self.resync_at = vec![
                        now + std::time::Duration::from_millis(1500),
                        now + std::time::Duration::from_millis(3800),
                    ];
                    notify(u, 1, "已切换至 HIDHIDE 屏蔽模式，映射运行中");
                    return (true, PollAction::RestartOutputAndSync);
                }
                Ok(switcher::ShieldMode::None) => {
                    self.source_cloaked = false;
                    self.resync_at = vec![
                        now + std::time::Duration::from_millis(1500),
                        now + std::time::Duration::from_millis(3800),
                    ];
                    notify(u, 1, "已切换至原生直连模式（已取消屏蔽），映射运行中");
                    return (true, PollAction::RestartOutputAndSync);
                }
                Err(err) => {
                    self.source_cloaked = false;
                    self.manual_native_override = true;
                    self.resync_at = vec![now + std::time::Duration::from_millis(1500)];
                    notify(
                        u,
                        -1,
                        format!("切换屏蔽模式失败 · {err} · 正在尝试无屏蔽映射"),
                    );
                    return (true, PollAction::RestartOutputAndSync);
                }
            }
        }

        if !mapped::source_bridge() && self.source_cloaked {
            self.source_cloaked = false;
            self.resync_at.clear();
        }
        let stage4_now = !game_mode
            && u.get_running()
            && !u.get_stopping()
            && (u.get_output_active() || u.get_output_stage() == 4);
        if stage4_now && !self.was_stage4 {
            self.was_stage4 = true;
            self.resync_at.push(now + std::time::Duration::from_millis(1200));
            if action == PollAction::None {
                action = PollAction::FollowupSync;
            }
        } else if !stage4_now {
            self.was_stage4 = false;
        }
        if !self.resync_at.is_empty() && now >= self.resync_at[0] {
            self.resync_at.retain(|t| *t > now);
            if action == PollAction::None {
                action = PollAction::FollowupSync;
            }
        }
        let on_access_page = u.get_page() == 1;
        let interval = if on_access_page || self.pending.is_some() || self.is_transitioning() {
            1
        } else {
            5
        };
        if (!on_access_page && !self.active && self.pending.is_none() && !self.is_transitioning())
            || self.checked.is_some_and(|t| t.elapsed().as_secs() < interval)
        {
            return (action != PollAction::None, action);
        }
        if !on_access_page && self.active && self.pending.is_none() {
            self.checked = Some(Instant::now());
            if !self.session.peers_valid() {
                let _ = self.session.release_all();
                self.active = false;
                notify(
                    u,
                    -1,
                    "HidHide 授权进程（Steam 或 Studio）已退出或变更，已自动解除隔离，请重新启用。",
                );
                return (true, action);
            }
            return (action != PollAction::None, action);
        }
        let was_connected = self.connected;
        let was_direct = self.direct;
        let was_phys = self.physical_online;
        let was_available = self.available;
        let before = self.active;
        let old_switch = self.switch_status.take();
        let was_ready = self.ready;
        let old_mapped = self.mapped_status.take();
        let old = std::mem::take(&mut self.message);
        if self.session.active() && !self.session.peers_valid() {
            let _ = self.session.release_all();
            notify(
                u,
                -1,
                "HidHide 授权进程（Steam 或 Studio）已退出或变更，已自动解除隔离，请重新启用。",
            );
        }
        self.refresh();
        if before && !self.active && !self.direct {
            notify(
                u,
                -1,
                "HidHide 授权已中断，其他应用可能读取实体手柄。请重新检查手柄访问。",
            );
        }
        if let Some(started) = self.pending {
            if self.active {
                self.pending = None;
                notify(u, 1, "GIH 已确认本次授权");
                return (true, action);
            }
            if started.elapsed().as_secs() >= 10 {
                self.pending = None;
                notify(
                    u,
                    -1,
                    "未确认 GIH 授权。请检查过滤驱动、USB 手柄和 Steam 进程。",
                );
                return (true, action);
            }
        }
        let changed = old_mapped != self.mapped_status
            || was_ready != self.ready
            || was_phys != self.physical_online
            || old_switch != self.switch_status
            || was_available != self.available
            || was_connected != self.connected
            || was_direct != self.direct
            || before != self.active
            || old != self.message;
        (changed || action != PollAction::None, action)
    }

    fn can_enable(&self) -> bool {
        self.available && !self.active && !self.direct && self.pending.is_none()
    }

    fn take_blocker(&self, busy: bool) -> Option<&'static str> {
        if self.direct {
            Some("正在使用 WinUSB · 恢复 HID 可退出")
        } else if busy {
            Some("WinUSB 截流需先停止虚拟输出")
        } else if self.active || self.pending.is_some() {
            Some("WinUSB 映射需先结束 GIH 授权会话")
        } else {
            None
        }
    }

    pub(super) fn process(
        &mut self,
        u: &Studio,
        key: &str,
        pending_mode: &std::cell::Cell<Option<(i32, u64)>>,
        snapshot: Option<&str>,
    ) -> Result<(), String> {
        if key == "accessrestore" || key == "accessrecover" {
            if key == "accessrecover" && self.pending_recovery {
                let was_source = mapped::source_bridge();
                if let Err(e) = self.session.recover()
                    && !winusb::attached()
                    && !switcher::taking()
                    && !was_source
                {
                    return Err(format!("恢复 HidHide 兼容模式原设置失败 · {e}"));
                }
            }
            return self.begin_mode_transition(
                u,
                switcher::ShieldMode::None,
                key == "accessrestore",
            );
        }
        if key == "accessforget" {
            if self.direct || mapped::source_bridge() || self.is_transitioning() || switcher::recovery_pending() {
                return Err("请先点击「取消屏蔽」后再清空记忆存档".into());
            }
            crate::hid::clear_known_devices()?;
            self.refresh();
            notify(u, 1, "已清空已记忆手柄存档");
            return Ok(());
        }
        if key == "accesssource" || key == "accesshidhide" {
            crate::engine::confirm_release_for_retry(u)?;
            let target_mode = if key == "accesshidhide" {
                switcher::ShieldMode::HidHide
            } else {
                switcher::ShieldMode::Gih
            };
            return self.request_shield_mode(u, target_mode);
        }
        if key == "accessusb" {
            crate::engine::confirm_release_for_retry(u)?;
            let busy = || output_busy(u) || pending_mode.get().is_some();
            if let Some(reason) = self.take_blocker(busy()) {
                return Err(reason.into());
            }
            self.refresh();
            if let Some(reason) = self.take_blocker(busy()) {
                return Err(reason.into());
            }
            let ns = u.get_mode() == 2;
            let Some(text) = confirm_layout(snapshot, |msg| {
                super::ask(&msg.replace(
                    "虚拟 Xbox 手柄",
                    if u.get_mode() == 1 {
                        "虚拟 DualShock 4"
                    } else if ns {
                        "虚拟 Switch 2 Pro（数字扳机）"
                    } else {
                        "虚拟 Xbox 手柄"
                    },
                ))
            })?
            else {
                return Ok(());
            };
            // The modal confirmation may have allowed a device or output change.
            self.refresh();
            if let Some(reason) = self.take_blocker(busy()) {
                return Err(reason.into());
            }
            if gih::active() {
                return Err("WinUSB 映射需先结束 GIH 授权会话".into());
            }
            switcher::take_layout(text, u.get_mode())?;
            self.refresh();
            return Ok(());
        }
        let was_enabled = self.can_enable();
        // Recheck on click in case the interface changed after the last paint.
        let was_direct = self.direct;
        self.refresh();
        if self.direct || was_direct || key == "accessrefresh" {
            if key == "accessrefresh" {
                crate::hid::nudge_scan();
            }
            return Ok(());
        }
        match key {
            "accessenable" if was_enabled && self.can_enable() => {
                let id = self
                    .target_id
                    .clone()
                    .ok_or_else(|| "未检测到可隔离的物理手柄".to_string())?;
                let apps = self.apps.clone();
                self.session.enable(&id, &apps, self.compat)?;
                notify(u, 1, "已开启 HidHide 访问限制（仅允许 Steam 与 SISR Studio）");
            }
            "accessrelease" if self.active => {
                self.release_all()?;
                notify(u, 1, "已解除本次 HidHide 访问限制");
            }
            _ => {}
        }
        self.refresh();
        if self.active {
            self.pending = None;
        }
        Ok(())
    }

    fn request_shield_mode(
        &mut self,
        u: &Studio,
        target: switcher::ShieldMode,
    ) -> Result<(), String> {
        if u.get_game_mode() {
            return Err("Steam 游戏模式直连原生实体手柄，无需开启屏蔽模式".into());
        }
        let current_active = if mapped::source_bridge() {
            switcher::active_shield_mode()
        } else {
            switcher::ShieldMode::None
        };
        if current_active == target && !self.is_transitioning() && winusb::output_ready() {
            return Ok(());
        }
        self.begin_mode_transition(u, target, false)
    }

    pub(super) fn release_all(&mut self) -> Result<(), String> {
        let mut res = self.session.release_all();
        if gih::active() {
            if let Err(e) = gih::stop() {
                res = Err(e);
            }
        }
        self.pending = None;
        self.active = false;
        res
    }

    fn detected_usb_subtitle() -> String {
        let pads = crate::hid::pads();
        if let Some((id, path)) = pads.first() {
            let name = crate::hid::physical_name(id, path);
            if pads.len() == 1 {
                return format!("双模独立屏蔽（GIH / HIDHIDE）与原生访问   /   已检测：{name}");
            }
            return format!(
                "双模独立屏蔽（GIH / HIDHIDE）与原生访问   /   已检测 {} 只物理手柄（{name} 等）",
                pads.len()
            );
        }
        "双模独立屏蔽（GIH / HIDHIDE）与原生访问   /   支持 Xbox / PlayStation / Switch 有线与蓝牙手柄".into()
    }

#[cfg(test)]
    pub(super) fn draw(&self, f: &mut Frame, busy: bool) {
        self.draw_mode(f, busy, false);
    }

    pub(super) fn draw_mode(&self, f: &mut Frame, _busy: bool, game_mode: bool) {
        let (x, w) = (209, f.w - 230);
        let is_source = mapped::source_bridge();
        let shielding = self.direct || is_source;
        let active_mode = if is_source {
            switcher::active_shield_mode()
        } else {
            switcher::ShieldMode::None
        };
        let transitioning = self.is_transitioning();

        f.text(x, 56, (w - 535).max(140), 34, "实体手柄访问", 20, WHITE).bold = true;
        f.btn(x + w - 88, 58, 88, 31, "重新检测", "accessrefresh", KEY);
        if !game_mode || shielding {
            if transitioning {
                f.btn(
                    x + w - 204,
                    58,
                    108,
                    31,
                    if self.target_in_flight == Some(switcher::ShieldMode::None) {
                        "正在取消屏蔽…"
                    } else {
                        "取消屏蔽"
                    },
                    "",
                    ROW,
                )
                .ink = col(DIM);
            } else {
                f.btn(
                    x + w - 204,
                    58,
                    108,
                    31,
                    "取消屏蔽",
                    "accessrestore",
                    if shielding { BLUE } else { KEY },
                );
            }
        }
        if game_mode {
            f.text(
                x,
                94,
                w,
                24,
                "Steam 游戏模式   /   原生实体手柄直连（Steam 原生游戏）",
                13,
                DIM,
            );
            f.boxy(x, 132, w, 116, SURF);
            f.text(
                x + 20,
                147,
                w - 40,
                30,
                "Steam 游戏模式直连原生实体手柄",
                17,
                0x9ed474,
            )
            .bold = true;
            f.text(
                x + 20,
                189,
                w - 40,
                38,
                "Steam 游戏模式直连原生实体手柄 · 无需开启屏蔽与虚拟输出手柄（切换至全局模式将按上次选择的屏蔽模式运行）。",
                13,
                INK,
            );
            return;
        }

        // Legacy standalone WinUSB local-layout takeover (`self.direct && !is_source`):
        // only expose `重新检测` and `取消屏蔽` until native HID is restored.
        if !(self.direct && !is_source) {
            // Button 2: HIDHIDE 屏蔽模式 (mutually exclusive with GIH 屏蔽模式)
            if active_mode == switcher::ShieldMode::HidHide && !transitioning {
                let b = f.btn(x + w - 368, 58, 156, 31, "● HIDHIDE 屏蔽中", "", ROW);
                b.ink = col(0x9ed474);
                b.bold = true;
            } else if transitioning {
                f.btn(
                    x + w - 368,
                    58,
                    156,
                    31,
                    if self.target_in_flight == Some(switcher::ShieldMode::HidHide)
                        || (self.target_in_flight.is_none()
                            && active_mode == switcher::ShieldMode::HidHide)
                    {
                        "正在切换 HIDHIDE…"
                    } else {
                        "HIDHIDE 屏蔽模式"
                    },
                    "",
                    ROW,
                )
                .ink = col(DIM);
            } else {
                f.btn(
                    x + w - 368,
                    58,
                    156,
                    31,
                    "HIDHIDE 屏蔽模式",
                    "accesshidhide",
                    if active_mode == switcher::ShieldMode::None {
                        BLUE
                    } else {
                        KEY
                    },
                );
            }

            // Button 1: GIH 屏蔽模式 (mutually exclusive with HIDHIDE 屏蔽模式)
            if active_mode == switcher::ShieldMode::Gih && !transitioning {
                let b = f.btn(x + w - 518, 58, 142, 31, "● GIH 屏蔽中", "", ROW);
                b.ink = col(0x9ed474);
                b.bold = true;
            } else if transitioning {
                f.btn(
                    x + w - 518,
                    58,
                    142,
                    31,
                    if self.target_in_flight == Some(switcher::ShieldMode::Gih)
                        || (self.target_in_flight.is_none()
                            && active_mode == switcher::ShieldMode::Gih)
                    {
                        "正在切换 GIH…"
                    } else {
                        "GIH 屏蔽模式"
                    },
                    "",
                    ROW,
                )
                .ink = col(DIM);
            } else {
                f.btn(
                    x + w - 518,
                    58,
                    142,
                    31,
                    "GIH 屏蔽模式",
                    "accesssource",
                    if active_mode == switcher::ShieldMode::None {
                        BLUE
                    } else {
                        KEY
                    },
                );
            }
        }
        if let Some(status) = &self.switch_status {
            f.boxy(x, 598, w, 38, ROW);
            f.text(x + 14, 598, w - 28, 38, status, 13, CYAN);
        }
        if self.direct {
            self.draw_direct(f, x, w);
            return;
        }
        let subtitle = if self.subtitle.is_empty() {
            "GIH 屏蔽与原生访问   /   支持 Xbox / PlayStation / Switch / 第三方 USB 手柄"
        } else {
            self.subtitle.as_str()
        };
        f.text(x, 94, w, 24, subtitle, 13, DIM);

        f.boxy(x, 132, w, 116, SURF);
        if !self.available && !self.active && self.pending.is_none() {
            f.text(
                x + 20,
                147,
                w - 40,
                30,
                if self.connected {
                    "USB 手柄已连接 · 原生 HID 未截流"
                } else {
                    "未确认单只 USB 手柄 · 未截流"
                },
                17,
                0xf3c475,
            )
            .bold = true;
            let display_msg = if self.message.contains("已有设备或应用规则") {
                "点击上方「GIH 屏蔽模式」或「HIDHIDE 屏蔽模式」即可开启互斥中转屏蔽；点击「取消屏蔽」恢复真实手柄直连。"
            } else {
                self.message.as_str()
            };
            f.text(x + 20, 189, w - 40, 38, display_msg, 13, INK);
            f.boxy(x, 265, w, 198, SURF);
            f.boxy(x, 265, w, 40, ROW);
            f.text(x + 20, 265, w - 40, 40, "三种独立运行模式对比（互斥无冲突）", 14, WHITE)
                .bold = true;
            for (i, (name, detail)) in [
                (
                    "原生 HID",
                    "取消所有屏蔽，真实手柄直接暴露给 Steam 与游戏（适合纯键鼠游戏或无需 MS 曲线的无冲突场景）。",
                ),
                (
                    "HIDHIDE",
                    "免换 WinUSB 驱动隐藏真实手柄（有线+蓝牙通吃）+ 中转手柄 + MS 进阶曲线，Steam 仅见中转手柄。",
                ),
                (
                    "WinUSB",
                    "GIH 深度屏蔽：WinUSB 物理截流 + 中转手柄 + HidHide 全隔离，连有线 Xbox 与直读 HID 游戏也零双重输入。",
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let y = 306 + i as i32 * 52;
                if i > 0 {
                    f.tile(x + 20, y, w - 40, 1, EDGE);
                }
                f.text(x + 20, y, 155, 51, name, 14, WHITE).bold = true;
                f.text(x + 190, y, w - 210, 51, detail, 13, INK);
            }
            let (heading, hint) = if self.connected {
                (
                    "当前未开启屏蔽（原生 HID 直连）",
                    "已识别物理手柄。按需选择上方「GIH 屏蔽模式」或「HIDHIDE 屏蔽模式」，两种模式互斥且可随时一键切换。",
                )
            } else {
                (
                    "检查手柄识别状态",
                    "请确认仅连接一只支持的有线或蓝牙手柄，或直接提前开启任一屏蔽模式进入预备接管状态。",
                )
            };
            f.text(x, 474, w, 28, heading, 15, WHITE).bold = true;
            f.text(x, 505, w, 25, hint, 13, DIM);
            f.text(
                x,
                531,
                w,
                25,
                "点击「取消屏蔽」将同时清除 HidHide 黑白名单并恢复所有 GIH WinUSB 驱动，让真实手柄直接暴露。",
                13,
                DIM,
            );
            let known = crate::hid::known_devices();
            if !known.is_empty() {
                let names: String = known
                    .iter()
                    .take(3)
                    .map(|d| format!("{} ({}:{})", d.name, d.vid, d.pid))
                    .collect::<Vec<_>>()
                    .join("、");
                let summary = format!(
                    "已记忆手柄存档 ({} 台)：{names} · 支持先开游戏后插手柄 0ms 零暴露直连",
                    known.len()
                );
                f.text(x, 562, w - 130, 27, summary, 13, CYAN);
                if shielding {
                    f.btn(x + w - 120, 560, 120, 28, "恢复后可清空", "", ROW).ink = col(DIM);
                } else {
                    f.btn(x + w - 120, 560, 120, 28, "清空记忆存档", "accessforget", KEY);
                }
            }
            return;
        }
        let (state, tint, action, caption) = if self.active {
            ("GIH 会话已建立", 0x9ed474, "accessrelease", "取消屏蔽")
        } else if self.pending.is_some() {
            ("等待驱动确认", CYAN, "", "正在确认…")
        } else {
            ("GIH 可用 · 尚未启用", CYAN, "", "")
        };
        f.text(x + 20, 147, w - 220, 30, state, 17, tint).bold = true;
        if !caption.is_empty() {
            f.btn(
                x + w - 178,
                146,
                158,
                34,
                caption,
                action,
                if self.active || action.is_empty() {
                    KEY
                } else {
                    BLUE
                },
            );
        }
        f.text(x + 20, 189, w - 40, 38, &self.message, 13, INK);

        f.boxy(x, 265, w, 176, SURF);
        f.boxy(x, 265, w, 42, ROW);
        f.text(x + 20, 265, w - 40, 42, "GIH 读取白名单", 14, WHITE)
            .bold = true;
        for (i, (icon, app, detail)) in [
            (
                "\u{e713}",
                crate::PRODUCT_NAME,
                "检测按键、摇杆和触摸板，显示实时输入",
            ),
            (
                "\u{e7fc}",
                "Steam",
                "读取实体手柄，通过 Steam Input 应用当前布局",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 308 + i as i32 * 66;
            f.icon(x + 18, y + 12, 40, 40, icon, "", CYAN).font = 21;
            f.text(x + 70, y, 230, 65, app, 14, WHITE).bold = true;
            f.text(x + 305, y, w - 325, 65, detail, 13, INK);
        }
        f.tile(x + 20, 373, w - 40, 1, EDGE);

        f.text(x, 462, w, 30, "使用说明", 15, WHITE).bold = true;
        for (i, note) in [
            "保留原生 HID，启动 Steam 后点击「开启 HID 截流」。切换到 WinUSB 将中断 Steam 输入。",
            "会话状态仅反映驱动授权，无法证明所有其他应用都已被隔离。",
            "退出 Studio 或授权超时后，限制会解除。重启 Steam 或重新连接手柄后，请检查状态并重新启用。",
        ].into_iter().enumerate() {
            f.text(x, 500 + i as i32 * 30, w, 27, note, 13, DIM);
        }
    }

    fn direct_headline(is_source: bool, ready: bool, physical_online: bool) -> (&'static str, u32) {
        Self::direct_headline_for(
            switcher::active_shield_mode(),
            is_source,
            ready,
            physical_online,
        )
    }

    fn direct_headline_for(
        mode: switcher::ShieldMode,
        is_source: bool,
        ready: bool,
        physical_online: bool,
    ) -> (&'static str, u32) {
        if is_source {
            if mode == switcher::ShieldMode::HidHide {
                if ready {
                    if physical_online {
                        (
                            "HIDHIDE 屏蔽运行中 · 免换驱动已隐藏真实手柄，中转手柄正在驱动 Steam",
                            0x9ed474,
                        )
                    } else {
                        (
                            "HIDHIDE 预备屏蔽已就绪 · 中转手柄与虚拟输出手柄在线，插入或蓝牙连接手柄即刻接管",
                            CYAN,
                        )
                    }
                } else {
                    ("HIDHIDE 屏蔽准备中 · 正在等待中转手柄就绪", CYAN)
                }
            } else if ready {
                if physical_online {
                    ("GIH 屏蔽运行中 · 实体手柄已隔离，Steam 正在驱动虚拟输出手柄", 0x9ed474)
                } else {
                    ("GIH 预备屏蔽已就绪 · 中转手柄与虚拟输出手柄已在线，等待插入实体手柄", CYAN)
                }
            } else {
                ("GIH 屏蔽准备中 · 正在等待中转手柄就绪", CYAN)
            }
        } else if ready {
            ("WinUSB 直读中 · 已检测到单个虚拟输出手柄", CYAN)
        } else {
            ("WinUSB 输出未确认 · 请暂勿启动游戏", CYAN)
        }
    }

    fn draw_direct(&self, f: &mut Frame, x: i32, w: i32) {
        let is_source = mapped::source_bridge();
        let hh = is_source && switcher::is_hidhide_only();
        f.text(
            x,
            94,
            w,
            24,
            if hh {
                "HIDHIDE 免换驱动屏蔽   /   真实手柄仅对 Studio 可见   /   中转手柄 + Steam Input + 虚拟输出手柄"
            } else {
                "GIH WinUSB 物理截流   /   中转手柄 + HidHide 全隔离   /   Steam Input + 虚拟输出手柄"
            },
            13,
            DIM,
        );
        f.boxy(x, 132, w, 116, SURF);
        let (headline, headline_color) = Self::direct_headline(
            is_source,
            self.ready,
            self.physical_online || winusb::physical_connected(),
        );
        f.text(x + 20, 147, w - 40, 30, headline, 17, headline_color)
            .bold = true;
        f.text(x + 20, 189, w - 40, 38, &self.message, 13, INK);
        f.boxy(x, 265, w, 206, SURF);
        f.boxy(x, 265, w, 42, ROW);
        f.text(
            x + 20,
            265,
            w - 40,
            42,
            if hh {
                "HIDHIDE 屏蔽链路状态（免换 WinUSB 驱动）"
            } else if is_source {
                "GIH 屏蔽链路状态（WinUSB + HidHide 深度隔离）"
            } else {
                "WinUSB 本地映射"
            },
            14,
            WHITE,
        )
        .bold = true;
        let rows: [(&str, &str); 3] = if hh {
            [
                (
                    "真实手柄 (HidHide)",
                    "免换驱动原位隐藏（支持有线与蓝牙），仅允许 SISR Studio 白名单直读并计算 MS 曲线",
                ),
                (
                    "中转手柄 → Steam",
                    "生成中转 DS4 作为 Steam 唯一输入源，实时同步布局与 1:1 陀螺仪无损底座",
                ),
                (
                    "虚拟输出手柄 / 键鼠",
                    "输出映射后的目标手柄或键鼠（注：有线 Xbox 玩抢 1P 的 XInput 游戏建议切至 GIH 模式）",
                ),
            ]
        } else if is_source {
            [
                (
                    "中转手柄",
                    "真实手柄经 WinUSB 独占截流转为中转 DS4，并由 HidHide 仅对 Steam 与 Studio 放行",
                ),
                (
                    "Steam Input",
                    "实时应用当前布局与 MS 前置曲线无损底座，支持按键、摇杆鼠标与陀螺仪映射",
                ),
                (
                    "虚拟输出手柄",
                    "全系统所有游戏唯一可见的手柄输出，可随时热切换型号",
                ),
            ]
        } else {
            [
                (
                    "SISR Studio",
                    "使用接管时的布局快照。修改布局后需恢复 HID，再重新接管。",
                ),
                ("Steam Input", "此路数据不会交给 Steam Input 映射。"),
                (
                    "虚拟输出手柄",
                    self.mapped_status
                        .as_deref()
                        .unwrap_or("未确认本地输出。检测到 WinUSB 接口不代表已生成虚拟输出手柄。"),
                ),
            ]
        };
        for (i, (name, detail)) in rows.into_iter().enumerate() {
            let y = 308 + i as i32 * 54;
            if i > 0 {
                f.tile(x + 20, y, w - 40, 1, EDGE);
            }
            f.text(x + 20, y, 180, 53, name, 14, WHITE).bold = true;
            f.text(x + 210, y, w - 230, 53, detail, 13, INK);
        }
        f.text(x, 491, w, 30, "模式切换与恢复", 15, WHITE).bold = true;
        f.text(
            x,
            529,
            w,
            27,
            if hh {
                "可直接点击上方「GIH 屏蔽模式」无缝切换至 WinUSB 深度隔离，或点击「取消屏蔽」恢复真实手柄直连。"
            } else if is_source {
                "可直接点击上方「HIDHIDE 屏蔽模式」切换至免换驱动屏蔽，或点击「取消屏蔽」恢复真实手柄直连。"
            } else {
                "需要 Steam 映射时，请点击「取消屏蔽」，等待手柄重新连接后再选择屏蔽模式。"
            },
            13,
            DIM,
        );
        f.text(
            x,
            559,
            w,
            27,
            "请在输出确认后启动游戏，退出游戏后再恢复 HID。切换期间可能出现原生输入。",
            13,
            DIM,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_preserves_editor_text_and_falls_back_only_without_a_file() {
        let (text, detail) = selected_layout(Some("edited"));
        assert_eq!(text, "edited");
        assert!(detail.contains("编辑器"));
        assert_eq!(selected_layout(Some("")).0, "");
        let (template, detail) = selected_layout(None);
        assert_eq!(template, include_str!("../../templates/gamepad.vdf"));
        assert!(detail.contains("内置"));
    }

    #[test]
    fn winusb_mapping_supersedes_hid_and_clears_pending() {
        let mut panel = Panel {
            active: true,
            pending: Some(Instant::now()),
            ..Panel::default()
        };
        panel.mapped_status = Some("Xbox 输出测试".into());
        panel.update(Some("直读测试".into()), || {
            panic!("HID queried in WinUSB mode")
        });
        assert!(panel.direct && !panel.active && panel.pending.is_none());
        let mut f = Frame {
            w: 1120,
            h: 720,
            ..Frame::default()
        };
        panel.draw(&mut f, false);
        assert!(f.v.iter().all(|t| t.x + t.w <= f.w && t.y + t.h <= f.h));
        assert!(f.v.iter().any(|t| t.label == "直读测试"));
        assert!(f.v.iter().any(|t| t.label == "Xbox 输出测试"));
        assert!(
            f.v.iter()
                .all(|t| matches!(t.action.as_str(), "" | "accessrefresh" | "accessrestore"))
        );
        panel.update(None, || ("HID".into(), true, true, true));
        assert!(!panel.direct && panel.active && panel.message == "HID");
    }

    #[test]
    fn incompatible_snapshot_requires_explicit_override() {
        let standard = selected_layout(None).0;
        let keyboard = standard.replacen("xinput_button", "key_press", 1);
        assert_ne!(standard, keyboard);
        assert!(
            confirm_layout(Some(&keyboard), |msg| {
                assert!(msg.contains("仅本次") && msg.contains("键鼠动作"));
                false
            })
            .unwrap()
            .is_none()
        );
        assert_eq!(
            confirm_layout(Some(&keyboard), |_| true).unwrap(),
            Some(standard)
        );
        let edited = format!("{standard}\n");
        assert_eq!(
            confirm_layout(Some(&edited), |_| true).unwrap(),
            Some(edited.as_str())
        );
    }

    #[test]
    fn missing_device_is_not_reported_as_connected() {
        let mut panel = Panel::default();
        panel.update(None, || ("设备数量不匹配".into(), false, false, false));
        let mut f = Frame {
            w: 1120,
            h: 720,
            ..Frame::default()
        };
        panel.draw(&mut f, false);
        assert!(f.v.iter().any(|t| t.label.contains("仅连接一只")));
        assert!(!f.v.iter().any(|t| t.label.contains("USB 手柄已连接")));
    }

    #[test]
    fn unavailable_hid_has_guidance_without_authorization_controls() {
        let mut panel = Panel::default();
        panel.update(None, || ("未检测到驱动".into(), false, true, true));
        assert!(panel.can_enable());
        panel.update(None, || ("未检测到驱动".into(), false, false, true));
        assert!(!panel.can_enable());
        let mut f = Frame {
            w: 1120,
            h: 720,
            ..Frame::default()
        };
        panel.draw(&mut f, false);
        assert!(f.v.iter().all(|t| matches!(
            t.action.as_str(),
            "" | "accessrefresh"
                | "accessrestore"
                | "accessusb"
                | "accesssource"
                | "accesshidhide"
                | "accessforget"
        )));
        assert!(f.v.iter().any(|t| t.label.contains("USB 手柄已连接")));
        assert!(!f.v.iter().any(|t| t.label.contains("仅连接一只")));
        for label in ["原生 HID", "HIDHIDE", "WinUSB", "未检测到驱动"] {
            assert!(f.v.iter().any(|t| t.label.as_str() == label));
        }
        for (label, action) in [
            ("GIH 屏蔽模式", "accesssource"),
            ("HIDHIDE 屏蔽模式", "accesshidhide"),
            ("取消屏蔽", "accessrestore"),
        ] {
            assert!(
                f.v.iter()
                    .any(|t| t.label.as_str() == label && t.action.as_str() == action)
            );
        }
    }

    #[test]
    fn restore_is_always_available_and_takeover_requires_idle_hid() {
        for (busy, direct, active, pending, allow_usb, allow_source) in [
            (false, false, false, false, true, true),
            (true, false, false, false, false, true),
            (false, true, false, false, false, false),
            (false, false, true, false, false, true),
            (false, false, false, true, false, true),
        ] {
            let panel = Panel {
                direct,
                active,
                pending: pending.then(Instant::now),
                switch_status: Some("切换状态".into()),
                ..Panel::default()
            };
            let mut f = Frame {
                w: 1120,
                h: 720,
                ..Frame::default()
            };
            panel.draw(&mut f, busy);
            assert!(f.v.iter().all(|t| t.x + t.w <= f.w && t.y + t.h <= f.h));
            assert!(f.v.iter().any(|t| t.label == "切换状态"));
            assert!(f.v.iter().any(|t| t.action == "accessrestore"));
            assert_eq!(panel.take_blocker(busy).is_none(), allow_usb);
            assert_eq!(f.v.iter().any(|t| t.action == "accesssource"), allow_source);
            assert_eq!(f.v.iter().any(|t| t.action == "accesshidhide"), allow_source);
        }
    }

    #[test]
    fn access_buttons_follow_session_state_at_minimum_size() {
        for (active, pending, action) in [
            (false, false, ""),
            (false, true, ""),
            (true, false, "accessrelease"),
        ] {
            let panel = Panel {
                active,
                available: true,
                pending: pending.then(Instant::now),
                ..Panel::default()
            };
            let mut f = Frame {
                w: 1120,
                h: 720,
                ..Frame::default()
            };
            panel.draw(&mut f, false);
            assert!(f.v.iter().all(|t| t.x + t.w <= f.w && t.y + t.h <= f.h));
            let actions: Vec<_> =
                f.v.iter()
                    .map(|t| t.action.as_str())
                    .filter(|a| *a == "accessenable" || *a == "accessrelease")
                    .collect();
            if action.is_empty() {
                assert!(actions.is_empty());
            } else {
                assert_eq!(actions, [action]);
            }
        }
    }

    #[test]
    fn direct_headline_distinguishes_prearmed_standby_from_connected_shielding() {
        let (standby, standby_col) =
            Panel::direct_headline_for(switcher::ShieldMode::Gih, true, true, false);
        assert!(standby.contains("预备屏蔽已就绪") && standby.contains("等待插入实体手柄"));
        assert_eq!(standby_col, CYAN);
        let (active, active_col) =
            Panel::direct_headline_for(switcher::ShieldMode::Gih, true, true, true);
        assert!(active.contains("GIH 屏蔽运行中") && active.contains("实体手柄已隔离"));
        assert_eq!(active_col, 0x9ed474);
        let (preparing, _) =
            Panel::direct_headline_for(switcher::ShieldMode::Gih, true, false, false);
        assert!(preparing.contains("GIH 屏蔽准备中"));

        let (hh_standby, hh_scol) =
            Panel::direct_headline_for(switcher::ShieldMode::HidHide, true, true, false);
        assert!(hh_standby.contains("HIDHIDE 预备屏蔽已就绪"));
        assert_eq!(hh_scol, CYAN);
        let (hh_active, hh_acol) =
            Panel::direct_headline_for(switcher::ShieldMode::HidHide, true, true, true);
        assert!(hh_active.contains("HIDHIDE 屏蔽运行中") && hh_active.contains("免换驱动"));
        assert_eq!(hh_acol, 0x9ed474);
    }

    #[test]
    fn all_three_mode_buttons_disable_against_double_click_during_transition() {
        for (target, expected_label) in [
            (switcher::ShieldMode::Gih, "正在切换 GIH…"),
            (switcher::ShieldMode::HidHide, "正在切换 HIDHIDE…"),
            (switcher::ShieldMode::None, "正在取消屏蔽…"),
        ] {
            let panel = Panel {
                target_in_flight: Some(target),
                pending_switch: Some((target, target == switcher::ShieldMode::None)),
                ..Panel::default()
            };
            assert!(panel.is_transitioning());
            let mut f = Frame {
                w: 1120,
                h: 720,
                ..Frame::default()
            };
            panel.draw(&mut f, false);
            assert!(!f.v.iter().any(|t| matches!(
                t.action.as_str(),
                "accesssource" | "accesshidhide" | "accessrestore"
            )));
            assert!(f.v.iter().any(|t| t.label.as_str() == expected_label));
        }
    }
}

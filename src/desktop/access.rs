//! HidHide filters physical HID reads independently of the Steam output lifecycle.
use super::*;
use crate::hid::switcher::Cleanup;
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
    pending_switch: Option<(switcher::ShieldMode, Cleanup)>,
    probe_started: bool,
    probe: Option<std::thread::JoinHandle<bool>>,
    target_in_flight: Option<switcher::ShieldMode>,
    scrub_sync_pending: bool,
    manual_native_override: bool,
    auto_shield_attempted: bool,
    driver_retry: Option<Instant>,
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
        cleanup: Cleanup,
    ) -> Result<(), String> {
        if target != switcher::ShieldMode::None {
            if crate::physical::choices().len() > 1 {
                return Err("多手柄选择请使用原生直连，避免屏蔽其他手柄".into());
            }
            if super::is_gordon(u) {
                return Err("Steam Controller (一代) · 原生直连，不支持屏蔽".into());
            }
            super::require_usbip()?;
            if !super::actions::MAPPING_REQUESTED.get() || winusb::input_stopped() {
                return Err("映射已暂停，请先开启映射再启用屏蔽。".into());
            }
        }
        if cleanup.reconnect() && u.get_pending_release_mask() != 0 {
            return Err("请先恢复直接访问，等待虚拟手柄释放".into());
        }
        if !transition_allowed(target, u.get_pending_release_mask()) {
            return Err("上次虚拟手柄尚未释放，请检查设备后重试".into());
        }
        if self.is_transitioning() {
            return Err("屏蔽模式切换正在后台执行中，请稍候".into());
        }
        if !u.get_game_mode() {
            self.manual_native_override = target == switcher::ShieldMode::None;
            self.auto_shield_attempted = true;
            if target == switcher::ShieldMode::None
                && let Err(e) = switcher::set_shield_mode(target) {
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
            self.pending_switch = Some((target, cleanup));
            self.refresh();
            notify(u, 0, "正在后台清理旧屏蔽与缓存…");
            return Ok(());
        }

        if let Err(e) = switcher::transition_to(target, cleanup) {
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
        if mapped::source_bridge() || switcher::is_hidhide_only()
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
        if crate::engine::steam_session() && pref != switcher::ShieldMode::None && super::drivers_ready() {
            self.auto_shield_attempted = true;
            if let Err(e) = self.begin_mode_transition(u, pref, Cleanup::Keep) {
                notify(u, -1, format!("自动开启屏蔽失败 · {e} · 切换或恢复结束后若无响应，可重新插拔 USB"));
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

        // A direct session has no elevated takeover helper. Probe once, off
        // the UI thread, and recheck eligibility before stopping output.
        let idle_direct = (!self.probe_started || self.probe.is_some()) && !game_mode && pref == switcher::ShieldMode::None
            && u.get_pending_release_mask() == 0 && !self.is_transitioning()
            && !self.manual_native_override && u.get_startup_check().is_empty()
            && super::actions::MAPPING_REQUESTED.get() && !winusb::input_stopped()
            && crate::engine::steam_session() && crate::hid::first_scan_done()
            && !mapped::source_bridge() && !switcher::is_hidhide_only() && !winusb::attached();
        if idle_direct && !self.probe_started {
            self.probe_started = true;
            if !crate::hid::has_physical_usb_pad() && crate::root().join("Data/gih_switch.log").is_file() {
                self.probe = Some(std::thread::spawn(switcher::recovery_candidate));
            }
        }
        if self.probe.as_ref().is_some_and(|job| job.is_finished())
            && self.probe.take().is_some_and(|job| job.join().unwrap_or(false))
            && idle_direct && !crate::hid::has_physical_usb_pad()
            && let Err(e) = self.begin_mode_transition(u, switcher::ShieldMode::None, Cleanup::Automatic)
        {
            notify(u, -1, e);
        }
        // 1. Auto-start saved shielding preference once initial hardware scan settles.
        if !game_mode
            && u.get_pending_release_mask() == 0
            && u.get_startup_check().is_empty()
            && crate::engine::steam_session()
            && super::actions::MAPPING_REQUESTED.get()
            && !winusb::input_stopped()
            && pref != switcher::ShieldMode::None
            && !self.manual_native_override
            && !self.auto_shield_attempted
            && !mapped::source_bridge() && !switcher::is_hidhide_only()
            && !winusb::attached()
            && !self.is_transitioning()
            && crate::hid::first_scan_done()
            && self.driver_retry.is_none_or(|time| now >= time)
            && {
                // A missing driver must not cause service queries on every UI tick.
                self.driver_retry = Some(now + std::time::Duration::from_secs(3));
                super::drivers_ready()
            }
        {
            self.auto_shield_attempted = true;
            if let Err(e) = self.begin_mode_transition(u, pref, Cleanup::Keep) {
                self.manual_native_override = true;
                notify(u, -1, format!("自动开启屏蔽失败 · {e} · 切换或恢复结束后若无响应，可重新插拔 USB"));
                return (true, PollAction::RestartOutputAndSync);
            }
            return (true, PollAction::ScrubSyncOnly);
        }

        // 2. Once `Engine` (Virtual Controller B) finishes stopping, launch the serialized background scrub + switch.
        if let Some((mut target, cleanup)) = self.pending_switch {
            if !u.get_running() && !u.get_stopping() {
                self.pending_switch = None;
                if game_mode {
                    target = switcher::ShieldMode::None;
                }
                if !transition_allowed(target, u.get_pending_release_mask())
                    || (cleanup.reconnect() && (game_mode || u.get_pending_release_mask() != 0)) {
                    self.target_in_flight = None;
                    self.manual_native_override = true;
                    self.resync_at.clear();
                    notify(
                        u,
                        -1,
                        "虚拟手柄释放未确认，已取消屏蔽切换，请检查设备后重试 · 切换或恢复结束后若无响应，可重新插拔 USB",
                    );
                    return (true, PollAction::ScrubSyncOnly);
                }
                match switcher::transition_to(target, cleanup) {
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
                        notify(u, -1, format!("启动后台模式切换失败 · {e} · 切换或恢复结束后若无响应，可重新插拔 USB"));
                        return (true, PollAction::ScrubSyncOnly);
                    }
                }
            }
        }

        // 3. Handle completion of the background scrub + mode activation pipeline (zero app exit!).
        if let Some(outcome) = switcher::take_transition_result() {
            let requested = self.target_in_flight.take();
            // Persist a takeover only after the helper and relay confirmed it.
            if let Ok(mode) = &outcome
                && *mode != switcher::ShieldMode::None && !game_mode
                && !switcher::recovery_pending()
                && let Err(e) = switcher::set_shield_mode(*mode)
            {
                notify(u, -1, e);
            }
            self.refresh();
            if switcher::recovery_pending() {
                self.source_cloaked = false;
                self.manual_native_override = true;
                self.resync_at.clear();
                if u.get_running() && !u.get_stopping() {
                    u.invoke_toggle();
                }
                let err = outcome.err().unwrap_or_else(|| "屏蔽状态已变化".into());
                notify(
                    u,
                    -1,
                    format!("{err} · 恢复尚未确认，已暂停输出，请重试「恢复直接访问」 · 切换或恢复结束后若无响应，可重新插拔 USB"),
                );
                return (true, PollAction::ScrubSyncOnly);
            }
            if game_mode {
                if let Err(e) = &outcome {
                    notify(u, -1, format!("切换屏蔽模式失败 · {e} · 切换或恢复结束后若无响应，可重新插拔 USB"));
                }
                self.source_cloaked = false;
                self.resync_at.clear();
                return (true, action);
            }
            if u.get_pending_release_mask() != 0 {
                self.source_cloaked = matches!(
                    &outcome,
                    Ok(switcher::ShieldMode::Gih | switcher::ShieldMode::HidHide)
                );
                self.resync_at.clear();
                u.set_paused(true);
                let status = outcome.err().unwrap_or_else(|| "屏蔽切换完成".into());
                notify(
                    u,
                    -1,
                    format!("{status} · 虚拟手柄释放未确认，输出保持暂停 · 切换或恢复结束后若无响应，可重新插拔 USB"),
                );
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
                    if requested.is_some_and(|mode| mode != switcher::ShieldMode::None) {
                        self.manual_native_override = true;
                        notify(u, 0, "已自动重连手柄，本次改用原生直连");
                    }
                    self.source_cloaked = false;
                    self.resync_at = vec![
                        now + std::time::Duration::from_millis(1500),
                        now + std::time::Duration::from_millis(3800),
                    ];
                    if requested == Some(switcher::ShieldMode::None) {
                        notify(u, 1, "已恢复原生直连，正在刷新映射");
                    }
                    return (true, PollAction::RestartOutputAndSync);
                }
                Err(err) => {
                    self.source_cloaked = false;
                    self.manual_native_override = true;
                    // A failed takeover must not hide the same pad on every launch.
                    let err = if requested.is_some_and(|mode| mode != switcher::ShieldMode::None)
                        && let Err(save) = switcher::set_shield_mode(switcher::ShieldMode::None)
                    {
                        format!("{err} · {save}")
                    } else { err };
                    self.resync_at = vec![now + std::time::Duration::from_millis(1500)];
                    notify(
                        u,
                        -1,
                        format!("切换屏蔽模式失败 · {err} · 正在尝试无屏蔽映射 · 切换或恢复结束后若无响应，可重新插拔 USB"),
                    );
                    return (true, PollAction::RestartOutputAndSync);
                }
            }
        }

        if !mapped::source_bridge() && !switcher::is_hidhide_only() && self.source_cloaked {
            self.source_cloaked = false;
            self.resync_at.clear();
        }
        let stage4_now = !game_mode
            && u.get_running()
            && !u.get_stopping()
            && (u.get_output_active() || u.get_output_stage() == 4);
        if stage4_now && !self.was_stage4 {
            self.was_stage4 = true;
            self.resync_at
                .push(now + std::time::Duration::from_millis(1200));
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
            || self
                .checked
                .is_some_and(|t| t.elapsed().as_secs() < interval)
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
                    "未确认 GIH 授权。请检查过滤驱动、USB 手柄和 Steam 进程。 · 切换或恢复结束后若无响应，可重新插拔 USB",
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
        if key == "accessreconnect" {
            if u.get_game_mode() || super::is_gordon(u) || crate::physical::choices().len() > 1 {
                return Err("请在全局模式下仅连接一只有线手柄".into());
            }
            return self.begin_mode_transition(u, switcher::ShieldMode::None, Cleanup::Reconnect);
        }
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
                if key == "accessrestore" { Cleanup::Forget } else { Cleanup::Keep },
            );
        }
        if key == "accessforget" {
            if self.direct || switcher::is_hidhide_only()
                || mapped::source_bridge()
                || self.is_transitioning()
                || switcher::recovery_pending()
            {
                return Err("请先点击「恢复直接访问」后再清空记忆存档".into());
            }
            crate::hid::clear_known_devices()?;
            self.refresh();
            notify(u, 1, "已清空已记忆手柄存档");
            return Ok(());
        }
        if key == "accesssource" || key == "accesshidhide" {
            // Do not tear down working direct input or save a broken preference.
            super::require_usbip()?;
            if !super::hidhide_installed() {
                return Err("HidHide 未就绪。请在「组件管理」安装 HidHide，再重试。".into());
            }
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
                notify(
                    u,
                    1,
                    "已开启 HidHide 访问限制（仅允许 Steam 与 SISR Studio）",
                );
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
        let current_active = if mapped::source_bridge() || switcher::is_hidhide_only() {
            switcher::active_shield_mode()
        } else {
            switcher::ShieldMode::None
        };
        if current_active == target && !self.is_transitioning() && (switcher::is_hidhide_only() || winusb::output_ready()) {
            if target == switcher::ShieldMode::None {
                self.manual_native_override = true;
                self.auto_shield_attempted = true;
                if switcher::shield_pref_enabled() {
                    switcher::set_shield_mode(target)?;
                }
            }
            return Ok(());
        }
        self.begin_mode_transition(u, target, Cleanup::Keep)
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

    #[cfg(test)]
    pub(super) fn draw(&self, f: &mut Frame, _busy: bool) {
        self.draw_mode(f, None, false, false);
    }

    pub(super) fn draw_mode(&self, f: &mut Frame, fixture: Option<bool>, game_mode: bool, gordon: bool) {
        let (x, w) = (209, f.w - 230);
        let is_source = mapped::source_bridge();
        let shielding = self.direct || is_source || switcher::is_hidhide_only();
        let active_mode = if is_source || switcher::is_hidhide_only() {
            switcher::active_shield_mode()
        } else {
            switcher::ShieldMode::None
        };
        let transitioning = self.is_transitioning();

        f.text(x, 56, (w - 535).max(140), 34, "实体手柄访问", 20, WHITE)
            .bold = true;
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
                        "恢复直接访问"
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
                    "恢复直接访问",
                    "accessrestore",
                    if shielding { BLUE } else { KEY },
                );
            }
        }
        Self::draw_bridge_guide(f, x, w);
        if !game_mode && !gordon && !transitioning && (!self.direct || is_source) {
            f.btn(x + w - 326, 192, 126, 32, "强制重新连接", "accessreconnect", KEY);
        }
        if let Some(status) = &self.switch_status {
            f.boxy(x, 473, w, 38, ROW);
            f.text(x + 14, 473, w - 28, 38, status, 13, CYAN);
        }
        if game_mode {
            let (status, tint) = if shielding || transitioning || self.active {
                ("Steam 游戏模式 · 等待恢复原生访问", CYAN)
            } else if gordon || fixture.unwrap_or(self.connected) {
                ("Steam 游戏模式 · 实体手柄已连接", 0x9ed474)
            } else {
                ("Steam 游戏模式 · 等待连接实体手柄", CYAN)
            };
            Self::draw_status(f, x, w, status, tint);
            return;
        }

        if gordon && !shielding && !transitioning && !self.active && !switcher::recovery_pending() {
            Self::draw_status(f, x, w, "Steam Controller (一代) · 原生直连，不支持屏蔽", 0x9ed474);
            return;
        }
        // Legacy standalone WinUSB local-layout takeover (`self.direct && !is_source`):
        // only expose `重新检测` and `恢复直接访问` until native HID is restored.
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
                    KEY,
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
                    KEY,
                );
            }
        }
        let (state, tint) = if switcher::recovery_pending() && !transitioning {
            ("手柄访问尚未恢复 · 输出已暂停", 0xffbd62)
        } else if switcher::is_hidhide_only() {
            Self::direct_headline_for(active_mode, false, !transitioning, self.connected || gordon)
        } else if self.direct || is_source {
            Self::direct_headline_for(
                active_mode,
                is_source,
                self.ready,
                self.physical_online || winusb::physical_connected(),
            )
        } else if self.active {
            ("GIH 会话已建立", 0x9ed474)
        } else if self.pending.is_some() {
            ("等待驱动确认", CYAN)
        } else if self.connected {
            ("原生 HID · 实体手柄已连接", 0x9ed474)
        } else {
            ("原生 HID · 等待连接实体手柄", CYAN)
        };
        Self::draw_status(f, x, w, state, tint);
        if self.active {
            f.btn(x + w - 176, 119, 156, 32, "恢复直接访问", "accessrelease", KEY);
        } else if self.direct && !is_source {
            // Legacy local takeover retains the actual operator diagnostics.
            f.text(x + 20, 522, w - 40, 30, &self.message, 13, INK);
            if let Some(msg) = &self.mapped_status {
                f.text(x + 20, 556, w - 40, 30, msg, 13, INK);
            }
        } else if !shielding && !self.available && self.pending.is_none() {
            if !self.message.is_empty()
                && self.message != "未检测到已核验的物理手柄。"
                && !self.message.contains("已有设备或应用规则")
            {
                f.text(x, 523, w, 30, &self.message, 13, 0xf3c475);
            }
            let count = crate::hid::known_devices().len();
            if count != 0 {
                f.text(
                    x,
                    560,
                    w - 150,
                    28,
                    format!("已记住 {count} 只手柄"),
                    13,
                    DIM,
                );
                f.btn(
                    x + w - 142,
                    560,
                    142,
                    28,
                    "清空记忆存档",
                    "accessforget",
                    KEY,
                );
            }
        }
    }

    fn draw_status(f: &mut Frame, x: i32, w: i32, state: &str, tint: u32) {
        f.boxy(x, 103, w, 64, SURF);
        f.text(x + 18, 103, 92, 64, "当前状态", 13, DIM);
        f.text(x + 118, 103, w - 310, 64, state, 16, tint).bold = true;
    }

    fn draw_bridge_guide(f: &mut Frame, x: i32, w: i32) {
        f.boxy(x, 185, w, 265, SURF);
        f.boxy(x, 185, w, 46, ROW);
        f.text(x + 18, 185, 175, 46, "三种手柄访问模式", 15, WHITE)
            .bold = true;
        f.text(x + 185, 185, w - 203, 46, "全局手柄输出：Steam Input → SISR → VIIPER（USB/IP）→ 虚拟手柄 → 游戏", 12, CYAN).kind = 21;
        for (i, (mode, route, detail)) in [
            (
                "原生 HID",
                "实体手柄 → Windows 原生驱动 → Steam Input",
                "游戏也能直接读取实体手柄。若同时识别虚拟手柄，一次按键可能响应两次。",
            ),
            (
                "HidHide",
                "实体手柄 → 原生驱动 → HidHide 过滤 → Steam Input",
                "保留原驱动。Steam 和 Studio 在允许列表中，可直接读取手柄。游戏看不到实体手柄。",
            ),
            (
                "GIH",
                "有线手柄 → WinUSB → GIH 中转手柄 → Steam Input",
                "GIH.Switch 将所选手柄切到 WinUSB，游戏无法通过原驱动读取它。仅支持兼容的有线手柄。",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 231 + i as i32 * 60;
            if i > 0 {
                f.tile(x + 18, y, w - 36, 1, EDGE);
            }
            f.text(x + 18, y, 128, 60, mode, 15, WHITE).bold = true;
            f.text(x + 155, y + 3, w - 173, 24, route, 14, INK);
            f.text(x + 155, y + 26, w - 173, 33, detail, 12, DIM).kind = 21;
        }
        f.tile(x + 18, 411, w - 36, 1, EDGE);
        f.text(x + 18, 412, w - 36, 38,
            "切换或恢复期间请勿拔线。结束后若手柄仍无响应，可重新插拔手柄的 USB 线，再点「重新检测」。",
            12, CYAN).kind = 21;
    }

    fn direct_headline_for(
        mode: switcher::ShieldMode,
        is_source: bool,
        ready: bool,
        physical_online: bool,
    ) -> (&'static str, u32) {
        match (is_source, mode, ready, physical_online) {
            (_, switcher::ShieldMode::HidHide, false, _) => ("正在切换 HIDHIDE…", CYAN),
            (_, switcher::ShieldMode::HidHide, true, false) => {
                ("HidHide · 等待连接实体手柄", CYAN)
            }
            (_, switcher::ShieldMode::HidHide, true, true) => ("HidHide · 屏蔽运行中", 0x9ed474),
            (true, switcher::ShieldMode::Gih, false, _) => ("GIH · 正在准备中转手柄", CYAN),
            (true, switcher::ShieldMode::Gih, true, false) => ("GIH · 等待连接实体手柄", CYAN),
            (true, switcher::ShieldMode::Gih, true, true) => ("GIH · 屏蔽运行中", 0x9ed474),
            (true, _, _, _) => ("正在确认屏蔽状态", CYAN),
            (false, _, true, _) => ("WinUSB · 本地映射已连接", CYAN),
            (false, _, false, _) => ("WinUSB 输出未确认 · 请暂勿启动游戏", CYAN),
        }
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
        assert!(f.v.iter().any(|t| t.label.contains("等待连接实体手柄")));
        assert!(!f.v.iter().any(|t| t.label.contains("实体手柄已连接")));
    }

    /// Exercise the live Windows inventory without enabling either shielding mode.
    /// Run the test binary from a disposable directory with an empty Engine folder
    /// so device discovery cannot update a user's known-device list.
    #[test]
    #[ignore = "Requires a freshly restored Windows host and an isolated test directory"]
    fn restored_native_access_panel_uses_live_inventory() {
        let root = crate::root();
        assert!(root.join("Engine").is_dir() && !root.join("Data").exists());
        assert!(crate::desktop::drivers_ready(), "driver check failed");
        let mut panel = Panel::default();
        let started = Instant::now();
        loop {
            panel.refresh();
            if panel.message != "正在检测手柄访问状态…" { break; }
            assert!(started.elapsed().as_secs() < 4, "HID inventory timed out");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(!panel.direct && !panel.pending_recovery && !panel.active);
        assert!(!switcher::recovery_pending());
        let mut f = Frame { w: 1400, h: 880, ..Frame::default() };
        panel.draw_mode(&mut f, None, false, false);
        for action in ["accesssource", "accesshidhide", "accessrestore", "accessrefresh"] {
            assert!(f.v.iter().any(|tile| tile.action == action), "{action}");
        }
        let expected = if panel.connected {
            "原生 HID · 实体手柄已连接"
        } else {
            "原生 HID · 等待连接实体手柄"
        };
        assert!(f.v.iter().any(|t| t.label == expected));
        for msg in ["未检测到可用的手柄访问驱动", "无法确认已恢复", "HidHide 未就绪",
                    "无法连接手柄访问驱动", "手柄访问尚未恢复", "恢复尚未确认"] {
            assert!(!f.v.iter().any(|t| t.label.contains(msg)), "{msg}");
        }
        println!("Controller access panel: {expected}, four controls available");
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
                | "accessreconnect"
                | "accessforget"
        )));
        assert!(f.v.iter().any(|t| t.label.contains("实体手柄已连接")));
        assert!(!f.v.iter().any(|t| t.label.contains("仅连接一只")));
        for label in ["原生 HID", "HidHide", "GIH", "未检测到驱动"] {
            assert!(f.v.iter().any(|t| t.label.as_str() == label));
        }
        for (label, action) in [
            ("GIH 屏蔽模式", "accesssource"),
            ("HIDHIDE 屏蔽模式", "accesshidhide"),
            ("恢复直接访问", "accessrestore"),
            ("强制重新连接", "accessreconnect"),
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
            assert_eq!(
                f.v.iter().any(|t| t.action == "accesshidhide"),
                allow_source
            );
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
        assert!(standby == "GIH · 等待连接实体手柄");
        assert_eq!(standby_col, CYAN);
        let (active, active_col) =
            Panel::direct_headline_for(switcher::ShieldMode::Gih, true, true, true);
        assert!(active == "GIH · 屏蔽运行中");
        assert_eq!(active_col, 0x9ed474);
        let (preparing, _) =
            Panel::direct_headline_for(switcher::ShieldMode::Gih, true, false, false);
        assert!(preparing == "GIH · 正在准备中转手柄");

        let (hh_standby, hh_scol) =
            Panel::direct_headline_for(switcher::ShieldMode::HidHide, false, true, false);
        assert!(hh_standby == "HidHide · 等待连接实体手柄");
        assert_eq!(hh_scol, CYAN);
        let (hh_active, hh_acol) =
            Panel::direct_headline_for(switcher::ShieldMode::HidHide, false, true, true);
        assert!(hh_active == "HidHide · 屏蔽运行中");
        assert_eq!(hh_acol, 0x9ed474);
    }

    #[test]
    fn bridge_guide_is_identical_in_all_panel_states() {
        let mut reference = None;
        for (direct, active, connected, game) in [
            (false, false, false, false),
            (false, false, true, false),
            (true, false, true, false),
            (false, true, true, false),
            (false, false, true, true),
        ] {
            let panel = Panel {
                direct,
                active,
                connected,
                ..Panel::default()
            };
            let mut f = Frame {
                w: 1120,
                h: 720,
                ..Frame::default()
            };
            panel.draw_mode(&mut f, None, game, false);
            let guide: Vec<_> =
                f.v.iter()
                    // The reconnect action in the heading is tested separately.
                    .filter(|t| t.y >= 185 && t.y < 450 && !t.label.is_empty()
                        && t.action != "accessreconnect")
                    .map(|t| (t.x, t.y, t.label.clone()))
                    .collect();
            assert_eq!(guide.len(), 12);
            for route in ["Windows 原生驱动", "HidHide 过滤", "GIH 中转手柄", "VIIPER（USB/IP）"] {
                assert!(guide.iter().any(|(_, _, text)| text.contains(route)));
            }
            assert!(guide.iter().any(|(_, _, text)| text.contains("重新插拔") && text.contains("USB")));
            assert_eq!(&guide, reference.get_or_insert_with(|| guide.clone()));
        }
    }

    #[test]
    fn reconnect_only_offered_in_idle_global_access_view() {
        let panel = Panel::default();
        for (game, gordon, expected) in [(false,false,true),(true,false,false),(false,true,false)] {
            let mut f = Frame { w: 960, h: 720, ..Frame::default() };
            panel.draw_mode(&mut f, None, game, gordon);
            let button = f.v.iter().find(|t| t.action == "accessreconnect");
            assert_eq!(button.is_some(), expected);
            if let Some(t) = button { assert!(t.x + t.w < f.w - 211); }
        }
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
                pending_switch: Some((target, Cleanup::Keep)),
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
                "accesssource" | "accesshidhide" | "accessrestore" | "accessreconnect"
            )));
            assert!(f.v.iter().any(|t| t.label.as_str() == expected_label));
        }
    }
}

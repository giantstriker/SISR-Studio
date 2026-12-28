// The desired type drives the preview. Only the engine can commit the output
// type, and only the final request may submit a layout to Steam.
use super::*;
use std::{
    cell::Cell,
    time::{Duration, Instant},
};
// Coalesce clicks before detaching USB, and leave a settling interval
// after a superseded attach. Neither delay runs on the input thread.
fn dispatch_ready(quiet: Duration, since_attach: Option<Duration>) -> bool {
    quiet >= Duration::from_millis(200)
        && since_attach.is_none_or(|d| d >= Duration::from_millis(350))
}

// Even a matching reply can be an intermediate target of an A-B-A burst.
fn completion_ready(attached: &mut Option<Instant>, now: Instant, quiet: Duration) -> bool {
    attached.get_or_insert(now);
    dispatch_ready(quiet, None)
}

#[test]
fn a_matching_reply_during_a_burst_keeps_its_original_attach_time() {
    let now = Instant::now();
    let mut attached = None;
    for t in 0..10 {
        assert!(!completion_ready(&mut attached, now + Duration::from_millis(20*t), Duration::ZERO));
    }
    assert!(completion_ready(&mut attached, now + Duration::from_millis(380), Duration::from_millis(200)));
    assert_eq!(attached, Some(now));
}

#[test]
fn burst_waits_for_the_last_click_and_previous_usb_attach() {
    let ms = Duration::from_millis;
    for n in 0..200 {
        assert!(!dispatch_ready(ms(n), None));
    }
    assert!(dispatch_ready(ms(200), None));
    assert!(!dispatch_ready(ms(800), Some(ms(349))));
    assert!(dispatch_ready(ms(800), Some(ms(350))));
}

type Request = Rc<Cell<Option<(i32, u64)>>>;
fn current(job: (i32, u64, bool), desired: (i32, u64, bool)) -> bool {
    job == desired
}

#[derive(Debug, PartialEq)]
enum LocalAction { Cancel, Wait, Request, Confirm }

fn local_action(same_session: bool, ready: bool, actual: i32, wanted: i32) -> LocalAction {
    if !same_session { LocalAction::Cancel }
    else if !ready { LocalAction::Wait }
    else if actual == wanted { LocalAction::Confirm }
    else { LocalAction::Request }
}

#[test]
fn rapid_switch_only_confirms_the_last_ready_model_in_the_same_session() {
    use LocalAction::*;
    assert_eq!(local_action(true, true, 0, 1), Request);
    assert_eq!(local_action(true, false, 1, 2), Wait);
    assert_eq!(local_action(true, true, 1, 2), Request);
    assert_eq!(local_action(true, false, 2, 2), Wait);
    assert_eq!(local_action(true, true, 2, 2), Confirm);
    assert_eq!(local_action(false, true, 2, 2), Cancel);
}

pub fn wire(
    w: &Studio,
    regular: bool,
    state: Rc<RefCell<Editor>>,
    engine: Rc<RefCell<engine::Engine>>,
    live: Rc<RefCell<steam::Sync>>,
    request: Request,
) -> slint::Timer {
    let weak = w.as_weak();
    let last = Rc::new(Cell::new(Instant::now()));
    let (clock, queue, output, sync, session) = (
        last.clone(),
        request.clone(),
        engine.clone(),
        live.clone(),
        state.clone(),
    );
    // One timer per window. Restarting it discards the previous desired mode.
    let local = Rc::new(slint::Timer::default());
    // A separate smoke process has no output session. A physical WinUSB
    // interface owned by another instance must not freeze its preview.
    let smoke_preview = !regular && std::env::args_os().nth(1).is_some_and(|s| s == "--smoke");
    w.on_change_mode(move |mode| {
        if !(0..=2).contains(&mode) { return; }
        crate::ui_watch::mark(crate::ui_watch::Phase::Selection);
        local.stop();
        let Some(ui) = weak.upgrade() else { return };
        if !crate::hid::mapped::source_bridge()
            && (crate::hid::mapped::started() || crate::hid::switcher::taking())
        {
            use crate::hid::{mapped, switcher, winusb};
            if switcher::restoring() { return; }
            let id = mapped::session_id();
            let weak = ui.as_weak();
            let timer = Rc::downgrade(&local);
            let since = Instant::now();
            notify(&ui, 0, "正在切换虚拟手柄，保留当前映射");
            local.start(slint::TimerMode::Repeated, Duration::from_millis(100), move || {
                let Some(timer) = timer.upgrade() else { return };
                let Some(ui) = weak.upgrade() else { timer.stop(); return };
                let same = id == mapped::session_id() && !mapped::source_bridge()
                    && !switcher::restoring() && switcher::taking();
                match local_action(same, winusb::output_ready(), mapped::model(), mode) {
                    LocalAction::Cancel => timer.stop(),
                    LocalAction::Confirm => {
                        timer.stop();
                        ui.set_mode(mode);
                        notify(&ui, 0, "虚拟手柄已切换");
                    }
                    _ if since.elapsed() >= Duration::from_secs(15) => {
                        timer.stop();
                        notify(&ui, -1, "未确认虚拟手柄切换，请检查输出");
                    }
                    LocalAction::Request if dispatch_ready(since.elapsed(), None) => { mapped::request(mode); }
                    LocalAction::Request => (),
                    LocalAction::Wait => (),
                }
            });
            return;
        }
        if !smoke_preview && crate::hid::switcher::blocks_output() {
            notify(&ui, 0, "正在切换 GIH 屏蔽，请稍候");
            return;
        }
        let Ok(ed) = session.try_borrow() else { return };
        if queue.get().map_or(
                ui.get_mode() == mode && !crate::ps::family_changed(mode, ui.get_game_mode()) && !output.borrow().failed_switch(),
                |(target, _)| target == mode,
            )
        {
            return;
        }
        if !regular {
            if let Err(e) = output.borrow_mut().mode(&ui, mode) {
                notify(&ui, -1, e)
            }
            return;
        }
        if ui.get_stopping()
            || ui.get_dirty()
            || ed.sync_blocked
            || ui.get_timeline()
            || ed.profile.text != ed.base
        {
            notify(
                &ui,
                -1,
                if ui.get_stopping() {
                    "输出正在停止，请稍后再切换"
                } else {
                    "请先保存或撤销当前修改，再切换手柄类型"
                },
            );
            return;
        }
        sync.borrow_mut().cancel();
        queue.set(Some((mode, ed.version)));
        clock.set(Instant::now());
        // display_mode() previews target_mode during debounce. Keep the
        // confirmed family if a layout edit cancels before dispatch, so
        // selecting the same target again still reaches the engine.
        ui.set_target_mode(mode);
        ui.set_sync_result(0);
        ui.set_status(format!("正在切换至 {}…", ["Xbox", "PS", "NS"][mode as usize]).into());
    });
    let weak = w.as_weak();
    let timer = slint::Timer::default();
    let mut last_ps = crate::ps::wanted(1);
    let mut last_ns = crate::ps::wanted(2);
    let mut dispatched = None;
    let mut attached: Option<Instant> = None;
    let mut followup_sync: Vec<Instant> = Vec::new();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(20),
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let Some((mode, version)) = request.get() else {
                let now = Instant::now();
                if !followup_sync.is_empty() && now >= followup_sync[0] {
                    followup_sync.retain(|t| *t > now);
                    if !ui.get_modal()
                        && !ui.get_timeline()
                        && !ui.get_dirty()
                        && let Ok(ed) = state.try_borrow()
                        && !ed.sync_blocked
                        && let Some(path) = ed.path.clone()
                        && ed.profile.text == ed.base
                    {
                        live.borrow_mut().send(&ui, &path, ed.version);
                    }
                }
                let wanted = crate::ps::target(1, ui.get_game_mode());
                if regular
                    && last_ps != wanted
                    && ui.get_startup_check().is_empty()
                    && !ui.get_dirty()
                    && !ui.get_timeline()
                    && !ui.get_stopping()
                    && !ui.get_modal()
                {
                    last_ps = wanted;
                    if ui.get_mode() == 1 && crate::ps::changed(ui.get_game_mode()) {
                        ui.invoke_change_mode(1);
                        return;
                    }
                }
                let wanted_ns = crate::ps::target(2, ui.get_game_mode());
                if regular
                    && last_ns != wanted_ns
                    && ui.get_startup_check().is_empty()
                    && !ui.get_dirty()
                    && !ui.get_timeline()
                    && !ui.get_stopping()
                    && !ui.get_modal()
                {
                    last_ns = wanted_ns;
                    if ui.get_mode() == 2 && crate::ps::ns_changed(ui.get_game_mode()) {
                        ui.invoke_change_mode(2);
                        return;
                    }
                }
                let due = live.borrow().needs_fast_tick();
                if due
                    && !ui.get_modal()
                    && !ui.get_timeline()
                    && let Ok(mut ed) = state.try_borrow_mut()
                    && !ed.sync_blocked
                    && ed.path.is_some()
                    && ed.profile.text == ed.base
                {
                    live.borrow_mut().tick(&ui, &mut ed);
                }
                return;
            };
            followup_sync.clear();
            let game = ui.get_game_mode();
            if ui.get_stopping() {
                dispatched = None;
                request.set(None);
                ui.set_target_mode(-1);
                return;
            }
            if engine.borrow().changing() {
                return;
            }
            let Ok(mut ed) = state.try_borrow_mut() else {
                return;
            };
            let finish = || {
                request.set(None);
                ui.set_target_mode(-1);
            };
            let fail = |msg: String| {
                finish();
                ui.set_sync_result(-1);
                notify(&ui, -1, msg);
            };
            if ed.version != version
                || ui.get_dirty()
                || ui.get_timeline()
                || ui.get_stopping()
                || ed.base != ed.profile.text
            {
                dispatched = None;
                fail("布局或输出状态已改变，已取消待应用的切换".into());
                return;
            }
            if dispatched.is_some() {
                // A -> B -> A can momentarily match the completion of the
                // first A. Do not submit a Steam layout during a click burst.
                if !completion_ready(&mut attached, Instant::now(), last.get().elapsed()) {
                    return;
                }
            }
            if let Some(target) = dispatched.take() {
                if !current(target, (mode, version, game)) {
                    return;
                }
                if engine.borrow().failed_switch() || ui.get_mode() != mode || crate::ps::family_changed(mode, ui.get_game_mode()) {
                    fail("未确认 Windows 已切换到目标手柄，已暂停布局同步，请重新选择型号".into());
                    return;
                }
            } else {
                if !dispatch_ready(last.get().elapsed(), attached.map(|t| t.elapsed())) {
                    return;
                }
                if let Err(e) = engine.borrow_mut().mode(&ui, mode) {
                    fail(e);
                    return;
                }
                if engine.borrow().changing() {
                    attached = None;
                    dispatched = Some((mode, version, game));
                    return;
                }
            }
            finish();
            let now = Instant::now();
            followup_sync = vec![
                now + Duration::from_millis(900),
                now + Duration::from_millis(2200),
            ];
            if !game && ui.get_mode() == mode {
                let data_dir = root().join("Data");
                // Persist confirmed requests in UI order; a detached worker could
                // overwrite a later successful selection during rapid switching.
                if let Err(e) = desktop::update_setting(&data_dir, "GlobalOutputMode", mode.into()) {
                    ui.set_status(format!("已切换手柄，但未能保存输出偏好 · {e}").into());
                }
            }
            // Commit only once the final requested device has actually switched.
            if ed.path.is_some() {
                crate::ui_watch::mark(crate::ui_watch::Phase::Layout);
                let (doc, _) = match catalog::for_output(&ed, mode, game) {
                    Ok(pair) => pair,
                    Err(e) => {
                        fail(format!("手柄已切换，布局未应用 · {e}"));
                        return;
                    }
                };
                if doc.path.is_none() {
                    return;
                }
                if ed.path != doc.path || ed.base != doc.base {
                    *ed = doc;
                    ed.draw(&ui, ui.get_set_index() as usize);
                }
                crate::ui_watch::mark(crate::ui_watch::Phase::SteamSync);
                live.borrow_mut().select(&ui, &ed, false);
            } else {
                ui.set_status("已选择手柄类型，等待选择布局".into());
            }
        },
    );
    timer
}

#[test]
fn stale_layout_jobs_never_apply() {
    assert!(current((2, 42, false), (2, 42, false)));
    for request in [(0, 42, false), (2, 43, false), (2, 42, true)] {
        assert!(!current((2, 42, false), request))
    }
}

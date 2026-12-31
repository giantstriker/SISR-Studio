use crate::{engine, notify, steam, ui::Studio};
use slint::{ComponentHandle, Timer, TimerMode};
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    Enter,
    Wait,
    Drain,
    Restore,
    Done,
}

#[cfg(test)]
fn advance(step: Step, game: bool, ready: bool, expired: bool, busy: bool) -> Step {
    match step {
        Step::Enter => Step::Wait,
        Step::Wait if ready || expired => {
            if game && busy {
                Step::Drain
            } else {
                Step::Restore
            }
        }
        Step::Drain if !busy || expired => Step::Restore,
        Step::Restore => Step::Done,
        _ => step,
    }
}

fn retry_idle(running: bool, stopping: bool, blocked: bool, recovering: bool) -> bool {
    !running && !stopping && !blocked && !recovering
}

#[test]
fn startup_retry_never_interrupts_enumeration_or_restore() {
    assert!(retry_idle(false, false, false, false));
    assert!(!retry_idle(true, false, false, false));
    assert!(!retry_idle(false, true, false, false));
    assert!(!retry_idle(false, false, true, false));
    assert!(!retry_idle(false, false, false, true));
}

fn global(w: &Studio) -> Result<(), String> {
    if crate::hid::winusb::input_stopped() { return Ok(()); }
    if !engine::steam_session() {
        return Err("全局输出需要从 Steam 启动 SISR Studio".into());
    }
    w.set_paused(false);
    if !w.get_running() && !w.get_stopping() {
        w.invoke_toggle();
    }
    let weak = w.as_weak();
    std::thread::spawn(move || {
        if let Err(e) = steam::output_gate(false) {
            let _ = weak.upgrade_in_event_loop(move |w| {
                notify(&w, -1, format!("恢复 Steam 输入状态未确认 · {e}"));
            });
        }
    });
    if !w.get_running() {
        return Err(w.get_status().to_string());
    }
    Ok(())
}

// The temporary mode owns no editor, pending paste or saved preference.
// Only the restored mode may follow or apply a user's layout.
pub fn start(w: &Studio, game: bool) -> std::rc::Rc<Timer> {
    crate::hid::init_monitor();
    let timer = std::rc::Rc::new(Timer::default());
    if game {
        w.set_game_mode(true);
        w.set_startup_check("".into());
        if crate::hid::winusb::attached()
            || crate::hid::mapped::source_bridge()
            || crate::hid::switcher::taking()
        {
            crate::hid::mapped::disable_source_bridge();
            let _ = crate::hid::switcher::restore();
        }
        return timer;
    }
    let stop = std::rc::Rc::downgrade(&timer);
    let weak = w.as_weak();
    let since = Cell::new(Instant::now());
    w.set_game_mode(false);
    w.set_startup_check("正在检测实体手柄…".into());
    timer.start(TimerMode::Repeated, Duration::from_millis(60), move || {
        let Some(w) = weak.upgrade() else { return };
        if !crate::hid::first_scan_done() && since.get().elapsed() < Duration::from_millis(600) {
            return;
        }
        w.set_startup_check("".into());
        if let Some(t) = stop.upgrade() {
            t.stop();
        }
        if w.get_game_mode() {
            return;
        }
        if crate::hid::switcher::shield_pref_enabled() && crate::desktop::drivers_ready() {
            // `access::Panel::poll` drives the unified zero-exit clean-slate shielding
            // transition pipeline and starts `Engine` + Steam sync as soon as `output_ready()` settles.
        } else if let Err(e) = global(&w) {
            notify(&w, -1, e);
        }
        // The engine owns recovery of a running output. Toggling it off here
        // used to interrupt Steam enumeration before its own watchdog fired.
        if !engine::steam_session() { return; }
        let retry_weak = w.as_weak();
        let keep = stop.clone();
        let deadline = Instant::now() + Duration::from_secs(45);
        if let Some(timer) = stop.upgrade() {
            timer.start(TimerMode::Repeated, Duration::from_secs(3), move || {
                let Some(w) = retry_weak.upgrade() else { return };
                if w.get_game_mode() || crate::hid::winusb::input_stopped()
                    || w.get_pending_release_mask() != 0 || Instant::now() >= deadline
                    || w.get_output_active() || w.get_output_stage() == 4
                {
                    if let Some(t) = keep.upgrade() { t.stop(); }
                    return;
                }
                if retry_idle(w.get_running(), w.get_stopping(),
                    crate::hid::switcher::blocks_output(), crate::hid::switcher::transitioning())
                    && crate::desktop::usbip_installed()
                {
                    let _ = global(&w);
                }
            });
        }
    });
    timer
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn returns_once_after_confirmation_or_timeout() {
        for game in [false, true] {
            for ready in [false, true] {
                let tick = |s, r, e, b| advance(s, game, r, e, b);
                assert_eq!(tick(Step::Enter, false, false, false), Step::Wait);
                assert_eq!(tick(Step::Wait, false, false, true), Step::Wait);
                let s = tick(Step::Wait, ready, !ready, game);
                if game {
                    assert_eq!(s, Step::Drain);
                    assert_eq!(tick(s, false, false, true), Step::Drain);
                    assert_eq!(tick(s, false, true, true), Step::Restore);
                    assert_eq!(tick(s, false, false, false), Step::Restore);
                } else {
                    assert_eq!(s, Step::Restore);
                }
                assert_eq!(tick(Step::Restore, true, false, false), Step::Done);
                assert_eq!(tick(Step::Done, true, true, true), Step::Done);
            }
        }
    }
}

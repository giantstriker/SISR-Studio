use crate::{engine, notify, steam, ui::Studio};
use slint::{ComponentHandle, Timer, TimerMode};
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    Enter,
    Wait,
    Drain,
    Restore,
    Done,
}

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

fn global(w: &Studio) -> Result<(), String> {
    if !engine::steam_session() {
        return Err("全局输出需要从 Steam 启动 SISR Studio".into());
    }
    if let Err(e) = steam::output_gate(false) {
        w.set_paused(true);
        return Err(e);
    }
    w.set_paused(false);
    if !w.get_running() && !w.get_stopping() {
        w.invoke_toggle();
    }
    if !w.get_running() {
        return Err(w.get_status().to_string());
    }
    Ok(())
}

// The temporary mode owns no editor, pending paste or saved preference.
// Only the restored mode may follow or apply a user's layout.
pub fn start(w: &Studio, game: bool) -> std::rc::Rc<Timer> {
    let timer = std::rc::Rc::new(Timer::default());
    let stop = std::rc::Rc::downgrade(&timer);
    let weak = w.as_weak();
    let phase = Cell::new(Step::Enter);
    let since = Cell::new(Instant::now());
    let started = Cell::new(false);
    let confirmed = Cell::new(false);
    let pending = std::cell::RefCell::new(None::<std::thread::JoinHandle<bool>>);
    let target = if game { Some(crate::ps::wanted(w.get_mode())) } else { None };
    w.set_startup_check("正在检查 Steam 手柄连接…".into());
    timer.start(TimerMode::Repeated, Duration::from_millis(120), move || {
        let Some(w) = weak.upgrade() else { return };
        let busy = w.get_running() || w.get_stopping();
        let elapsed = since.get().elapsed();
        let mut expired = elapsed >= Duration::from_secs(5);
        match phase.get() {
            Step::Enter => {
                w.set_game_mode(!game);
                if game {
                    w.set_startup_check("全局模式 · 正在连接虚拟手柄…".into());
                    started.set(global(&w).is_ok());
                } else {
                    w.set_startup_check("游戏模式 · 正在检查实体手柄…".into());
                }
            }
            Step::Wait => {
                let ready = !game
                    || (w.get_running()
                        && !w.get_stopping()
                        && w.get_output_stage() == 4
                        && w.get_target_mode() < 0
                        && Some(crate::ps::wanted(w.get_mode())) == target);
                let mut job = pending.borrow_mut();
                if job.as_ref().is_some_and(|j| j.is_finished()) {
                    confirmed.set(job.take().unwrap().join().unwrap_or(false) && ready);
                }
                if game && (!started.get() || !busy) {
                    expired = true;
                }
                if !game && elapsed >= Duration::from_millis(1200) {
                    expired = true;
                }
                if ready && !confirmed.get() && !expired && job.is_none() {
                    let id = steam::app(!game).or_else(|| steam::app(false));
                    if let Some(id) = id {
                        *job = Some(std::thread::spawn(move || steam::startup_probe(id, target)));
                    } else if !game {
                        expired = true;
                    }
                }
                if game && (confirmed.get() || expired) && busy {
                    w.set_startup_check("正在停止临时输出，恢复游戏模式…".into());
                    if started.get() && !w.get_stopping() {
                        w.invoke_toggle();
                    }
                }
            }
            Step::Drain => {}
            Step::Restore => {
                w.set_game_mode(game);
                w.set_startup_check("".into());
                if game && busy {
                    notify(&w, -1, "已恢复游戏模式，虚拟输出仍在停止中");
                } else if !game {
                    if let Err(e) = global(&w) {
                        notify(&w, -1, e);
                    }
                } else if !confirmed.get() {
                    notify(&w, 0, "已恢复游戏模式，未确认临时虚拟手柄连接");
                }
                if let Some(timer) = stop.upgrade() {
                    timer.stop();
                }
            }
            Step::Done => return,
        }
        let next = advance(phase.get(), game, confirmed.get(), expired, busy);
        if phase.replace(next) != next {
            since.set(Instant::now());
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

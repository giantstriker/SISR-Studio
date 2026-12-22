// The desired type drives the preview. Only the engine can commit the output
// type, and only the final request may submit a layout to Steam.
use super::*;
use std::{
    cell::Cell,
    thread,
    time::{Duration, Instant},
};
type Request = Rc<Cell<Option<(i32, u64)>>>;
type Prepared = Result<(Editor, bool), String>;
struct Job {
    target: i32,
    version: u64,
    game: bool,
    task: thread::JoinHandle<Prepared>,
}

fn current(job: (i32, u64, bool), desired: (i32, u64, bool)) -> bool {
    job == desired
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
    w.on_change_mode(move |mode| {
        let Some(ui) = weak.upgrade() else { return };
        let Ok(ed) = session.try_borrow() else { return };
        if !(0..=2).contains(&mode)
            || queue.get().map_or(
                ui.get_mode() == mode && !(mode == 1 && crate::ps::changed(ui.get_game_mode())),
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
        ui.set_target_mode(mode);
        ui.set_sync_result(0);
        ui.set_status(format!("正在切换至 {}…", ["Xbox", "PS", "NS"][mode as usize]).into());
    });
    let weak = w.as_weak();
    let timer = slint::Timer::default();
    let mut job: Option<Job> = None;
    let mut last_ps = crate::ps::wanted(1);
    let mut dispatched = None;
    let mut prepared: Option<(Editor, bool)> = None;
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(40),
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let Some((mode, version)) = request.get() else {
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
            let game = ui.get_game_mode();
            if engine.borrow().changing() || job.as_ref().is_some_and(|j| !j.task.is_finished()) {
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
                job = None;
                prepared = None;
                dispatched = None;
                fail("布局或输出状态已改变，已取消待应用的切换".into());
                return;
            }
            if let Some(j) = job.take() {
                let applicable = current((j.target, j.version, j.game), (mode, version, game));
                let result = j
                    .task
                    .join()
                    .unwrap_or_else(|_| Err("布局读取线程异常退出".into()));
                if !applicable {
                    return;
                }
                match result {
                    Ok(doc) => prepared = Some(doc),
                    Err(e) => {
                        fail(format!("无法切换手柄布局 · {e}"));
                        return;
                    }
                }
            }
            if let Some(target) = dispatched.take() {
                if target != mode {
                    prepared = None;
                    return;
                }
                if ui.get_mode() != mode || (mode == 1 && crate::ps::changed(ui.get_game_mode())) {
                    prepared = None;
                    fail("虚拟手柄未完成切换，请重试".into());
                    return;
                }
            } else {
                if last.get().elapsed() < Duration::from_millis(60) {
                    return;
                }
                if prepared.is_none()
                    && let Some(path) = ed.path.clone()
                {
                    let expected = ed.base.clone();
                    let legacy = ed.legacy.clone();
                    job = Some(Job {
                        target: mode,
                        version,
                        game,
                        task: thread::spawn(move || {
                            let mut source = Editor::load(&path)?;
                            if source.base != expected {
                                return Err("源布局已被其他程序更改".into());
                            }
                            source.legacy = legacy;
                            catalog::for_output(&source, mode, game)
                        }),
                    });
                    return;
                }
                if ui.get_mode() != mode || (mode == 1 && crate::ps::changed(ui.get_game_mode())) {
                    if let Err(e) = engine.borrow_mut().mode(&ui, mode) {
                        prepared = None;
                        fail(e);
                        return;
                    }
                    if engine.borrow().changing() {
                        dispatched = Some(mode);
                        return;
                    }
                }
            }
            finish();
            if let Some((doc, created)) = prepared.take() {
                let Some(path) = doc.path.as_ref() else {
                    return;
                };
                if !catalog::is_current_layout(path, game)
                    || fs::read_to_string(path).ok().as_ref() != Some(&doc.base)
                {
                    fail("切换期间目标布局已改变，未提交至 Steam".into());
                    return;
                }
                if ed.path != doc.path || ed.base != doc.base {
                    *ed = doc;
                    ed.draw(&ui, ui.get_set_index() as usize);
                }
                if created {
                    ui.invoke_refresh()
                }
                live.borrow_mut().select(&ui, &ed, created);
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

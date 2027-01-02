//! Temporary, keyboard-invoked game layout on the normal Studio editor.
//! Never parent to a game, modify another window, or duplicate the sync state.
#[cfg(test)]
mod session_test;
mod view;
mod window;
pub(crate) use window::{has_focus, load_shortcut, start_brake};
pub(super) use window::{assign, emergency_key, display_key, assign_stop};

use super::{Desk, State, Studio, cancel_pointer};
use crate::{
    catalog::{self, GameIdentity},
    load_mode_for, steam,
};
use slint::ComponentHandle;
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};
pub(super) use view::{header, prompt, settings};
use window::{Placement, Shortcut, Target};

pub(super) const SCOPES: [&str; 2] = ["仅 Steam 游戏", "Steam 游戏及自定义游戏"];
pub(super) const PAGE_SIZE: usize = 7;

pub(super) fn normalized(path: &str) -> String {
    path.trim_start_matches(r"\\?\").replace('/', "\\").to_lowercase()
}

pub(super) fn listed(games: &[String], image: &str) -> bool {
    let key = normalized(image);
    !key.is_empty() && games.iter().any(|p| normalized(p) == key)
}

pub(crate) fn custom_paths(value: &serde_json::Value) -> Vec<String> {
    let mut games = Vec::new();
    for path in value.as_array().into_iter().flatten().filter_map(|v| v.as_str()) {
        if std::path::Path::new(path).is_absolute() && path.to_ascii_lowercase().ends_with(".exe")
            && !listed(&games, path) {
            games.push(path.to_owned());
        }
    }
    games
}

#[test]
fn custom_games_require_a_full_executable_path() {
    let games = custom_paths(&serde_json::json!(["C:/One/Game.exe","c:/one/game.EXE","Game.exe","D:/Other.txt",false]));
    assert_eq!(games.len(),1);
    assert!(listed(&games, r"C:\ONE\Game.exe"));
    assert!(!listed(&games, "C:/Two/Game.exe"));
    assert!(!listed(&games, ""));
}

const CHOOSE: i32 = 1;
const BLOCKED: i32 = 2;
const ENTER: i32 = 3;
const RETRY: i32 = 4;

pub(super) fn prompt_action(u: &Studio, id: &str) -> bool {
    if id == "panelback" || (id == "escape" && u.get_panel_prompt() != 0) {
        u.set_panel_return(true);
        return true;
    }
    match (u.get_panel_prompt(), id) {
        (CHOOSE, "panelglobal") if !u.get_game_mode() => u.set_panel_prompt(0),
        (CHOOSE, "panelgame") if !u.get_game_mode() => u.set_panel_prompt(ENTER),
        (BLOCKED, "panelretry") => u.set_panel_prompt(RETRY),
        (ENTER, action) if action == format!("selectgame:{}", u.get_panel_app()) => return false,
        (0, _) => return false,
        _ => {}
    }
    true
}

pub(crate) fn foreground_game() -> Option<GameIdentity> {
    let target = Target::current()?;
    let game = catalog::game_for_pid(target.pid)?;
    (Target::current() == Some(target)).then_some(game)
}

pub(crate) fn can_follow(u: &Studio) -> bool {
    u.get_startup_check().is_empty()
        && !u.get_timeline()
        && !u.get_modal()
        && !u.get_dirty()
        && !u.get_busy()
        && !u.get_block_sync()
        && u.get_pointer_owner() == 0
        && !u.get_stopping()
        && u.get_target_mode() < 0
}

fn matching(u: &Studio, ed: &crate::Editor, game: GameIdentity) -> bool {
    u.get_game_mode()
        && u.get_layout_game_id() == game.app as i32
        && game.current()
        && ed
            .path
            .as_deref()
            .is_some_and(|path| catalog::is_current_layout(path, true))
}

pub(crate) fn can_replace(u: &Studio, ed: &crate::Editor, sync: &steam::Sync) -> bool {
    ed.saved == ed.profile.text
        && !sync.editing_in_steam()
        && !(sync.pending_write() && catalog::still_selected(u.get_layout_game_id() as u32))
}

/// Automatically change only the editable document. Refresh Steam's active
/// choice first, and keep its existing mapping when the user merely Alt+Tabs.
pub(crate) fn follow(
    u: &Studio,
    state: &State,
    live: &Rc<RefCell<steam::Sync>>,
    game: GameIdentity,
) -> Result<(), String> {
    if !u.get_game_mode() || !can_follow(u) {
        return Ok(());
    }
    let Ok(mut ed) = state.try_borrow_mut() else {
        return Ok(());
    };
    let Ok(mut sync) = live.try_borrow_mut() else {
        return Ok(());
    };
    let same = matching(u, &ed, game);
    let new_pad = crate::pads::detected_physical_mode(u).is_some_and(|m| m != u.get_mode());
    if same && !new_pad {
        return Ok(());
    }
    if !can_replace(u, &ed, &sync) {
        return Ok(());
    }
    if same {
        return crate::load_mode(u, &mut ed, &mut sync, true);
    }
    let prior = catalog::selected_game();
    catalog::select_foreground(game)?;
    if let Err(error) = load_mode_for(u, &mut ed, &mut sync, true, Some(game)) {
        if let Some(id) = prior {
            let _ = catalog::select_game(id);
        }
        return Err(format!("切换游戏布局失败 · {error}"));
    }
    Ok(())
}

pub(super) struct PendingReturn {
    version: u64,
    app: i32,
    game: bool,
    sent: Instant,
}

impl PendingReturn {
    pub(super) fn new(u: &Studio, version: u64) -> Self {
        Self { version, app: u.get_panel_app(), game: u.get_game_mode(), sent: Instant::now() }
    }
    // Some(true) means return now, None means keep waiting, Some(false) cancels.
    fn check(&self, version: u64, app: i32, game: bool, clean: bool, result: i32) -> Option<bool> {
        if !clean || self.version != version || app == 0 || app != self.app || self.game != game
            || self.sent.elapsed() >= Duration::from_secs(12) {
            return Some(false);
        }
        (result != 2).then_some(matches!(result, 1 | 3))
    }
}

#[test]
fn return_only_on_a_matching_confirmed_request() {
    let pending = PendingReturn { version: 11, app: 77, game: true, sent: Instant::now() };
    assert_eq!(pending.check(11,77,true,true,2), None);
    for result in [-2,-1,0,1,3,4] {
        assert_eq!(pending.check(11,77,true,true,result), Some(matches!(result,1 | 3)));
        assert_eq!(pending.check(12,77,true,true,result), Some(false));
        assert_eq!(pending.check(11,78,true,true,result), Some(false));
        assert_eq!(pending.check(11,77,false,true,result), Some(false));
        assert_eq!(pending.check(11,77,true,false,result), Some(false));
    }
    let expired = PendingReturn { sent: Instant::now() - Duration::from_secs(13), ..pending };
    assert_eq!(expired.check(11,77,true,true,3), Some(false));
}

struct Session {
    placement: Placement,
    game: Option<GameIdentity>,
    checked: Instant,
    previous_page: i32,
    // Retain a stopped monitor's graph and controls while the panel is up.
    monitor: Option<Box<super::motion_view::Monitor>>,
    scroll: i32,
}

fn repaint(u: &Studio, d: &mut Desk, state: &State) {
    if let Ok(ed) = state.try_borrow() {
        d.paint(u, &ed.profile);
        d.last = super::signature(u);
    } else {
        d.last.clear();
    }
    u.window().request_redraw();
}

impl Session {
    fn open(
        u: &Studio,
        d: &mut Desk,
        state: &State,
        key: &Shortcut,
        target: Target,
        game: Option<GameIdentity>,
    ) -> Option<Self> {
        if game.is_none() && u.get_game_mode() { return None; }
        if !u.get_startup_check().is_empty()
            || u.get_busy()
            || d.installer.is_some()
            || d.pending_mode.get().is_some()
            || d.ms_calib_open
            || d.guide.enabled
            || u.get_pointer_owner() != 0
            || d.listen
            || !d.edit.is_empty()
        {
            return None;
        }
        let page = u.get_page();
        if page != 0 && (u.get_modal() || u.get_timeline() || d.motion_running()) {
            return None;
        }
        // Revalidate after opening, before allowing any user-initiated change.
        // -1 marks a global-only panel with no Steam identity. Never pass
        // this sentinel into layout selection or VDF synchronization.
        u.set_panel_app(game.map_or(-1, |g| g.app as i32));
        let Some(placement) = key.open(u, target) else {
            u.set_panel_app(0);
            u.set_status("无法显示游戏浮窗，请使用窗口化或无边框全屏".into());
            return None;
        };
        u.set_covered(false);
        let session = Self {
            placement,
            game,
            checked: Instant::now(),
            previous_page: page,
            monitor: d.scope.take(),
            scroll: d.scroll,
        };
        u.set_panel_return(false);
        u.set_panel_name(game.map_or_else(|| target.app_name(), |g| catalog::title(&g.app.to_string())).into());
        if page != 0 {
            d.scroll = 0;
            u.set_page(0);
        }
        if game.is_none() || (!u.get_game_mode() && catalog::shared::attached()) {
            u.set_panel_prompt(0);
        } else if let Some(game) = game.filter(|_| u.get_game_mode()) {
            let result = follow(u, state, &d.live, game);
            let same = state.try_borrow().is_ok_and(|ed| matching(u, &ed, game));
            if let Err(error) = result {
                u.set_status(error.into());
            }
            u.set_panel_prompt(if same { 0 } else { BLOCKED });
        } else {
            u.set_panel_prompt(CHOOSE);
        }
        // A real switch of foreground took place. No pointer grab or preview
        // from the previous placement should survive a resize.
        d.preview = None;
        // Resolve the custom menu before preparing the first (cloaked)
        // frame. No second paint or transient desktop layout on reveal.
        d.overlay_exe = if game.is_none() { normalized(&target.image()) } else { String::new() };
        if game.is_none() {
            d.group_exe.clone_from(&d.overlay_exe);
        }
        repaint(u, d, state);
        session.placement.frame_ready(u);
        Some(session)
    }

    fn applied(&self, u: &Studio, desk: &Rc<RefCell<Desk>>, state: &State) -> bool {
        let Ok(mut d) = desk.try_borrow_mut() else { return false; };
        let Some(request) = &d.return_after_apply else { return false; };
        let Ok(ed) = state.try_borrow() else { return false; };
        let clean = !u.get_dirty() && !u.get_document_changed() && !ed.sync_blocked
            && !u.get_modal() && !u.get_timeline() && u.get_target_mode() < 0
            && u.get_panel_prompt() == 0 && u.get_pointer_owner() == 0
            && (!u.get_game_mode() || u.get_layout_game_id() == u.get_panel_app());
        let Some(ok) = request.check(ed.version, u.get_panel_app(), u.get_game_mode(), clean, u.get_sync_result()) else {
            return false;
        };
        d.return_after_apply = None;
        d.last.clear();
        ok && self.game.is_none_or(|game| catalog::game_for_pid(self.placement.target.pid) == Some(game))
    }

    fn tick(&mut self, u: &Studio, desk: &Rc<RefCell<Desk>>, state: &State) -> bool {
        if !u.get_panel_enabled() || !self.placement.in_scope() || !self.placement.track(u) {
            return false;
        }
        let Some(game) = self.game else {
            return !u.get_game_mode() && u.get_panel_prompt() == 0;
        };
        let request = u.get_panel_prompt();
        if self.checked.elapsed() >= Duration::from_millis(500) || matches!(request, ENTER | RETRY)
        {
            self.checked = Instant::now();
            if catalog::game_for_pid(self.placement.target.pid) != Some(game) {
                return false;
            }
            if matches!(request, ENTER | RETRY) {
                if request == ENTER {
                    // The existing explicit mode switch performs all normal
                    // draft, device cleanup and preference checks.
                    u.invoke_operate(format!("selectgame:{}", game.app).into(), 0);
                } else if let Ok(d) = desk.try_borrow()
                    && let Err(err) = follow(u, state, &d.live, game)
                {
                    u.set_status(err.into());
                }
                let ready = state
                    .try_borrow()
                    .is_ok_and(|ed| matching(u, &ed, game));
                u.set_panel_prompt(if ready {
                    0
                } else if u.get_game_mode() {
                    BLOCKED
                } else {
                    CHOOSE
                });
                if let Ok(mut d) = desk.try_borrow_mut() {
                    repaint(u, &mut d, state);
                }
            }
            if u.get_panel_prompt() == 0
                && u.get_game_mode()
                && (u.get_layout_game_id() != game.app as i32
                    || !catalog::still_selected(game.app))
            {
                return false;
            }
        }
        true
    }

    fn close(self, u: &Studio, d: &mut Desk, state: &State, explicit: bool) {
        u.set_panel_app(0);
        d.return_after_apply = None;
        if matches!(d.popup.as_str(),"files"|"linked"|"linkadd"|"linkremove"|"details"|"syncinfo"){
            d.popup.clear();
            d.menu_scroll=0;
        }
        d.overlay_exe.clear();
        u.set_panel_name("".into());
        u.set_panel_return(false);
        u.set_panel_prompt(0);
        d.preview = None;
        d.listen = false;
        d.guide.enabled = false;
        d.guide.hide();
        if self.previous_page != 0 && !u.get_timeline() && !u.get_modal() && d.edit.is_empty() {
            u.set_page(self.previous_page);
            d.scroll = self.scroll;
        }
        d.scope = self.monitor;
        self.placement.close(u, explicit);
        repaint(u, d, state);
    }
}

fn allowed(scope: i32, steam_mode: bool, steam: bool, detected: bool) -> bool {
    steam || (!steam_mode && scope == 1 && detected)
}

#[test]
fn scope_cannot_redirect_a_steam_layout_to_an_unrelated_app() {
    for scope in 0..=2 {
        assert!(allowed(scope, true, true, false));
        assert!(allowed(scope, false, true, false));
        assert!(!allowed(scope, true, false, true));
        assert_eq!(allowed(scope, false, false, true), scope == 1);
        assert!(!allowed(scope, false, false, false));
    }
}

struct Candidate {
    target: Target,
    scope: i32,
    detected: bool,
    game: Option<GameIdentity>,
    checked: Instant,
}

pub(crate) fn wire(u: &Studio, d: &Rc<RefCell<Desk>>, state: &State) -> Rc<slint::Timer> {
    let (ui, desk, state) = (u.as_weak(), Rc::downgrade(d), Rc::downgrade(state));
    let mut key: Option<Shortcut> = None;
    let mut session: Option<Session> = None;
    let mut candidate: Option<Candidate> = None;
    let mut away = None;
    let mut next_cover_check = Instant::now();
    let mut image_cache: Option<(Target, String, Instant)> = None;
    let timer = Rc::new(slint::Timer::default());
    let speed = Rc::downgrade(&timer);
    let idle = Duration::from_millis(175);
    let active = Duration::from_millis(24);
    let armed = Duration::from_millis(32);
    let pace = move |interval| {
        if let Some(timer) = speed.upgrade()
            && timer.interval() != interval
        {
            timer.set_interval(interval);
        }
    };
    let tick = RefCell::new(move || {
        let (Some(u), Some(desk), Some(state)) = (ui.upgrade(), desk.upgrade(), state.upgrade())
        else {
            return;
        };
        // Install main-window sizing even when the game-panel shortcut is disabled.
        // Registration stays gated by the foreground/scope checks below.
        if key.is_none() { key = Shortcut::new(&u); }
        if window::requested() {
            u.invoke_operate("mappingtoggle".into(), 0);
        }
        if Instant::now() >= next_cover_check {
            let covered = window::covered(&u);
            if u.get_covered() != covered { u.set_covered(covered); }
            next_cover_check = Instant::now() + Duration::from_millis(120);
        }
        if let Some(s) = session.as_mut() {
            let manual = key.as_ref().is_some_and(Shortcut::pressed) || u.get_panel_return();
            // Verify focus and the target before consuming the receipt. Close in
            // this tick so a newer edit cannot race a queued return next tick.
            let active = !manual && s.tick(&u, &desk, &state);
            let explicit = manual || (active && s.applied(&u, &desk, &state));
            if explicit || !active {
                if u.get_pointer_owner() != 0 {
                    cancel_pointer(&u);
                }
                if let Ok(mut d) = desk.try_borrow_mut()
                    && let Some(s) = session.take()
                {
                    s.close(&u, &mut d, &state, explicit);
                    away = None;
                    if explicit && candidate.as_ref().is_some_and(|c| Target::current() == Some(c.target)) {
                        // The same game still has focus. Keep the binding
                        // live for immediate reopen. Opening rechecks scope.
                        pace(armed);
                    } else {
                        candidate = None;
                        if let Some(k) = key.as_mut() {
                            k.enable(false);
                        }
                        pace(idle);
                    }
                }
            }
            return;
        }
        if let Ok(mut d) = desk.try_borrow_mut() && d.custom_return.is_some() {
            let image = Target::current().map(|target| {
                if let Some((old, image, checked)) = &image_cache
                    && *old == target && checked.elapsed() < Duration::from_millis(500)
                {
                    return image.clone();
                }
                let image = target.image();
                if !image.is_empty() {
                    image_cache = Some((target, image.clone(), Instant::now()));
                }
                image
            }).unwrap_or_default();
            let same = d.custom_return.as_ref().is_some_and(|(exe,_,active)| normalized(&image)==*exe && d.linked_to(exe,active))
                && u.get_panel_enabled() && u.get_panel_scope()==1 && !u.get_game_mode();
            if same { away=None; }
            else if away.get_or_insert_with(Instant::now).elapsed() < Duration::from_millis(300) {
                return;
            }
            let image=if same {image} else {String::new()};
            if let Err(e) = d.restore_custom(&u, &state, &image) {
                u.set_status(e.into());
                return;
            }
            if d.custom_return.as_ref().is_some_and(|(exe,_,_)| normalized(&image)!=*exe) { return; }
        }
        if desk.try_borrow().is_ok_and(|d| d.custom_return.is_none()) {away=None;}
        if u.get_panel_recording() || !u.get_panel_enabled() || !u.get_startup_check().is_empty() {
            if let Some(k) = key.as_mut() { k.enable(false); }
            candidate = None;
            pace(idle);
            if u.get_panel_conflict() {
                u.set_panel_conflict(false);
            }
            return;
        }
        let Some(target) = Target::current() else {
            if let Some(k) = key.as_mut() {
                k.enable(false);
            }
            candidate = None;
            pace(idle);
            return;
        };
        // Avoid registry and Steam log reads on every timer tick. Only hold a
        // hotkey while the foreground window matches the configured scope.
        let custom = || desk.try_borrow().is_ok_and(|d| !d.custom_games.is_empty()
            && listed(&d.custom_games, &target.image()));
        let scope = if u.get_game_mode() { 0 } else { u.get_panel_scope() };
        if candidate
            .as_ref()
            .is_none_or(|c| c.target != target || c.scope != scope || c.checked.elapsed() >= Duration::from_secs(1))
        {
            let game = catalog::game_for_pid(target.pid);
            candidate = Some(Candidate {
                target,
                scope,
                detected: game.is_none() && scope == 1 && custom(),
                game,
                checked: Instant::now(),
            });
        }
        let Some(c) = candidate.as_ref() else { return; };
        if c.detected && scope==1 && u.get_running() && !catalog::shared::attached()
            && let Ok(mut d)=desk.try_borrow_mut() && d.custom_return.is_none()
            && let Err(err)=d.enter_custom(&u,&state,&target.image())
        {
            u.set_status(err.into());
            pace(idle);
            return;
        }
        let game = c.game;
        if !allowed(scope, u.get_game_mode(), game.is_some(), c.detected) {
            if let Some(k) = key.as_mut() {
                k.enable(false);
            }
            pace(idle);
            return;
        };
        let Some(k) = key.as_mut() else {
            u.set_panel_conflict(true);
            return;
        };
        if !k.enable(true) {
            u.set_panel_conflict(true);
            return;
        }
        if u.get_panel_conflict() {
            u.set_panel_conflict(false);
        }
        pace(armed);
        if k.pressed()
            && Target::current() == Some(target)
            && foreground_game() == game
            && (game.is_some() || (scope == 1 && custom()))
            && Target::current() == Some(target)
            && let Ok(mut d) = desk.try_borrow_mut()
        {
            if !u.get_game_mode() && u.get_running()
                && let (Ok(mut ed), Ok(mut sync)) = (state.try_borrow_mut(), d.live.try_borrow_mut())
                && let Err(error) = catalog::shared::follow(&u, &mut ed, &mut sync, game)
            {
                u.set_status(error.into());
                return;
            }
            if !u.get_game_mode() && !catalog::shared::matches_focus(game) {
                u.set_status("请先完成当前布局的编辑和同步".into());
                return;
            }
            session = Session::open(&u, &mut d, &state, k, target, game);
            if session.is_some() {
                pace(active);
            }
        }
    });
    let run: Rc<dyn Fn()> = Rc::new(move || {
        if let Ok(mut task) = tick.try_borrow_mut() {
            task();
        }
    });
    window::set_waker(&run);
    timer.start(slint::TimerMode::Repeated, idle, move || run());
    timer
}

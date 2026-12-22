#![windows_subsystem = "windows"]
mod advanced;
mod catalog;
mod desktop;
mod diagnostic;
mod edit;
mod engine;
mod hid;
mod pads;
mod ps;
mod rumble;
mod picker;
mod profile;
mod sets;
mod shortcut;
mod signal_row;
mod live_rows;
mod mode_switch;
mod startup_cycle;
mod steam;
mod stick;
mod sync;
mod timeline;
mod ui;
mod vdf;
use profile::Profile;
use slint::{ComponentHandle, ModelRc, SharedString};
use std::os::windows::ffi::OsStringExt;
use std::{
    cell::RefCell,
    fs,
    io::Write,
    path::{Path, PathBuf},
    rc::Rc,
};
use ui::{Mapping, Studio};
use windows_sys::Win32::UI::Controls::Dialogs::*;

// Display only. The Steam shortcut name and existing layout directories are separate identities.
const PRODUCT_NAME: &str = "SISR Studio";

fn dialog_title(action: &str) -> Vec<u16> {
    let title = if action.is_empty() {
        PRODUCT_NAME.to_owned()
    } else {
        format!("{action} · {PRODUCT_NAME}")
    };
    title.encode_utf16().chain(std::iter::once(0)).collect()
}

fn choose() -> Option<PathBuf> {
    let mut path = [0u16; 32768];
    let filter: Vec<_> = "Steam 手柄布局文件 (*.vdf)\0*.vdf\0\0"
        .encode_utf16()
        .collect();
    let title = dialog_title("打开手柄布局");
    let mut dialog = OPENFILENAMEW::default();
    dialog.lStructSize = std::mem::size_of_val(&dialog) as u32;
    dialog.lpstrTitle = title.as_ptr();
    dialog.lpstrFile = path.as_mut_ptr();
    dialog.nMaxFile = path.len() as u32;
    dialog.lpstrFilter = filter.as_ptr();
    dialog.Flags = OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_EXPLORER;
    // The title, buffer and double-NUL filter live through this synchronous call.
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        return None;
    }
    Some(PathBuf::from(std::ffi::OsString::from_wide(
        &path[..path.iter().position(|x| *x == 0)?],
    )))
}
fn root() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    if let Some(parent) = exe.parent().filter(|p| p.join("Engine").is_dir()) {
        return parent.to_owned();
    }
    exe.ancestors()
        .find(|p| p.join("Cargo.toml").exists())
        .or(exe.parent())
        .unwrap_or(Path::new("."))
        .to_owned()
}
fn notify(u: &ui::Studio, kind: i32, text: impl Into<SharedString>) {
    notify_for(u, kind, text, if kind < 0 { 8 } else { 5 });
}

fn notify_layout(u: &ui::Studio, kind: i32, text: impl Into<SharedString>) {
    notify_for(u, kind, text, if kind < 0 { 8 } else { 1 });
}

fn notify_for(u: &ui::Studio, kind: i32, text: impl Into<SharedString>, seconds: u64) {
    let text = text.into();
    let id = u.get_notice_id().wrapping_add(1);
    u.set_notice_id(id);
    u.set_notice_kind(kind);
    u.set_status(text.clone());
    u.set_notice(text);
    let weak = u.as_weak();
    slint::Timer::single_shot(
        std::time::Duration::from_secs(seconds),
        move || {
            if let Some(w) = weak.upgrade()
                && w.get_notice_id() == id
            {
                w.set_notice("".into());
            }
        },
    );
}

fn load_mode(
    u: &ui::Studio,
    ed: &mut Editor,
    sync: &mut steam::Sync,
    game: bool,
) -> Result<(), String> {
    let id = if game { catalog::selected_game().unwrap_or(0) } else { 0 };
    let pasted = catalog::take_paste(game);
    let next = if let Some(path) = pasted.clone().or_else(|| catalog::preferred(game)) {
        let doc = Editor::load(&path)?;
        catalog::for_output(&doc, u.get_mode(), game)?.0
    } else {
        catalog::template_for(u.get_mode(),game)?
    };
    u.set_game_mode(game);
    u.set_layout_game_id(id as i32);
    u.set_game(if id == 0 { "".into() } else { catalog::title(&id.to_string()).into() });
    *ed = next;
    u.set_sync_result(0);
    ed.draw(u, 0);
    u.invoke_refresh();
    if ed.path.is_none() {
        sync.cancel();
        notify(
            u,
            0,
            if catalog::target(game).is_some() {
                "尚无布局，请在左上角选择「创建默认手柄映射」"
            } else if game {
                "等待 Steam 游戏启动，当前仅预览模板"
            } else {
                "请先登录 Steam，当前仅预览模板"
            },
        );
        if game && id != 0 {
            steam::enable_empty_game(u, id);
        }
    } else if pasted.is_some() && !u.get_syncing() {
        sync.cancel();
        notify_layout(u, 0, format!("已加载 {}，请手动应用", ed.file));
    } else if pasted.is_some() || (game && id != 0) {
        sync.select(u, ed, false);
    } else {
        sync.follow();
        notify_layout(u, 0, format!("已打开 {}，正在读取 Steam 当前布局", ed.file));
    }
    Ok(())
}
fn choices(category: i32) -> Vec<(String, String)> {
    desktop::choices(category)
}
fn version() -> u64 {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}
struct Editor {
    legacy: Option<(PathBuf, String)>,
    version: u64,
    redo: Vec<String>,
    profile: Profile,
    file: String,
    history: Vec<String>,
    saved: String,
    base: String,
    path: Option<PathBuf>,
    backed: bool,
    sync_blocked: bool,
}
impl Editor {
    fn load(p: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(p).map_err(|e| e.to_string())?;
        let profile = Profile::parse(text.clone())?;
        Ok(Self {
            legacy: None,
            profile,
            file: p.file_name().unwrap_or_default().to_string_lossy().into(),
            history: vec![],
            version: version(),
            redo: vec![],
            base: text.clone(),
            path: Some(p.to_owned()),
            backed: false,
            sync_blocked: false,
            saved: text,
        })
    }
    fn draw(&self, w: &Studio, set: usize) {
        if w.get_file().as_str() != self.file || (w.get_sync_result() == -2 && !self.sync_blocked) {
            w.set_sync_result(0);
        }
        let set = set.min(self.profile.sets.len() - 1);
        let mut targets = vec![SharedString::from("无")];
        targets.extend(
            self.profile
                .sets
                .iter()
                .map(|s| SharedString::from(&s.title)),
        );
        w.set_targets(ModelRc::from(targets.as_slice()));
        let [show, hide] = self.profile.cursor();
        w.set_shown(show);
        w.set_hidden(hide);
        w.set_gyro(self.profile.gyro(set));
        let mouse = |source: &str| {
            self.profile.quick_mode(set, source).as_deref() == Some("joystick_mouse")
        };
        w.set_mouse_sticks(i32::from(mouse("左摇杆")) + 2 * i32::from(mouse("右摇杆")));
        w.set_layout_loaded(self.path.is_some());
        w.set_file(self.file.as_str().into());
        let ty = &self.profile.controller;
        w.set_pad(
            if ty.contains("ps") || ty.contains("dualshock") {
                "ps"
            } else if ty.contains("switch") {
                "ns"
            } else {
                "xbox"
            }
            .into(),
        );
        w.set_sets(ModelRc::from(
            self.profile
                .sets
                .iter()
                .map(|s| SharedString::from(&s.title))
                .collect::<Vec<_>>()
                .as_slice(),
        ));
        w.set_set_index(set as i32);
        w.set_rows(ModelRc::from(
            self.profile.sets[set]
                .rows
                .iter()
                .map(|b| Mapping {
                    source: b.source.as_str().into(),
                    trigger: b.trigger.as_str().into(),
                    output: b.output.as_str().into(),
                })
                .collect::<Vec<_>>()
                .as_slice(),
        ));

        w.set_dirty(self.profile.text != self.saved);
        w.set_input_name("".into());
        w.set_trigger_index(0);
        w.set_selected(-1);
        w.set_selection("请选择要编辑的指令，再选择输出按键".into());
    }
    fn apply(&mut self, w: &Studio, set: usize, next: Result<Profile, String>, msg: &str) {
        match next {
            Ok(new) => {
                let new = if let Some(layer) = self.profile.layer.as_deref() {
                    match Profile::parse_selected(new.text, Some(layer)) {
                        Ok(p) => p,
                        Err(e) => {
                            w.set_status(e.into());
                            return;
                        }
                    }
                } else {
                    new
                };
                self.version = version();
                self.redo.clear();
                if self.history.len() >= 32 {
                    self.history.remove(0);
                }
                self.history
                    .push(std::mem::replace(&mut self.profile, new).text);
                self.draw(w, set);
                w.set_status(msg.into());
            }
            Err(e) => w.set_status(e.into()),
        }
    }
    fn export(&mut self) -> Result<PathBuf, String> {
        let dir = root().join("Exports");
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let stem = self.file.trim_end_matches(".vdf");
        for i in 1..=9999 {
            let dest = dir.join(format!("{stem}-Rust-{i}.vdf"));
            match fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&dest)
            {
                Ok(mut f) => {
                    f.write_all(self.profile.text.as_bytes())
                        .and_then(|_| f.sync_all())
                        .map_err(|e| e.to_string())?;
                    let check = Self::load(&dest)?;
                    if check.profile.text != self.profile.text {
                        return Err("导出校验失败".into());
                    }
                    self.saved = self.profile.text.clone();
                    return Ok(dest);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.to_string()),
            }
        }
        Err("副本数量已达上限".into())
    }
}
// Steam can still point at the previous filename. Only forward to an identical
// build. Recovery records remain bound to the executable path that created them.
fn forward_legacy_launch(args: &[std::ffi::OsString]) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    if !exe.file_name().is_some_and(|n| n.eq_ignore_ascii_case("SteamInputStudio.exe") || n.eq_ignore_ascii_case("SISRStudio.exe"))
        || !args.iter().all(|a| a == "--engine" || a == "--studio-relay")
        || root().join("Data/controller-compat-v1.bin").exists()
    {
        return false;
    }
    let current = exe.with_file_name(shortcut::ENTRY_EXE);
    if let (Ok(old), Ok(new)) = (fs::read(exe), fs::read(&current))
        && old == new
    {
        return std::process::Command::new(current).args(args).spawn().is_ok();
    }
    false
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() == 1 && args[0] == "--fill-library-art" {
        shortcut::art::install()?;
        return Ok(());
    }
    if forward_legacy_launch(&args) {
        return Ok(());
    }
    if args.iter().any(|a| a == "--smoke" || a == "--holdtest") {
        std::panic::set_hook(Box::new(|info| {
            let _ = fs::write(root().join("native-panic.log"), info.to_string());
        }));
    }
    if args.first().is_some_and(|a| a == "--check") {
        let mut report = String::new();
        for path in &args[1..] {
            let p = Path::new(path);
            let result = match Editor::load(p) {
                Ok(e) => format!(
                    "{} sets, {} bindings",
                    e.profile.sets.len(),
                    e.profile.sets.iter().map(|s| s.rows.len()).sum::<usize>()
                ),
                Err(e) => format!("ERROR {e}"),
            };
            report.push_str(&format!(
                "{}: {result}\n",
                p.file_name().unwrap_or_default().to_string_lossy()
            ));
        }
        fs::write(root().join("check.txt"), report)?;
        return Ok(());
    }
    if args.first().is_some_and(|a| a == "--check-motion") {
        let window = Studio::new()?;
        engine::probe()?;
        let report = pads::Pads::new()?.check_motion(&window);
        fs::write(root().join("motion-check.txt"), report)?;
        return Ok(());
    }
    if args.first().is_some_and(|a| a == "--rumble-check") {
        let w = Studio::new()?;
        let result = pads::Pads::new().map(|mut p| rumble::check(&w,&mut p));
        fs::write(root().join("rumble-check.txt"),format!("{result:?}"))?;
        return Ok(());
    }
    if args.first().is_some_and(|a| a == "--probe") {
        let window = Studio::new()?;
        let result = engine::probe().and_then(|_| pads::Pads::new().map(|mut p| p.sample(&window)));
        fs::write(
            root().join("probe.txt"),
            format!(
                "{result:?}\n{}\n{}\n{}",
                hid::report(),
                steam::probe(),
                shortcut::verify().unwrap_or_else(|e| e)
            ),
        )?;
        result?;
        return Ok(());
    }
    let w = Studio::new()?;
    if let Ok(icon) = slint::Image::load_from_path(&root().join("assets/app.png")) {
        w.set_brand(icon);
    }
    w.window().set_size(slint::LogicalSize::new(1400., 880.));
    let regular = args.is_empty() || args.iter().any(|a| a == "--studio-relay" || a == "--engine");
    if regular { ps::observe(&hid::pads()); ps::commit(ps::wanted(1)); }
    let preferences = desktop::prefs();
    let game = regular && preferences["GameMode"].as_bool().unwrap_or(false);
    w.set_game_mode(game);
    w.set_syncing(regular && preferences["LiveSync"].as_bool().unwrap_or(false));
    let initial = args
        .first()
        .filter(|a| !a.to_string_lossy().starts_with("--") || *a == "--smoke")
        .map(PathBuf::from)
        .or_else(|| catalog::preferred(game));
    let mut migration = if regular { catalog::startup::run() } else { Default::default() };
    if regular {
        let keep = preferences["Retention"].as_i64().unwrap_or(30).clamp(1, 100) as i32;
        if let Err(e) = catalog::snapshot::enforce_retention(&desktop::backup_dir(), keep) {
            migration.errors.push(format!("备份归档未完成 · {e}"));
        }
    }
    let migration_notice = migration.message().map(|msg| (if migration.errors.is_empty(){1}else{-1},msg));
    let initial = initial.map(|p| migration.preferred(p));
    let first = initial.as_deref().map(Editor::load);
    let mut editor = match first {
        Some(Ok(e)) => {
            if w.get_syncing() {
                w.set_status("实时同步已开启，布局更改将自动保存。".into());
            } else {
                w.set_status("已打开本地布局。更改暂未保存，另存副本不会修改原文件。".into());
            }
            e
        }
        _ => {
            let text = include_str!("../examples/demo.vdf").to_string();
            w.set_status("当前为示例布局。请从左上角选择布局，或导入本地 VDF。".into());
            Editor {
                legacy: None,
                profile: Profile::parse(text.clone())?,
                file: "示例 · PS4".into(),
                history: vec![],
                version: version(),
                redo: vec![],
                base: text.clone(),
                path: None,
                backed: false,
                sync_blocked: false,
                saved: text,
            }
        }
    };
    if editor.path.is_none() && args.first().is_none_or(|s| s != "--smoke") {
        if let Ok(template) = catalog::template(1) {
            editor = template;
            w.set_status("暂无自定义布局，可根据 Steam 模板创建布局".into())
        }
    }
    editor.draw(&w, 0);
    w.set_mode(match w.get_pad().as_str() {
        "ps" => 1,
        "ns" => 2,
        _ => 0,
    });

    let engine = Rc::new(RefCell::new(engine::Engine::default()));
    let timer = slint::Timer::default();
    let mut vibration = rumble::Mixer::default();
    let mut signals = signal_row::Monitor::default();
    let mut pads = match pads::Pads::new() {
        Ok(p) => Some(p),
        Err(e) => {
            w.set_device(e.into());
            None
        }
    };
    let weak = w.as_weak();
    let eng = engine.clone();
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(16),
        move || {
            if let Some(w) = weak.upgrade() {
                eng.borrow_mut().tick(&w);
                if let Some(p) = &mut pads {
                    p.poll(&w);
                    if w.get_startup_check().is_empty() && (regular || w.get_page()==5) { vibration.tick(&w,p); }
                }
                signals.tick(&w, pads.as_ref());
                live_rows::tick(&w);
            }
        },
    );
    let weak = w.as_weak();
    let eng = engine.clone();
    w.on_toggle(move || {
        if let Some(w) = weak.upgrade() {
            if let Err(e) = eng.borrow_mut().toggle(&w) {
                w.set_status(e.into())
            }
        }
    });
    let weak = w.as_weak();
    w.on_hot(move |name| {
        use slint::Model;
        if let Some(w) = weak.upgrade() {
            let rows = w.get_rows();
            let n = rows.row_count();
            for j in 0..n {
                let i = (w.get_selected() + 1 + j as i32) as usize % n;
                if rows.row_data(i).is_some_and(|r| r.source == name) {
                    w.invoke_select_row(i as i32);
                    return;
                }
            }
            w.set_input_name("".into());
            w.set_trigger_index(0);
            w.set_selected(-1);
            w.set_input_name(name.clone());
            w.set_trigger_index(0);
            w.set_selection(format!("{name} · 未绑定").into());
        }
    });
    let state = Rc::new(RefCell::new(editor));
    macro_rules! bind{
        ($cb:ident,|$win:ident,$ed:ident $(,$arg:ident)*| $body:block)=>{
            {let weak=w.as_weak();let data=state.clone();
            w.$cb(move |$($arg),*|{
                if let Some($win)=weak.upgrade(){
                    let Ok(mut guard)=data.try_borrow_mut() else{return};
                    let $ed=&mut *guard;
                    $body
                }
            });}
        }
    }
    let live = Rc::new(RefCell::new(steam::Sync::default()));
    live.borrow_mut().migration = migration;
    let pending_mode = Rc::new(std::cell::Cell::new(None::<(i32,u64)>));
    let _mode_timer = mode_switch::wire(&w, regular, state.clone(), engine.clone(), live.clone(), pending_mode.clone());
    let menu_pending = pending_mode.clone();
    let sync_handle = live.clone();
    if regular && !game {
        live.borrow_mut().follow()
    }
    let mut virtual_name = steam::VirtualName::default();
    let file_timer = slint::Timer::default();
    let weak = w.as_weak();
    let session = state.clone();
    file_timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(700),
        move || {
            let Some(w) = weak.upgrade() else { return };
            if !w.get_startup_check().is_empty() { return; }
            if regular { virtual_name.poll(&w); }
            if pending_mode.get().is_some() || w.get_timeline() || w.get_modal() {
                return;
            }
            let Ok(mut ed) = session.try_borrow_mut() else {
                return;
            };
            // Templates, deleted layouts and backup previews have no writable target.
            if ed.path.is_none() || ed.sync_blocked {
                return;
            }
            if w.get_game_mode() && w.get_layout_game_id() != catalog::selected_game().unwrap_or(0) as i32 {
                sync_handle.borrow_mut().cancel();
                if w.get_dirty() {
                    w.set_status("原游戏已退出，自动同步已暂停。请另存副本或撤销修改。".into());
                }
                return;
            }
            if w.get_syncing() && ed.base != ed.profile.text
                && !catalog::is_current_layout(ed.path.as_deref().unwrap(), w.get_game_mode()) {
                w.set_status("当前文件不属于锁定的映射目标，已暂停自动写入。请另存或导入布局。".into());
                return;
            }
            if !w.get_syncing() && ed.base != ed.profile.text {
                sync_handle.borrow_mut().tick(&w, &mut ed);
                return;
            }
            let backups = desktop::backup_dir().join("session");
            let change = if w.get_syncing() && ed.base != ed.profile.text {
                catalog::save_family(&mut ed, w.get_game_mode(), w.get_mode(), &backups)
            } else { ed.sync(false, &backups) };
            match change {
                Ok(sync::Change::No) => {}
                Ok(sync::Change::Read) => {
                    w.set_sync_result(0);
                    ed.draw(&w, w.get_set_index() as usize);
                    w.set_status("已加载其他应用对布局的更改".into())
                }
                Ok(sync::Change::Written) => {
                    if w.get_file().as_str() != ed.file {
                        ed.draw(&w, w.get_set_index() as usize);
                        w.invoke_refresh();
                    }
                    w.set_dirty(false);
                    w.set_status("三种手柄布局已保存，正在等待 Steam 确认".into());
                    if let Some(p) = &ed.path {
                        sync_handle.borrow_mut().auto_send(&w, p, ed.version);
                    }
                }
                Err(e) => {
                    ed.sync_blocked = true;
                    sync_handle.borrow_mut().pause_auto(&w);
                    w.set_sync_result(-2);
                    notify(&w, -1, format!("当前布局已暂停同步 · {e}"));
                    return;
                }
            }
            // Enqueue the newest saved version before polling the previous read.
            sync_handle.borrow_mut().tick(&w, &mut ed);
        },
    );
    let pause_handle = live.clone();
    bind!(on_sync_toggle, |ui, ed| {
        if ui.get_syncing() {
            ui.set_syncing(false);
            pause_handle.borrow_mut().pause_auto(&ui);
            ui.set_status("实时同步已关闭，后续更改需手动保存".into());
            desktop::remember(&ui, "LiveSync", false);
            return;
        }
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let msg: Vec<_> = "是否为所有布局开启实时同步？切换布局、切换游戏或重启后仍然有效。当前和后续的布局更改将自动保存，首次写入前会备份原文件。示例和备份预览不会写回。\0"
            .encode_utf16()
            .collect();
        let ttl = dialog_title("开启实时同步");
        if unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                msg.as_ptr(),
                ttl.as_ptr(),
                MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
            )
        } == IDYES
        {
            ed.sync_blocked = false;
            ui.set_sync_result(0);
            ui.set_syncing(true);

            ui.set_status("实时同步已开启".into());
            desktop::remember(&ui, "LiveSync", true);
        }
    });
    let game_timer = slint::Timer::default();
    let weak = w.as_weak();
    let game_editor = state.clone();
    let mode_live = live.clone();
    game_timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(850),
        move || {
            if let Some(w) = weak.upgrade() {
                if !w.get_startup_check().is_empty() || !w.get_game_mode() || w.get_timeline() || w.get_modal() || w.get_dirty() {
                    return;
                }
                let id = catalog::selected_game().unwrap_or(0) as i32;
                if w.get_layout_game_id() != id && let Ok(mut e) = game_editor.try_borrow_mut()
                    && let Ok(mut sync) = mode_live.try_borrow_mut()
                    && let Err(err) = load_mode(&w, &mut e, &mut sync, true)
                {
                    sync.cancel();
                    notify(&w, -1, format!("切换游戏布局失败 · {err}"));
                }
            }
        },
    );
    let files = Rc::new(RefCell::new(Vec::new()));
    let other = files.clone();
    let folders = Rc::new(RefCell::new(Vec::new()));
    let update_folders = folders.clone();
    let docs = files.clone();
    let weak = w.as_weak();
    w.on_refresh(move || {
        let Some(ui) = weak.upgrade() else { return };
        let (dest, mut list) = catalog::inventory();
        ui.set_copy_index(-1);
        ui.set_folders(ModelRc::from(
            dest.iter()
                .map(|(n, _)| SharedString::from(n))
                .collect::<Vec<_>>()
                .as_slice(),
        ));
        *update_folders.borrow_mut() = dest;

        let target = if ui.get_game_mode() {
            catalog::selected_game().unwrap_or(0).to_string()
        } else {
            shortcut::layout_folder()
        };
        list.sort_by_key(|(_, p)| {
            !p.parent()
                .and_then(|d| d.file_name())
                .is_some_and(|n| n.eq_ignore_ascii_case(&target))
        });
        ui.set_catalog(ModelRc::from(
            list.iter()
                .map(|(n, _)| SharedString::from(n))
                .collect::<Vec<_>>()
                .as_slice(),
        ));
        ui.set_status(format!("{} 份配置 · 点击打开", list.len()).into());
        *other.borrow_mut() = list;
    });
    let paste_live = live.clone();
    bind!(on_duplicate, |ui, ed, i, j| {
        let pair = docs.borrow().get(i as usize).cloned().zip(folders.borrow().get(j as usize).cloned());
        let Some(((_, src), (_, dst))) = pair else {
            notify(&ui, -1, "请先复制布局，再选择目标游戏");
            return;
        };
        let doc = match catalog::paste_layout(&src, &dst, ui.get_mode()) {
            Ok(doc) => doc,
            Err(e) => {
                notify(&ui, -1, e);
                return;
            }
        };
        ui.invoke_refresh();
        let game = ui.get_game_mode();
        let active = catalog::target(game)
            .is_some_and(|p| p.as_os_str().eq_ignore_ascii_case(dst.as_os_str()))
            && (!game || catalog::selected_game() == Some(ui.get_layout_game_id() as u32));
        if !active {
            if let Some(path) = &doc.path {
                catalog::remember_paste(path);
            }
            notify(&ui, 0, format!("已生成三种手柄布局，切换到目标后加载 {}", doc.file));
            return;
        }
        if ui.get_dirty() || ed.sync_blocked || ed.base != ed.profile.text || ui.get_timeline() {
            notify(&ui, 0, "已生成三种手柄布局。当前编辑已保留，请保存后从列表选择新布局");
            return;
        }
        paste_live.borrow_mut().cancel();
        *ed = doc;
        ed.draw(&ui, 0);
        ui.set_sync_result(0);
        if ui.get_syncing() {
            paste_live.borrow_mut().select(&ui, ed, true);
        } else {
            notify_layout(&ui, 0, format!("已加载 {}，请手动应用", ed.file));
        }
    });
    bind!(on_manage, |ui, _ed, i| {
        let result = (|| -> Result<String, String> {
            let mut cmd = match i {
                2 => return catalog::backup(),
                3 | 5 => {
                    let d = if i == 3 {
                        desktop::backup_dir()
                    } else {
                        root().join("Exports")
                    };
                    fs::create_dir_all(&d).map_err(|e| e.to_string())?;
                    let mut c = std::process::Command::new("explorer.exe");
                    c.arg(d);
                    c
                }
                4 => {
                    return desktop::launch(Path::new("steam://settings/controller"))
                        .map(|_| "已打开 Steam 控制器设置".into());
                }
                _ => return Err("无效操作".into()),
            };
            cmd.spawn().map_err(|e| e.to_string())?;
            Ok("已打开".into())
        })();
        ui.set_status(result.unwrap_or_else(|e| e).into());
    });
    bind!(on_switch_tab, |ui, _ed, i| {
        ui.set_category(i);
        ui.set_keys(ModelRc::from(
            choices(i)
                .into_iter()
                .map(|(k, _)| SharedString::from(k))
                .collect::<Vec<_>>()
                .as_slice(),
        ));
    });
    w.invoke_switch_tab(0);
    bind!(on_open_file, |ui, ed| {
        if ed.saved != ed.profile.text {
            ui.set_status("当前布局有未保存的更改，请先另存副本或撤销".into());
            return;
        }
        if let Some(p) = choose() {
            match Editor::load(&p) {
                Ok(other) => {
                    *ed = other;
                    ed.draw(&ui, 0);
                    if !ui.get_running() {
                        ui.set_mode(match ui.get_pad().as_str() {
                            "ps" => 1,
                            "ns" => 2,
                            _ => 0,
                        });
                    }
                    ui.set_status("已打开布局，原文件未更改".into())
                }
                Err(e) => ui.set_status(e.into()),
            }
        }
    });
    bind!(on_gyro_mode, |ui, ed, i| {
        let set = ui.get_set_index() as usize;
        ed.apply(
            &ui,
            set,
            ed.profile.select_gyro(set, i as usize),
            "已更新陀螺仪行为",
        );
        ui.set_gyro(ed.profile.gyro(set));
    });
    bind!(on_follow, |ui, ed, name, down| {
        let set = ui.get_set_index() as usize;
        if let Some((_, target)) = ed.profile.switch_target(set, &name, down) {
            ed.draw(&ui, target)
        }
    });
    bind!(on_set_options, |ui, ed, op, name| {
        let idx = ui.get_set_index() as usize;
        let next = ed.profile.manage_set(idx, op, &name);
        ed.apply(
            &ui,
            if op == 1 { ed.profile.sets.len() } else { idx },
            next,
            "已更新当前操作集",
        );
    });
    bind!(on_cursor, |ui, ed, kind, idx| {
        let next = ed.profile.set_cursor(kind as usize, idx as usize);
        ed.apply(&ui, ui.get_set_index() as usize, next, "已更新光标切换规则");
    });
    bind!(on_change_set, |ui, ed, i| {
        if ed.profile.layer.is_some() && i as usize + 1 < ed.profile.sets.len() {
            ed.profile = Profile::parse(ed.profile.text.clone()).expect("valid layout");
        }
        if (i as usize) < ed.profile.sets.len() {
            ed.draw(&ui, i as usize);
        }
    });
    bind!(on_select_row, |ui, ed, i| {
        if let Some(row) = ed.profile.sets[ui.get_set_index() as usize]
            .rows
            .get(i as usize)
        {
            ui.set_input_name(row.source.as_str().into());
            ui.set_trigger_index(
                edit::LABELS
                    .iter()
                    .position(|t| *t == row.trigger)
                    .map_or(-1, |i| i as i32),
            );
            ui.set_selected(i);
            ui.set_selection(format!("{}  ·  {}", row.source, row.trigger).into());
        }
    });
    bind!(on_choose_trigger, |ui, ed, i| {
        let name = ui.get_input_name();
        if name.is_empty() {
            ui.set_status("请先选择手柄按键".into());
            return;
        }
        let label = edit::LABELS[i as usize];
        ui.set_trigger_index(i);
        let idx = ed.profile.sets[ui.get_set_index() as usize]
            .rows
            .iter()
            .position(|r| r.source == name.as_str() && r.trigger == label);
        ui.set_selected(idx.map_or(-1, |x| x as i32));
        ui.set_selection(format!("{name} · {label}").into());
    });
    bind!(on_clear, |ui, ed| {
        let set = ui.get_set_index() as usize;
        ed.apply(
            &ui,
            set,
            ed.profile.clear_row(set, ui.get_selected() as usize),
            "已移除指令",
        );
    });
    bind!(on_pair, |ui, ed, i| {
        let set = ui.get_set_index() as usize;
        ed.apply(
            &ui,
            set,
            ed.profile.pair(set, i as usize, &ui.get_input_name()),
            "已设置按住切换操作集，松开后返回原操作集",
        );
    });
    let draft = Rc::new(RefCell::new(timeline::Timeline::default()));
    let macros = draft.clone();
    let timeline_ref = draft.clone();
    bind!(on_macro_action, |ui, ed, op, value| {
        match macros.borrow_mut().action(&ui, op, value, &ed.profile) {
            Ok(Some(next)) => ed.apply(
                &ui,
                ui.get_set_index() as usize,
                Ok(next),
                "宏已添加至当前布局",
            ),
            Ok(None) => {}
            Err(e) => ui.set_status(e.into()),
        }
    });
    bind!(on_assign, |ui, ed, i| {
        if ui.get_timeline() {
            if let Some((label, cmd)) = choices(ui.get_category()).get(i as usize).cloned() {
                draft.borrow_mut().key(&ui, label, cmd)
            }
            return;
        }
        let set = ui.get_set_index() as usize;
        let row = ui.get_selected();
        let Some((_, cmd)) = choices(ui.get_category()).get(i as usize).cloned() else {
            return;
        };
        if row < 0 {
            let name = ui.get_input_name();
            let trigger = ui.get_trigger_index();
            if name.is_empty() {
                ui.set_status("请先选择输入按键".into());
                return;
            }
            ed.apply(
                &ui,
                set,
                ed.profile.add(set, &name, trigger as usize, &cmd),
                "已添加指令",
            );
            ui.set_input_name(name.clone());
            ui.set_trigger_index(trigger);
            ui.set_selection(name);
            return;
        }
        match ed.profile.replace(set, row as usize, &cmd) {
            Ok(new) => {
                let old = std::mem::replace(&mut ed.profile, new);
                if ed.history.len() >= 32 {
                    ed.history.remove(0);
                }
                ed.version = version();
                ed.redo.clear();
                ed.history.push(old.text);
                ed.draw(&ui, set);
                ui.set_input_name(
                    ed.profile.sets[set].rows[row as usize]
                        .source
                        .as_str()
                        .into(),
                );
                ui.set_trigger_index(
                    edit::LABELS
                        .iter()
                        .position(|t| *t == ed.profile.sets[set].rows[row as usize].trigger)
                        .map_or(-1, |i| i as i32),
                );
                ui.set_selected(row);
                let b = &ed.profile.sets[set].rows[row as usize];
                ui.set_selection(format!("{}  ·  {}", b.source, b.trigger).into());
                ui.set_status(format!("{} → {}  ·  可撤销或另存副本", b.source, b.output).into());
            }
            Err(e) => ui.set_status(e.into()),
        }
    });
    bind!(on_undo, |ui, ed| {
        if let Some(text) = ed.history.pop() {
            ed.redo.push(ed.profile.text.clone());
            ed.version = version();
            ed.profile = Profile::parse_selected(text.clone(), ed.profile.layer.as_deref())
                .or_else(|_| Profile::parse(text))
                .expect("validated history");
            ed.draw(&ui, ui.get_set_index() as usize);
            ui.set_status("已撤销上一步".into())
        }
    });
    bind!(on_save, |ui, ed| {
        match ed.export() {
            Ok(p) => {
                ui.set_dirty(false);
                ui.set_status(format!("副本已校验  ·  {}", p.display()).into())
            }
            Err(e) => ui.set_status(e.into()),
        }
    });
    let startup_status = w.get_status();
    w.invoke_refresh();
    w.set_status(startup_status);
    if let Some((kind,msg))=migration_notice { notify(&w,kind,msg); }
    let (desk, _draw) = desktop::wire(&w, state.clone(), timeline_ref, live, files.clone(), menu_pending);
    let weak = w.as_weak();
    let closing = Rc::downgrade(&desk);
    w.window().on_close_requested(move || {
        if weak
            .upgrade()
            .is_some_and(|w| w.get_dirty() || w.get_timeline())
        {
            use windows_sys::Win32::UI::WindowsAndMessaging::*;

            let question: Vec<_> = "当前布局有未保存的更改。是否放弃更改并关闭？\0"
                .encode_utf16()
                .collect();
            let title = dialog_title("");
            // Synchronous Windows prompt, both strings are NUL terminated.
            let choice = unsafe {
                MessageBoxW(
                    std::ptr::null_mut(),
                    question.as_ptr(),
                    title.as_ptr(),
                    MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
                )
            };
            if choice != IDYES {
                return slint::CloseRequestResponse::KeepWindowShown;
            }
        }
        if let Some(w)=weak.upgrade() && w.get_paused() && let Err(e)=steam::output_gate(false){
            if !desktop::ask(&format!("未能恢复本应用的 Steam 输入。{e}。保留恢复记录并退出？")) {return slint::CloseRequestResponse::KeepWindowShown;}
        }
        if let Some(desk) = closing.upgrade() {
            let Ok(mut desk) = desk.try_borrow_mut() else {
                return slint::CloseRequestResponse::KeepWindowShown;
            };
            if let Err(error) = desk.release_access() {
                drop(desk);
                if !desktop::ask(&format!("无法确认已恢复 HidHide 原设置。{error}\n\n退出后限制可能仍然有效。是否保留恢复记录并退出？")) {
                    if let Some(w) = weak.upgrade() { w.invoke_operate("nav:1".into(),0); }
                    return slint::CloseRequestResponse::KeepWindowShown;
                }
            }
        }
        slint::CloseRequestResponse::HideWindow
    });
    if args.first().is_some_and(|a| a == "--smoke") {
        w.show()?;
        w.window().set_size(slint::LogicalSize::new(1400., 880.));
        w.invoke_refresh();
        w.set_page(2);
        w.set_page(0);
        w.invoke_hot("下方键".into());
        assert_eq!(w.get_selected(), 0);
        w.invoke_follow("上方键".into(), true);
        assert_eq!(w.get_set_index(), 1);
        w.invoke_follow("上方键".into(), false);
        assert_eq!(w.get_set_index(), 0);
        w.set_syncing(true);
        w.invoke_change_mode(2);
        w.invoke_change_mode(0);
        w.invoke_change_mode(1);
        w.invoke_change_set(1);
        assert!(w.get_syncing());
        w.set_syncing(false);
        assert_eq!(w.get_set_index(), 1);
        w.invoke_change_set(0);
        w.invoke_select_row(0);
        let shot = |file: &str| -> Result<(), Box<dyn std::error::Error>> {
            desk.borrow_mut().paint_now(&w, &state.borrow().profile);
            let image = w.window().take_snapshot()?;
            let mut encoder = png::Encoder::new(
                fs::File::create(root().join(file))?,
                image.width(),
                image.height(),
            );
            encoder.set_color(png::ColorType::Rgba);
            encoder.write_header()?.write_image_data(image.as_bytes())?;
            Ok(())
        };
        let backup_editor = if let Some(file) = args.get(1) {
            let sample = Editor::load(Path::new(file))?;
            let old = state.replace(sample);
            state.borrow().draw(&w, 0);
            w.invoke_hot("下方键".into());
            w.set_game_mode(true);
            Some(old)
        } else {
            None
        };
        let mut stick_log = String::new();
        let redraw = || desk.borrow_mut().paint_now(&w, &state.borrow().profile);
        shot("layout-test.png")?;
        if backup_editor.is_some() {
            use slint::platform::{PointerEventButton, WindowEvent};
            let click = |x: f32, y: f32| {
                let position = slint::LogicalPosition::new(x, y);
                w.window()
                    .dispatch_event(WindowEvent::PointerMoved { position });
                w.window().dispatch_event(WindowEvent::PointerPressed {
                    position,
                    button: PointerEventButton::Left,
                });
                w.window().dispatch_event(WindowEvent::PointerReleased {
                    position,
                    button: PointerEventButton::Left,
                });
            };
            click(1170., 278.);
            assert_eq!(w.get_category(), 1, "mouse tab");
            click(1310., 278.);
            assert_eq!(w.get_category(), 2, "gamepad tab");
            click(1040., 277.);
            assert_eq!(w.get_category(), 0);
            let act = |id: &str| w.invoke_operate(id.into(), 0);
            for live in [true,false] {
                use slint::Model;
                w.set_syncing(live);
                for loaded in [false,true] {
                    w.set_layout_loaded(loaded);
                    act("dismiss");
                    let has = |id: &str| w.get_tiles().iter().any(|t| t.action == id);
                    assert!(!has("gyro"));
                    assert_eq!(has("sets"),loaded);
                    assert_eq!(has("cursor"),loaded);
                    assert!(has("apply") && has("savechanges"));
                    if !loaded {
                        for mouse in [0,1] {
                            w.invoke_operate("sets".into(),mouse);
                            assert!(!has("set:0") && !has("newset"));
                        }
                    }
                }
            }
            w.set_layout_loaded(state.borrow().path.is_some());
            act("dismiss");
            let folder = root().join("visual-tests");
            fs::create_dir_all(&folder)?;
            let show = |name: &str| shot(&format!("visual-tests/{name}.png"));
            for (idx, skin) in ["xbox", "ps", "switch"].iter().enumerate() {
                act("closequick");
                w.invoke_change_mode(idx as i32);
                show(skin)?;
                w.invoke_hot("下方键".into());
                show(&format!("{skin}-quick"))?;
                // The WPF reference enumerates gamepad, keyboard, mouse.
                for (j, tab) in [2, 0, 1].into_iter().enumerate() {
                    act(&format!("keys:{tab}"));
                    show(&format!("{skin}-palette-{j}"))?;
                }
                act("keys:0");
            }
            w.invoke_change_mode(1);
            for (j, name) in edit::TRIGGERS.iter().enumerate() {
                act(&format!("trig:{j}"));
                show(&format!("trigger-{name}"))?
            }
            act("trig:0");
            for (cmd, s) in [
                ("sets", "set-list"),
                ("setmenu", "set-menu"),
                ("rename", "set-name"),
                ("pair", "set-switch"),
                ("cursor", "cursor-rules"),
            ] {
                act(cmd);
                show(s)?;
                act("dismiss");
            }
            act("macro");
            assert!(w.get_timeline());
            w.invoke_drag(0, 1, 1);
            act(&format!(
                "key:{}",
                desktop::choices(0).len() + desktop::choices(1).len() + 1
            ));
            w.invoke_drag(0, 1, 1);
            act("delayadd");
            w.invoke_drag(0, 0, 0);
            show("macro")?;
            w.invoke_drag(0, 2, 2);
            w.invoke_operate("block:0:2".into(), 2);
            show("macro-delay")?;
            act("cancelentry");
            act("dismiss");
            redraw();
            {
                use slint::Model;
                let tiles = w.get_tiles();
                assert!(tiles.iter().any(|t| t.label == "进阶布局" && t.action == "native"));
                assert!(!tiles.iter().any(|t| t.action.starts_with("section:") || t.action == "view:1"));
                stick_log.push_str("Steam native layout entry PASS\n");
            }
            act("props:0");
            show("binding-settings")?;
            let snapshot = state.borrow().profile.text.clone();
            w.set_entry("测试按键".into());
            act("savelabel");
            assert_eq!(state.borrow().profile.command_label(0, 0).1, "测试按键");
            act("dismiss");
            act("undo");
            assert_eq!(state.borrow().profile.text, snapshot);
            act("props:0");
            act("vibration");
            act("vibrate:3");
            assert_eq!(
                state
                    .borrow()
                    .profile
                    .read_setting(0, 0, "", "haptic_intensity")
                    .as_deref(),
                Some("3")
            );
            act("dismiss");
            act("undo");
            assert_eq!(state.borrow().profile.text, snapshot);
            act("groupmode:左摇杆按下");
            act("groupvalue:7");
            assert_eq!(
                state
                    .borrow()
                    .profile
                    .describe_group(0, "左摇杆按下")
                    .unwrap()
                    .1,
                "joystick_mouse"
            );
            act("undo");
            assert_eq!(state.borrow().profile.text, snapshot);
            for (src, name) in [
                ("方向上", "dpad"),
                ("下方键", "four_buttons"),
                ("左摇杆按下", "joystick_move"),
                ("触控板", "single_button"),
                ("菜单", "switches"),
                ("左扳机", "trigger"),
            ] {
                act(&format!("group:{src}"));
                show(&format!("group-{name}"))?;
                act("dismiss");
            }
            act("picker");
            for (idx, name) in [
                "pad",
                "keyboard",
                "numpad",
                "mouse",
                "actionset",
                "system",
                "camera",
            ]
            .iter()
            .enumerate()
            {
                act(&format!("picktab:{idx}"));
                show(&format!("picker-{name}"))?
            }
            act("dismiss");
            for (j, name) in ["gamepad-access", "backup", "settings", "setup"]
                .iter()
                .enumerate()
            {
                act(&format!("nav:{}", j + 1));
                show(name)?
            }
            if args.iter().any(|arg| arg == "--check-backup-ui") {
                use slint::Model;
                let has = |id: &str| w.get_tiles().iter().any(|t| t.action == id);
                let press = |id: &str, button: PointerEventButton| {
                    let tile = w
                        .get_tiles()
                        .iter()
                        .filter(|t| t.action == id)
                        .last()
                        .unwrap_or_else(|| panic!("missing tile {id}"));
                    let position = slint::LogicalPosition::new(
                        (tile.x + tile.w / 2) as f32,
                        (tile.y + tile.h / 2) as f32,
                    );
                    w.window()
                        .dispatch_event(WindowEvent::PointerMoved { position });
                    w.window()
                        .dispatch_event(WindowEvent::PointerPressed { position, button });
                    w.window()
                        .dispatch_event(WindowEvent::PointerReleased { position, button });
                };
                let right_click = |id: &str| press(id, PointerEventButton::Right);
                let left = |id: &str| press(id, PointerEventButton::Left);
                // Refresh the v2 inventory without changing any rules. Stop at the confirmation
                // dialog, even when the physical hardware test is available.
                act("nav:1");
                assert!(!has("manage:1") && has("accessrefresh"));
                for _ in 0..3 {
                    left("accessrefresh");
                }
                if has("accessrules") {
                    left("accessrules");
                    assert!(w.get_modal());
                    show("access-list")?;
                    act("dismiss");
                }
                if has("accesspad:0") {
                    assert!(!has("shield"));
                    left("accesspad:0");
                    if has("shield") {
                        left("shield");
                        assert!(has("accesscommit"));
                        show("access-confirm")?;
                        act("dismiss");
                        assert!(!has("accesscommit"));
                    }
                    left("accesspad:0");
                    assert!(!has("shield"));
                }
                // Only inspect menu actions. Do not confirm deletion or call Steam.
                let menu_fixture=std::env::temp_dir().join(format!("sisr-menu-{}-{}",std::process::id(),version()));
                fs::create_dir(&menu_fixture)?;
                let layout_suffixes = ["PS", "NS", "Xbox"];
                for label in layout_suffixes {
                    fs::write(menu_fixture.join(format!("sample__{label}.vdf")),include_str!("../templates/gamepad.vdf"))?;
                }
                act("nav:2");
                assert!(has("normalize"));
                let before_normalize = w.get_dirty();
                w.set_dirty(true);
                left("normalize");
                assert!(w.get_notice().contains("保存"));
                w.set_dirty(before_normalize);
                w.set_notice("".into());
                w.set_folders(ModelRc::from(
                    [SharedString::from("SISR Studio")].as_slice(),
                ));
                w.set_catalog(ModelRc::from(
                    [SharedString::from("SISR Studio   /   sample__PS.vdf")].as_slice(),
                ));
                *files.borrow_mut() = vec![(
                    "SISR Studio   /   sample__PS.vdf".into(),
                    menu_fixture.join("sample__PS.vdf"),
                )];
                act("folder:0");
                assert!(has("layout:0"));
                left("layout:0");
                assert_eq!(w.get_page(), 2);
                right_click("layout:0");
                assert!(has("trash") && has("copyfile") && has("applyfile"));
                show("backup-live-menu")?;
                left("trash");
                assert!(has("confirmdelete"));
                for label in layout_suffixes {
                    assert!(w.get_tiles().iter().any(|t| t.label == format!("sample__{label}.vdf")));
                }
                show("backup-delete-confirm")?;
                act("dismiss");
                let snapshot_tile = |suffix: &str| w.get_tiles().iter()
                    .find(|t| t.action.starts_with("snap:") && t.label.ends_with(suffix))
                    .unwrap_or_else(||panic!("missing snapshot {suffix}"));
                let manual=snapshot_tile(".046");
                let deleted=snapshot_tile(".051");
                assert!(manual.y < snapshot_tile(".045").y);
                assert!(deleted.y < snapshot_tile(".050").y);
                assert!(snapshot_tile(".045").y + manual.h <= deleted.y);
                show("backup-sections")?;
                left("snaplegacy");
                assert!(has("snapmanual") && has(deleted.action.as_str()) && !has(manual.action.as_str()));
                let latest=snapshot_tile(".067");
                assert!(latest.y < snapshot_tile(".066").y);
                left("snapdown:2");
                assert!(has(deleted.action.as_str()) && !has(latest.action.as_str()));
                left("snapmanual");
                assert!(has(manual.action.as_str()) && has(deleted.action.as_str()));
                let opens_file = |suffix:&str| w.get_tiles().iter()
                    .any(|t| t.action=="layout:0" && t.label.ends_with(suffix));
                left(deleted.action.as_str());
                assert!(opens_file("Deleted-1.vdf"));
                left(manual.action.as_str());
                assert!(opens_file("sample__PS.vdf"));
                assert!(has("layout:0"));
                left("layout:0");
                assert_eq!(w.get_page(), 2);
                right_click("layout:0");
                assert!(has("restoreone") && has("revealbackup") && has("trash") && !has("applyfile"));
                show("backup-snapshot-menu")?;
                left("trash");
                assert!(has("confirmdelete"));
                act("dismiss");
                act("nav:0");
                let mode = w.get_game_mode();
                w.set_game_mode(false);
                act("mode");
                desk.borrow_mut().preview_games(vec![(518030, "Aim Hero".into()), (824270, "KovaaK’s".into())]);
                redraw();
                assert!(has("selectgame:518030") && has("selectgame:824270"));
                assert!(has("game") && has("global"));
                show("running-games")?;
                act("dismiss");
                act("files");
                assert!(has("import") && has("create"));
                show("layout-files")?;
                let was_dirty = w.get_dirty();
                w.set_dirty(false);
                left("create");
                assert!(has("template:0") && has("template:1"));
                left("template:0");
                left("ok"); // Empty names must never publish a file.
                assert!(has("template:1"));
                left("template:1");
                w.set_entry("手柄布局示例".into());
                show("new-layout")?;
                act("dismiss");
                assert!(!has("template:0"));
                w.set_dirty(was_dirty);
                act("files");
                assert!(!w.get_tiles().iter().any(|t| t.label.contains("旧目录")));
                let old_files = files.replace(vec![(
                    "SISR Studio   /   sample__PS.vdf".into(),
                    menu_fixture.join("sample__PS.vdf"),
                )]);
                w.set_catalog(ModelRc::from(
                    [SharedString::from("SISR Studio   /   sample__PS.vdf")].as_slice(),
                ));
                redraw();
                let initial = w.get_file();
                right_click("pick:0");
                assert!(has("trash") && has("openlayoutdir") && has("applyfile") && w.get_file() == initial);
                show("layout-delete-menu")?;
                left("trash");
                assert!(has("confirmdelete"));
                act("dismiss");
                files.replace(old_files);
                for label in layout_suffixes {
                    fs::remove_file(menu_fixture.join(format!("sample__{label}.vdf")))?;
                }
                fs::remove_dir(menu_fixture)?;
                w.invoke_refresh();
                act("pick:999999");
                w.set_game_mode(mode);
                assert!(w.get_notice_kind() < 0 && w.get_notice().contains("失败"));
                show("switch-error")?;
                w.set_notice("".into());
                act("view:0");
                let fixture = Editor::load(Path::new(&args[1]))?;
                let original = state.replace(fixture);
                state.borrow().draw(&w, 0);
                {
                    let mut e = state.borrow_mut();
                    let p = e
                        .profile
                        .manage_set(0, 1, "临时操作集")
                        .unwrap()
                        .manage_set(0, 1, "保留操作集")
                        .unwrap();
                    e.apply(&w, 0, Ok(p), "临时布局");
                }
                redraw();
                left("sets");
                right_click("set:0");
                assert!(!has("delset:0"));
                act("dismiss");
                left("sets");
                left("pickdelete");
                assert!(has("delset:1") && has("delset:2") && !has("delset:0"));
                left("delset:2");
                assert!(has("confirmdelete"));
                act("dismiss");
                assert_eq!(w.get_sets().row_count(), 3);
                left("sets");
                right_click("set:1");
                assert!(has("delset:1"));
                assert_eq!(w.get_set_index(), 0);
                show("set-row-menu")?;
                left("delset:1");
                assert!(has("confirmdelete"));
                left("confirmdelete");
                assert_eq!(w.get_sets().row_count(), 2);
                assert_eq!(w.get_sets().row_data(1).unwrap(), "保留操作集");
                act("undo");
                assert_eq!(w.get_sets().row_count(), 3);
                act("undo");
                w.set_notice("".into());
                act("skin:1");
                act("closequick");
                for (key, name) in [("pad:7", "左摇杆按下"), ("pad:8", "右摇杆按下")] {
                    left(key);
                    assert_eq!(w.get_input_name(), name);
                    assert!(has("trig:0") && has("keys:0") && !has("qbehavior") && !has("qdevice"));
                    if key == "pad:7" {
                        show("quick-stick-click")?;
                    }
                }
                diagnostic::click_stick(&w, 18, 0.78, 0.);
                redraw();
                assert!(has("qbehavior") && !has("trig:0") && !has("qinput:左摇杆按下"));
                left("qbehavior");
                assert!(has("qvalue:6") && has("qnew:2") && has("qshift"));
                show("quick-stick-behaviors")?;
                left("qvalue:1");
                assert!(has("qsens:1") && !has("qbind:左摇杆上") && !has("keys:0"));
                show("quick-mouse-panel")?;
                assert!(has("qsettings") && has("qadvanced"));
                left("qadvanced");
                show("stick-mouse-advanced")?;
                left("dismiss");
                left("qsens:2");
                left("qsens:1");
                assert_eq!(
                    state
                        .borrow()
                        .profile
                        .read_setting(0, 0, "左摇杆", "sensitivity")
                        .as_deref(),
                    Some("105")
                );
                assert_eq!(w.get_input_name(), "左摇杆上");
                assert_eq!(
                    state
                        .borrow()
                        .profile
                        .quick_mode(0, "左摇杆按下")
                        .as_deref(),
                    Some("joystick_mouse")
                );
                left("qbehavior");
                left("qshift");
                assert!(has("qmod:15"));
                left("qmod:0");
                left("qaltvalue:5");
                assert_eq!(w.get_input_name(), "左摇杆上");
                assert_eq!(
                    state
                        .borrow()
                        .profile
                        .mode_shift(0, "左摇杆按下")
                        .unwrap()
                        .1,
                    "dpad"
                );
                act("closequick");
                left("qcenter");
                assert_eq!(w.get_input_name(), "中触控板");
                let mut touch = hid::Touch::default();
                touch.add(0.22, 0.23);
                pads::display_touch(&w, touch);
                show("touch-contact")?;
                touch.click = true;
                pads::display_touch(&w, touch);
                show("touch-click")?;
                touch.click = false;
                touch.add(0.79, 0.68);
                pads::display_touch(&w, touch);
                show("touch-dual")?;
                pads::display_touch(&w, hid::Touch::default());
                left("qbehavior");
                left("qvalue:7");
                assert!(has("qbind:中触控板触摸") && has("qbind:中触控板上"));
                assert!(has("qsettings") && has("qadvanced"));
                left("qadvanced");
                show("touch-advanced")?;
                left("dismiss");
                left("qinput:左触控板");
                assert_eq!(w.get_input_name(), "左触控板");
                left("qinput:中触控板");
                assert!(has("qbind:中触控板上"));
                left("qpad");
                assert_eq!(w.get_input_name(), "左触控板");
                left("qdevice");
                left("qinput:右摇杆上");
                assert_eq!(w.get_input_name(), "右摇杆上");
                left("pad:17");
                assert_eq!(w.get_input_name(), "触控板");
                left("qbehavior");
                assert!(has("qvalue:10") && has("qnew:2"));
                show("quick-touch-behaviors")?;
                left("qvalue:7");
                assert!(has("qbind:右触控板上"));
                show("quick-touch-panel")?;
                left("qbind:右触控板上");
                left("picktab:1");
                left("special:28");
                assert!(
                    state.borrow().profile.sets[0]
                        .rows
                        .iter()
                        .any(|r| r.source == "右触控板上")
                );
                left("qbehavior");
                left("qnew:0");
                w.set_entry("测试菜单".into());
                act("ok");
                assert!(has("qslot:0"));
                left("qadd");
                assert!(has("qslot:4"));
                show("quick-touch-radial")?;
                state.replace(original);
                state.borrow().draw(&w, 0);
                redraw();
            }
            act("nav:0");
            act("view:0");
            diagnostic::verify_sticks(&w, redraw, &mut stick_log)?;
            assert_eq!(state.borrow().profile.text, snapshot);
            for i in stick::FIRST..stick::COUNT {
                diagnostic::click_stick(&w, i, 0.78, 0.);
                act("keys:0");
                act("key:28");
                let source = pads::NAMES[i];
                {
                    let e = state.borrow();
                    assert_eq!(e.profile.describe_group(0, source).unwrap().1, "dpad");
                    assert!(
                        e.profile.sets[0]
                            .rows
                            .iter()
                            .enumerate()
                            .any(|(idx, r)| r.source == source
                                && e.profile
                                    .command_label(0, idx)
                                    .0
                                    .eq_ignore_ascii_case("key_press W")),
                        "{source} not mapped: {}",
                        w.get_status()
                    );
                }
                act("undo");
                assert_eq!(state.borrow().profile.text, snapshot);
            }
            stick_log.push_str("VDF 8 directional bindings + byte-exact undo PASS\n");
            for i in stick::FIRST..stick::COUNT {
                diagnostic::click_stick(&w, i, 0.78, 0.);
                act("key:28");
                assert!(w.get_dirty());
            }
            let assigned = state.borrow().profile.text.clone();
            diagnostic::verify_sticks(&w, redraw, &mut stick_log)?;
            assert_eq!(state.borrow().profile.text, assigned);
            for _ in stick::FIRST..stick::COUNT {
                act("undo");
            }
            assert_eq!(state.borrow().profile.text, snapshot);
            stick_log.push_str("All 8 bindings active and undo PASS\n");
            act("quickgyro");
            assert_eq!(w.get_input_name().as_str(), "陀螺仪");
            for (m, name, key) in [(1,"gyro-mouse","gyro_speed_deadzone"),(4,"gyro-region","position_x")] {
                act(&format!("gmode:{m}"));
                act("group:gyro");
                act("dismiss");
                act("advanced:gyro");
                show(name)?;
                act(&format!("mslide:{key}:50000"));
                assert_eq!(state.borrow().profile.read_setting(0,0,"gyro",key).as_deref(),Some("50"));
                act("dismiss");
                act("undo");
                act("undo");
                assert_eq!(state.borrow().profile.text,snapshot);
                act("quickgyro");
            }
            for (m, name) in [(2,"gyro-view"),(5,"gyro-deflection")] {
                act(&format!("gmode:{m}"));
                act("advanced:gyro");
                show(name)?;
                act("dismiss");
                act("undo");
                assert_eq!(state.borrow().profile.text,snapshot);
                act("quickgyro");
            }
            act("gmode:3");
            assert_eq!(w.get_gyro(), 3);
            assert_eq!(w.get_input_name().as_str(), "陀螺仪");
            shot("quick-gyro-test.png")?;
            act("gyrokey:2");
            act("gyrokey:3");
            assert_eq!(w.get_input_name().as_str(), "陀螺仪");
            show("gyro-picker")?;
            act("group:gyro");
            show("gyro-picker-settings")?;
            act("dismiss");
            act("undo");
            act("undo");
            act("undo");
            assert_eq!(state.borrow().profile.text, snapshot);
            w.invoke_hot("下方键".into());
            act("trig:0");
            assert!(!w.get_dirty());
            assert!(!w.get_timeline());
        }
        w.invoke_change_mode(2);
        shot("switch-test.png")?;
        w.invoke_change_mode(0);
        shot("xbox-test.png")?;
        w.invoke_change_mode(1);
        w.invoke_operate("cursor".into(), 0);
        shot("sets-test.png")?;
        w.invoke_operate("dismiss".into(), 0);
        for (id, name) in [
            ("nav:1", "shield"),
            ("nav:2", "backup"),
            ("nav:3", "settings"),
            ("nav:5", "rumble"),
            ("nav:4", "install"),
            ("nav:0", "main"),
            ("view:0", "quick"),
            ("picker", "picker"),
        ] {
            w.invoke_operate(id.into(), 0);
            shot(&format!("{name}-test.png"))?;
            if id=="nav:0" {
                use slint::Model;
                w.invoke_operate("psmodels".into(),0);
                shot("psmodels-test.png")?;
                for action in ["psmodel:0","psmodel:1","psmodel:2","psmodel:3"]{
                    assert!(w.get_tiles().iter().any(|t|t.action==action),"missing {action}");
                }
                w.invoke_operate("dismiss".into(),0);
            }
            if id=="nav:5" {
                use slint::Model;
                assert_eq!(w.get_page(),5);
                for action in ["rumb:test","rumb:game","rumb:sets","rumb:buttons","rumb:left","rumb:right"]{
                    assert!(w.get_tiles().iter().any(|t|t.action==action),"missing {action}");
                }
            }
        }
        w.invoke_operate("dismiss".into(), 0);
        w.set_page(0);
        w.invoke_macro_action(0, 0);
        assert!(w.get_timeline());
        w.invoke_assign(55);
        shot("macro-test.png")?;
        if let Some(old) = backup_editor {
            w.invoke_macro_action(1, 0);
            state.replace(old);
            state.borrow().draw(&w, 0);
            w.invoke_follow("上方键".into(), true);
            assert_eq!(w.get_set_index(), 1);
            w.invoke_follow("上方键".into(), false);
            assert_eq!(w.get_set_index(), 0);
            w.invoke_select_row(0);
            w.invoke_macro_action(0, 0);
            w.invoke_assign(55);
        }
        w.invoke_macro_action(2, 0);
        assert!(w.get_dirty());
        w.invoke_undo();
        assert!(!w.get_dirty());
        w.invoke_operate("redo".into(), 0);
        assert!(w.get_dirty());
        w.invoke_undo();
        w.invoke_select_row(0);
        w.invoke_assign(57);
        assert!(w.get_dirty());
        w.invoke_undo();
        assert!(!w.get_dirty());
        w.invoke_select_row(0);
        w.invoke_assign(57);
        w.invoke_save();
        assert!(!w.get_dirty());
        use slint::platform::WindowEvent;
        w.window().set_size(slint::PhysicalSize::new(1400, 900));
        w.window()
            .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.25 });
        w.window().dispatch_event(WindowEvent::Resized {
            size: slint::LogicalSize::new(1120., 720.),
        });
        assert_eq!(w.get_frame_w(), 1120);
        assert_eq!(w.get_frame_h(), 720);
        w.invoke_hot("下方键".into());
        shot("minimum-dpi-test.png")?;
        w.invoke_operate("nav:1".into(), 0);
        shot("access-minimum.png")?;
        w.invoke_operate("nav:0".into(), 0);
        diagnostic::verify_sticks(&w, redraw, &mut stick_log)?;
        fs::write(root().join("stick-check.txt"), stick_log)?;
        w.invoke_operate("view:0".into(), 0);
        redraw();
        diagnostic::verify_pointer_cancel(&w);
        signal_row::Monitor::demo(&w);
        assert!(slint::Model::row_count(&w.get_signals()) > 0);
        assert!(slint::Model::row_count(&w.get_physical_signals()) > 0);
        shot("signal-row.png")?;
        // A lost virtual handle must clear even a full row, regardless of raw input.
        let old = w.get_pressed();
        let old_rows = w.get_rows();
        let old_mode = w.get_game_mode();
        w.set_game_mode(true);
        w.set_rows(ModelRc::from([ui::Mapping {
            source: pads::NAMES[0].into(),
            trigger: "普通按压".into(),
            output: "键盘 · SPACE".into(),
        }].as_slice()));
        w.set_pressed(ModelRc::from([true; stick::COUNT].as_slice()));
        let mut monitor = signal_row::Monitor::default();
        monitor.tick(&w, None);
        assert_eq!(slint::Model::row_count(&w.get_signals()), 0);
        assert!(slint::Model::row_count(&w.get_physical_signals()) > 0);
        w.set_rows(old_rows);
        w.set_game_mode(old_mode);
        w.set_pressed(old);
        w.invoke_operate("cursor".into(), 0);
        shot("minimum-dialog-test.png")?;
        w.hide()?;
        return Ok(());
    }
    let boot = regular && args.iter().all(|a| a == "--studio-relay" || a == "--engine");
    if boot {
        let _ = std::thread::Builder::new().name("library-art".into()).spawn(|| {
            if let Err(e)=shortcut::art::install(){ eprintln!("Steam 图片补全失败：{e}"); }
        });
    }
    let _startup = boot.then(|| startup_cycle::start(&w, game));
    if !boot && !w.get_game_mode()
        && (args.iter().any(|a| a == "--studio-relay")
            || (engine::steam_session()
                && (args.is_empty() || args.iter().any(|a| a == "--engine"))))
    {
        if let Err(e) = steam::output_gate(false) {
            w.set_paused(true);
            notify(&w, -1, e);
        } else {
            w.invoke_toggle();
        }
    }
    let _cycle =
        if args.iter().any(|a| a == "--qa-cycle") && args.iter().any(|a| a == "--studio-relay") {
            Some(diagnostic::cycle(&w)?)
        } else {
            None
        };
    if args.iter().any(|a| a == "--holdtest") {
        engine::probe()?;
        slint::Timer::single_shot(std::time::Duration::from_secs(6), || {
            let _ = slint::quit_event_loop();
        });
    }
    w.run()?;
    Ok(())
}

#![windows_subsystem = "windows"]
// Track content-only source changes even when a copied file retains an older
// mtime. Cargo records the value in its dep-info without a runtime check.
const _: Option<&str> = option_env!("SISR_BUILD_INPUT_SHA256");
mod advanced;
mod catalog;
mod controller;
mod guide_relay;
mod cli;
mod desktop;
mod menu_hud;
#[path = "../installer/driver_status.rs"]
mod driver_status;
#[path = "../installer/driver_support.rs"]
mod driver_support;
mod diagnostic;
mod detection;
mod edit;
mod editor_files;
mod engine;
mod exit_guard;
mod tray;
mod hid;
mod i18n;
mod isolation;
mod live_rows;
mod mode_switch;
mod ui_watch;
mod motion_ms;
mod pads;
mod physical;
mod picker;
mod profile;
mod ps;
mod rumble;
mod runtime_log;
mod sets;
mod shortcut;
mod signal_row;
mod smoke;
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
const WINDOW_TITLE: &str = concat!("SISR Studio ", env!("SISR_DISPLAY_VERSION"));
const PRODUCT_NAME: &str = "SISR Studio";

fn dialog_title(action: &str) -> Vec<u16> {
    let title = if action.is_empty() {
        PRODUCT_NAME.to_owned()
    } else {
        format!("{} · {PRODUCT_NAME}", i18n::tr(action))
    };
    title.encode_utf16().chain(std::iter::once(0)).collect()
}

fn choose() -> Option<PathBuf> {
    choose_file("vdf", "Steam 手柄布局文件", "打开手柄布局")
}

fn choose_file(ext: &str, label: &str, caption: &str) -> Option<PathBuf> {
    let mut path = [0u16; 32768];
    let filter: Vec<_> = format!("{} (*.{ext})\0*.{ext}\0\0", i18n::tr(label))
        .encode_utf16()
        .collect();
    let title = dialog_title(caption);
    let mut dialog = OPENFILENAMEW::default();
    dialog.lStructSize = std::mem::size_of_val(&dialog) as u32;
    dialog.hwndOwner = unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow() };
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
    // The toast may expire while the user is in a game. Keep the last
    // failure in memory until acknowledged, independent of later hints.
    if kind < 0 { u.set_last_issue(text.clone()); }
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

fn global_mode(prefs: &serde_json::Value) -> Option<i32> {
    prefs["GlobalOutputMode"].as_u64().filter(|m| *m <= 2).map(|m| m as i32)
}

#[test]
fn output_preference_is_validated() {
    for (value, expected) in [(0, Some(0)), (1, Some(1)), (2, Some(2)), (-1, None), (3, None)] {
        assert_eq!(global_mode(&serde_json::json!({"GlobalOutputMode": value})), expected);
    }
    assert_eq!(global_mode(&serde_json::json!({})), None);
}

fn load_mode(
    u: &ui::Studio,
    ed: &mut Editor,
    sync: &mut steam::Sync,
    game: bool,
) -> Result<(), String> {
    // Choosing game mode in the panel opens what this particular game
    // already uses. An explicit layout selection still goes through select().
    let panel = (game && u.get_panel_app() > 0).then(|| catalog::GameIdentity {
        app: u.get_panel_app() as u32,
        user: catalog::input_account(),
    });
    load_mode_for(u, ed, sync, game, panel)
}

fn load_mode_for(
    u: &Studio,
    ed: &mut Editor,
    sync: &mut steam::Sync,
    game: bool,
    foreground: Option<catalog::GameIdentity>,
) -> Result<(), String> {
    let id = if game { catalog::selected_game().unwrap_or(0) } else { 0 };
    if foreground.is_some_and(|expected| expected.app != id || !expected.current()) {
        return Err("前台游戏已改变，请重试".into());
    }
    let mode = if game {
        pads::detected_physical_mode(u).unwrap_or_else(|| u.get_mode())
    } else {
        global_mode(&desktop::prefs()).unwrap_or(u.get_mode())
    };
    let pasted = catalog::take_paste(game);
    let mut auto_created = false;
    let next = if let Some(target) = foreground.filter(|_| pasted.is_none()) {
        let (doc, created) = catalog::open_foreground(target, mode)?;
        auto_created = created;
        doc
    } else if let Some(path) = pasted.clone().or_else(|| catalog::preferred(game)) {
        let doc = Editor::load(&path)?;
        catalog::for_output(&doc, mode, game)?.0
    } else if game && id != 0 && catalog::target(true).is_some() {
        let (doc, created) = catalog::ensure_default_game_vdf(id, mode)?;
        auto_created = created;
        doc
    } else {
        catalog::template_for(mode, game)?
    };
    if foreground.is_some_and(|expected| {
        !expected.current() || id != expected.app
            || next.path.as_deref().is_none_or(|p| !catalog::is_current_layout(p, true))
    }) {
        return Err("前台游戏已改变，请重试".into());
    }
    let returning = game && !u.get_game_mode();
    if returning { catalog::shared::detach(); }
    u.set_mode(mode);
    u.set_game_mode(game);
    u.set_layout_game_id(id as i32);
    u.set_game(if id == 0 { "".into() } else { catalog::title(&id.to_string()).into() });
    *ed = next;
    u.set_sync_result(0);
    ed.draw(u, 0);
    // A foreground change already opened and verified the exact layout.
    // Don't walk the rest of the Steam library on the hotkey callback.
    if foreground.is_some() {
        u.set_scan_requested(true);
    } else {
        u.invoke_refresh();
    }
    if returning && isolation::leave_global() {
        // A mode change must not immediately overwrite the restored preference.
        if let Some(target) = foreground {
            sync.follow_game(u, ed, target);
        } else {
            sync.follow();
        }
        u.set_status("正在恢复各游戏原有的 Steam Input 设置".into());
        return Ok(());
    }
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
    } else if let Some(target) = foreground.filter(|_| !auto_created && pasted.is_none()) {
        // Focusing a different game is a read, never a request to overwrite
        // Steam's live mapping with whichever local file was newest.
        sync.follow_game(u, ed, target);
        notify_layout(u, 0, format!("已打开 {}，正在读取 Steam 当前布局", ed.file));
    } else if pasted.is_some() || (game && id != 0) {
        sync.select(u, ed, auto_created);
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
struct Revision {
    text:String,
    rules:timeline::protection::Rules,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Origin {
    #[default]
    Managed,
    Example,
    Template,
    Preview(PathBuf),
    Backup(PathBuf),
    Local(PathBuf),
    Removed,
}

struct Editor {
    origin: Origin,
    delays: timeline::protection::Guard,
    edited_at: Option<std::time::SystemTime>,
    conflict: Option<sync::conflict::Conflict>,
    version: u64,
    redo: Vec<Revision>,
    profile: Profile,
    file: String,
    history: Vec<Revision>,
    saved: String,
    base: String,
    path: Option<PathBuf>,
    backed: bool,
    sync_blocked: bool,
}
impl Editor {
    // Browsing a snapshot or a loose file must not run the gyro migration.
    fn read_original(p: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(p).map_err(|e| e.to_string())?;
        catalog::open_profile(text).map(|profile| Self::from_profile(p, profile))
    }
    fn browse(p: &Path, game: bool) -> Result<Self, String> {
        if catalog::is_current_layout(p, game) {
            return Self::load(p);
        }
        let mut doc = Self::read_original(p)?;
        doc.origin = Origin::Local(p.to_owned());
        doc.path = None;
        Ok(doc)
    }

    fn load(p: &Path) -> Result<Self, String> {
        let raw_text = fs::read_to_string(p).map_err(|e| e.to_string())?;
        let text = if !catalog::is_internal_layout(p) && motion_ms::owns_steam_mapping() {
            if let Ok((converted, true)) = motion_ms::enforce_vdf_lossless_base(&raw_text) {
                if !p.starts_with(desktop::backup_dir()) {
                    catalog::replace_gyro_base(p,raw_text,converted.clone())?;
                }
                converted
            } else {
                raw_text
            }
        } else {
            raw_text
        };
        catalog::open_profile(text).map(|profile| Self::from_profile(p, profile))
    }

    fn from_profile(p: &Path, profile: Profile) -> Self {
        let text = profile.text.clone();
        Self {
            origin: Origin::Managed,
            delays: timeline::protection::Guard::load(p),
            profile,
            file: p.file_name().unwrap_or_default().to_string_lossy().into(),
            history: vec![],
            version: version(),
            edited_at: None,
            conflict: None,
            redo: vec![],
            base: text.clone(),
            path: Some(p.to_owned()),
            backed: false,
            sync_blocked: false,
            saved: text,
        }
    }
    fn remember_revision(&mut self,text:String) {
        let rules = self.delays.rules.clone();
        self.delays.cancel();
        self.delays.rules.retain_after_edit(&text,&self.profile.text);
        self.history.push(Revision{text,rules});
    }

    // Parse before moving either stack. The delay rules belong to the same
    // revision as the VDF, including when the next layer no longer exists.
    fn restore_revision(&mut self, redo: bool) -> Result<bool, String> {
        let (source, destination) = if redo {
            (&mut self.redo, &mut self.history)
        } else {
            (&mut self.history, &mut self.redo)
        };
        let Some(revision) = source.last() else { return Ok(false) };
        let mut text = revision.text.clone();
        if motion_ms::owns_steam_mapping()
            && let Ok((converted, true)) = motion_ms::enforce_vdf_lossless_base(&text)
        {
            text = converted;
        }
        let profile = Profile::parse_selected(text.clone(), self.profile.layer.as_deref())
            .or_else(|_| Profile::parse(text))?;
        let Some(revision) = source.pop() else { return Ok(false) };
        self.delays.cancel();
        destination.push(Revision {
            text: std::mem::replace(&mut self.profile, profile).text,
            rules: std::mem::replace(&mut self.delays.rules, revision.rules),
        });
        self.version = version();
        self.edited_at = Some(std::time::SystemTime::now());
        Ok(true)
    }

    fn persist_delays(&mut self, w: &Studio) -> bool {
        if !self.delays.changed() || self.base != self.profile.text || self.sync_blocked {
            return true;
        }
        if let Some(path) = self.path.as_deref().filter(|p| catalog::is_current_layout(p, w.get_game_mode()))
            && let Err(reason) = self.delays.persist(path, &self.base)
        {
            notify(w, -1, format!("布局已保存，延长保护未登记 · {reason}"));
            return false;
        }
        true
    }

    fn draw_external(&self, w: &Studio, set: usize) {
        // Never restore a numeric row across a document replacement. A menu can
        // still point at that row even after the binding itself was deleted.
        if w.get_modal() || !w.get_input_name().is_empty() {
            w.set_stale_mapping(true);
        }
        self.draw(w, set);
    }
    fn draw(&self, w: &Studio, set: usize) {
        let label = self.path.as_deref().and_then(catalog::shared::source_name);
        self.describe(w);
        if w.get_file().as_str() != label.as_deref().unwrap_or(&self.file) || (w.get_sync_result() == -2 && !self.sync_blocked) {
            w.set_sync_result(0);
        }
        let set = self.profile.visible_set(set);
        let mut targets = vec![
            SharedString::from("无"),
            SharedString::from("上一操作集"),
        ];
        let base_sets = self
            .profile
            .sets
            .len()
            .saturating_sub(usize::from(self.profile.layer.is_some()));
        targets.extend(
            self.profile.sets[..base_sets]
                .iter()
                .map(|s| SharedString::from(&s.title)),
        );
        w.set_targets(ModelRc::from(targets.as_slice()));
        w.set_gyro(self.profile.gyro(set));
        let mouse = |source: &str| {
            self.profile.quick_mode(set, source).as_deref() == Some("joystick_mouse")
        };
        w.set_mouse_sticks(i32::from(mouse("左摇杆")) + 2 * i32::from(mouse("右摇杆")));
        w.set_layout_loaded(self.path.is_some() || matches!(self.origin, Origin::Local(_)));
        w.set_file(label.as_deref().unwrap_or(&self.file).into());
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
        motion_ms::sync_active_vdf(self.path.as_deref(), &self.file, &self.profile, set);
        w.set_input_name("".into());
        w.set_trigger_index(0);
        w.set_selected(-1);
        w.set_selection("请选择要编辑的指令，再选择输出按键".into());
    }
    fn apply(&mut self, w: &Studio, set: usize, next: Result<Profile, String>, msg: &str) {
        match next {
            Ok(mut new) => {
                if motion_ms::owns_steam_mapping()
                    && let Ok((converted, true)) = motion_ms::enforce_vdf_lossless_base(&new.text)
                    && let Ok(healed) =
                        Profile::parse_selected(converted.clone(), new.layer.as_deref())
                            .or_else(|_| Profile::parse(converted))
                {
                    new = healed;
                }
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
                self.edited_at = Some(std::time::SystemTime::now());
                self.redo.clear();
                if self.history.len() >= 32 {
                    self.history.remove(0);
                }
                let old = std::mem::replace(&mut self.profile,new).text;
                self.remember_revision(old);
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
                    let check = Self::read_original(&dest)?;
                    if check.profile.text != self.profile.text {
                        return Err("导出校验失败".into());
                    }
                    self.saved = self.profile.text.clone();
                    let _ = motion_ms::save_current_sidecar_for(&dest);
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
    if args.first().is_some_and(|s| s == "--cli") { std::process::exit(cli::run(&args[1..])); }
    if (args.is_empty() || args.iter().all(|a| a=="--engine" || a=="--studio-relay")) && engine::steam_session() && hid::steam_map::join() {
        return Ok(());
    }
    if args.first().is_some_and(|s| s == "--gih-broker") { return hid::gih::broker(&args).map_err(Into::into); }
    if args.len() == 1 && args[0] == "--fill-library-art" {
        shortcut::art::install()?;
        return Ok(());
    }
    if args.len() == 1 && args[0]=="--setup-steam" {
        std::process::exit(shortcut::setup());
    }
    if args.len() == 1 && args[0] == "--register-steam" {
        let gid = shortcut::register_offline()?;
        println!("RUNGAMEID={gid}");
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
    if args.len()==2 && args[0]=="--ds4-mapped-trial" && args[1]=="--confirm" { return hid::mapped::trial().map_err(Into::into); }
    if args.len()==1 && args[0]=="--mapped-loopback" { return hid::mapped::loopback().map_err(Into::into); }
    if args.first().is_some_and(|a| a == "--switch-check") {
        use std::os::windows::process::CommandExt;
        let helper=engine::verified("GIH.Switch.exe")?;
        let output=std::process::Command::new(helper).arg("--check").creation_flags(0x08000000).output()?;
        let mut report=output.stdout;
        report.extend_from_slice(&output.stderr);
        fs::write(root().join("switch-check.txt"),report)?;
        if !output.status.success(){return Err("USB 设备或候选驱动检查失败".into())}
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
    w.on_matches_shift(|mask, held| mask & held != 0);
    w.set_window_caption(WINDOW_TITLE.into());
    if !exit_guard::install() {
        eprintln!("未检测到可保护的窗口事件队列，仍可通过主窗口正常退出。");
    }
    if let Ok(icon) = slint::Image::load_from_path(&root().join("assets/app.png")) {
        w.set_brand(icon);
    }
    w.window().set_size(slint::LogicalSize::new(1400., 880.));
    let regular = args.is_empty() || args.iter().any(|a| a == "--studio-relay" || a == "--engine");
    if regular { ps::observe(&hid::pads()); ps::commit(ps::wanted(1)); }
    let preferences = desktop::prefs();
    if args.is_empty() && !engine::steam_session()
        && !preferences["GameMode"].as_bool().unwrap_or(false)
        && shortcut::forward_to_steam().is_ok()
    {
        return Ok(());
    }
    let smoke = args.first().is_some_and(|s| s == "--smoke");
    i18n::install(&w, &preferences, smoke);
    desktop::theme::init(&w, &preferences, smoke);
    // UX tests run two isolated instances and check the same startup path.
    w.set_menu_hud(preferences["MenuHud"].as_bool().unwrap_or(true));
    crate::tray::set(preferences["CloseToTray"].as_bool().unwrap_or(false));
    w.set_extended_sequences(desktop::extends_sequences(&preferences));
    if regular {
        motion_ms::init_idle_calibration(&preferences);
        let _ = motion_ms::enabled();
    }
    let game = regular && preferences["GameMode"].as_bool().unwrap_or(false);
    w.set_game_mode(game);
    w.set_syncing(regular && preferences["LiveSync"].as_bool().unwrap_or(false));
    let initial = args
        .first()
        .filter(|a| !a.to_string_lossy().starts_with("--") || *a == "--smoke")
        .map(PathBuf::from)
        .or_else(|| catalog::preferred(game));
    w.set_first_visit(regular && preferences.as_object().is_some_and(|j| j.is_empty())
        && initial.is_none() && !crate::editor_files::root().join("Data/settings.json").is_file()
        && !root().join("Data/settings.json").is_file());
    let retention_error = if regular {
        let keep = preferences["Retention"].as_i64().unwrap_or(30).clamp(1, 100) as i32;
        catalog::snapshot::enforce_retention(&desktop::backup_dir(), keep).err()
    } else { None };
    // Choose the last-used layout before conversion changes modification times.
    // Take the snapshot before Editor::load can repair even the first file.
    let boot = regular && args.iter().all(|a| a == "--studio-relay" || a == "--engine");
    let gyro_error = if boot && motion_ms::owns_steam_mapping() {
        motion_ms::enforce_all_catalog_vdfs(None).err().inspect(|_| {
            motion_ms::set_enabled_runtime(false);
        })
    } else {
        None
    };
    let first = initial.as_deref().map(|p| {
        if regular || smoke { Editor::load(p) } else { Editor::browse(p, game) }
    });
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
                delays: Default::default(),
                profile: Profile::parse(text.clone())?,
                origin: Origin::Example,
                file: "示例 · PS4".into(),
                history: vec![],
                version: version(),
                edited_at: None,
                conflict: None,
                redo: vec![],
                base: text.clone(),
                path: None,
                backed: false,
                sync_blocked: false,
                saved: text,
            }
        }
    };
    if editor.origin == Origin::Example && !smoke {
        if let Ok(template) = catalog::template(1) {
            editor = template;
            w.set_status("暂无自定义布局，可根据 Steam 模板创建布局".into())
        }
    }
    if regular && !game && let Some(mode) = global_mode(&preferences) {
        let selected = match editor.path.as_deref() {
            Some(path) if catalog::is_current_layout(path, false) => catalog::for_output(&editor, mode, false).map(|pair| pair.0),
            None => catalog::template_for(mode, false),
            _ => Err("当前文件不属于全局布局目录".into()),
        };
        match selected {
            Ok(doc) => editor = doc,
            Err(err) => w.set_status(format!("未能恢复上次的输出型号 · {err}").into()),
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
    let mut suspended=false;
    let mut retry_pads=std::time::Instant::now()+std::time::Duration::from_millis(500);
    let mut retry_ms=500u64;
    let mut pads = match pads::Pads::new() {
        Ok(p) => Some(p),
        Err(e) => {
            w.set_device(e.into());
            None
        }
    };
    let weak = w.as_weak();
    let meter_view = Rc::new(std::cell::OnceCell::<std::rc::Weak<RefCell<desktop::Desk>>>::new());
    let meter_target = meter_view.clone();
    let hud_state = Rc::new(std::cell::OnceCell::<std::rc::Weak<RefCell<Editor>>>::new());
    let hud_target = hud_state.clone();
    let mut hud = menu_hud::Hud::default();
    let eng = engine.clone();
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(16),
        move || {
            if let Some(w) = weak.upgrade() {
                crate::ui_watch::mark(crate::ui_watch::Phase::Engine);
                eng.borrow_mut().tick(&w);
                motion_ms::mouse::running(regular && w.get_running() && !w.get_paused()
                    && !w.get_stopping() && !hid::switcher::transitioning() && !hid::switcher::recovery_pending());
                crate::ui_watch::mark(crate::ui_watch::Phase::Access);
                if hid::switcher::suspend_hid(){
                    if !suspended {
                        drop(pads.take());
                        pads::clear_source(&w);
                        w.set_device("正在切换手柄访问方式".into());
                        suspended=true;
                    }
                    hid::switcher::released();
                }else if pads.is_none() && (suspended||std::time::Instant::now()>=retry_pads) {
                    suspended=false;
                    match pads::Pads::new(){
                        Ok(p)=>{pads=Some(p);retry_ms=500;}
                        Err(error)=>{
                            w.set_device(error.into());
                            retry_ms=(retry_ms*2).min(8000);
                            retry_pads=std::time::Instant::now()+std::time::Duration::from_millis(retry_ms);
                        }
                    }
                }
                // The relay owns USB detach/attach. Do not pump SDL or open
                // transient HID interfaces on the window thread in this gap.
                // The independent engine and capture workers continue running.
                crate::ui_watch::mark(crate::ui_watch::Phase::Switch);
                if eng.borrow().changing() {
                    hud.hide();
                    if let Some(p) = &mut pads {
                        p.resume_scan = true;
                        p.physical_reports.clear();
                    }
                    return;
                }
                if w.get_covered() && desktop::game_panel::has_focus() {
                    w.set_covered(false);
                }
                crate::ui_watch::mark(crate::ui_watch::Phase::Reports);
                let reports=signals.reports(&w);
                if let Some(p) = &mut pads {
                    p.poll_with_output(&w,reports.as_ref().map(|batch|batch.last.model));
                    crate::ui_watch::mark(crate::ui_watch::Phase::Motors);
                    if w.get_startup_check().is_empty() && (regular || w.get_page()==5) { vibration.tick(&w,p); }
                }
                crate::ui_watch::mark(crate::ui_watch::Phase::Preview);
                signals.tick(&w, pads.as_ref(),reports.as_ref());
                live_rows::tick(&w);
                if regular && w.get_running() && !w.get_paused()
                    && !w.get_stopping() && !suspended && w.get_physical_count()>0
                    && !w.get_stale_mapping() && !w.get_modal()
                    && let Some(state)=hud_target.get().and_then(std::rc::Weak::upgrade)
                    && let Ok(ed)=state.try_borrow() {
                    hud.tick(&w,&ed.profile,reports.as_ref().map_or(0,|b|b.last.keys as u32));
                } else { hud.hide(); }
                if w.get_page()==0
                    && let Some(view)=meter_target.get().and_then(std::rc::Weak::upgrade)
                    && let Ok(view)=view.try_borrow(){
                    view.menu_preview(&w);
                }
                if w.get_page() == 5 && !w.get_modal() && !w.get_covered()
                    && let Some(view) = meter_target.get().and_then(std::rc::Weak::upgrade)
                    && let Ok(mut view) = view.try_borrow_mut()
                {
                    view.refresh_travel(&w);
                }
                crate::ui_watch::mark(crate::ui_watch::Phase::Events);
            }
        },
    );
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
    let _ = hud_state.set(Rc::downgrade(&state));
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
    let pending_mode = Rc::new(std::cell::Cell::new(None::<(i32,u64)>));
    let _mode_timer = mode_switch::wire(&w, regular, state.clone(), engine.clone(), live.clone(), pending_mode.clone());
    let menu_pending = pending_mode.clone();
    let sync_handle = live.clone();
    if regular && !game {
        live.borrow_mut().follow()
    }
    let virtual_name = RefCell::new(steam::VirtualName::default());
    let gordon_desktop = RefCell::new(steam::gordon_desktop::Watch::default());
    let watch = RefCell::new(regular.then(|| sync::Watch::start(&w)).flatten());
    let file_timer = slint::Timer::default();
    let weak = w.as_weak();
    let session = state.clone();
    file_timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(250),
        move || {
            if let Some(w) = weak.upgrade() { w.invoke_poll_layout(false); }
        },
    );
    let weak = w.as_weak();
    w.on_poll_layout(
        move |ready| {
            let Some(w) = weak.upgrade() else { return };
            let reply = watch.borrow_mut().as_mut().and_then(sync::Watch::take);
            if (ready && reply.is_none()) || !w.get_startup_check().is_empty() { return; }
            if regular && !ready {
                physical::game_mode(w.get_game_mode());
                gordon_desktop.borrow_mut().poll(&w);
                hid::gordon::set_motion_active(
                    w.get_running() && !w.get_paused() && !w.get_stopping()
                        && w.get_gyro() == 1 && !w.get_game_mode()
                        && !hid::mapped::source_bridge()
                        && physical::selected_kind() == Some(hid::gordon::TYPE)
                        && session.try_borrow().is_ok_and(|ed| {
                            let i=w.get_set_index() as usize;
                            i < ed.profile.sets.len() && ed.profile.text == ed.base
                                && ed.profile.read_setting(i,0,"gyro",advanced::GYRO_MASK)
                                    .and_then(|s|s.parse::<i64>().ok())
                                    .is_some_and(|mask| matches!(mask, 2 | 33554432 | 33554434))
                                && ed.profile.read_setting(i,0,"gyro","gyro_button_invert").as_deref()==Some("1")
                        }),
                );
                if let Some(e)=physical::take_error(){ notify(&w,-1,e); }
                virtual_name.borrow_mut().poll(&w);
            }
            if physical::busy() {return;}
            if pending_mode.get().is_some()
                || w.get_timeline()
                || w.get_block_sync()
                || (w.get_choosing_command() && !w.get_entry().is_empty())
                || w.get_pointer_owner() != 0
            {
                return;
            }
            let Ok(mut ed) = session.try_borrow_mut() else {
                return;
            };
            // A delayed read may arrive after a drag, edit, change of
            // layout or MS toggle. Never let it trigger a save for a new draft.
            let ms = motion_ms::owns_steam_mapping();
            let reply = reply.filter(|r| r.current(&ed, ms));
            if ready && reply.is_none() { return; }
            if regular && physical::take_apply() {
                sync_handle.borrow_mut().cancel();
                if let Some(path)=ed.path.as_deref()
                    && !ed.sync_blocked && ed.profile.text==ed.base
                    && catalog::is_current_layout(path,w.get_game_mode())
                {
                    if w.get_game_mode() {
                        match catalog::for_selection(&ed,w.get_mode(),true) {
                            Ok((updated,true))=>{*ed=updated;ed.draw_external(&w,w.get_set_index() as usize);}
                            Ok(_)=>{}
                            Err(e)=>{notify(&w,-1,e);return;}
                        }
                    }
                    if let Some(p)=ed.path.as_deref(){sync_handle.borrow_mut().send(&w,p,ed.version);}
                }
            }
            let Some(path) = ed.path.as_deref() else { return };
            if ed.sync_blocked { return; }
            if w.get_game_mode() && w.get_layout_game_id() != catalog::selected_game().unwrap_or(0) as i32 {
                sync_handle.borrow_mut().cancel();
                if w.get_dirty() {
                    w.set_status("原游戏已退出，自动同步已暂停。请另存副本或撤销修改。".into());
                }
                return;
            }
            if sync_handle.borrow().editing_in_steam() {
                ed.delays.cancel();
                // Probe only. Neither heal the file nor publish a local draft during a native edit.
                sync_handle.borrow_mut().tick(&w,&mut ed);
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
            // Only a clean, idle document can use the read-only fast path.
            // Explicit writes, repairs and Steam replies still confirm the
            // current disk contents immediately before acting.
            let clean = ed.base == ed.profile.text && !ed.delays.pending()
                && !sync_handle.borrow().pending_write() && !sync_handle.borrow().needs_fast_tick();
            if clean && reply.is_none()
                && watch.borrow_mut().as_mut().is_some_and(|watch| watch.request(path, &ed, ms)) {
                return;
            }
            let change = if clean && reply.is_some_and(|r| r.unchanged()) {
                Ok(sync::Change::No)
            } else {
                let backups = desktop::backup_dir().join("session");
                if w.get_syncing() && ed.base != ed.profile.text {
                    catalog::save_family(&mut ed, w.get_game_mode(), w.get_mode(), &backups)
                } else { ed.sync(false, &backups) }
            };
            match change {
                Ok(sync::Change::No) => {}
                Ok(sync::Change::Read) => {
                    w.set_sync_result(0);
                    if !w.get_syncing() || !w.get_extended_sequences() { ed.delays.cancel(); }
                    ed.draw_external(&w, w.get_set_index() as usize);
                    w.set_status("已加载其他应用对布局的更改".into());
                    // A file notification is not an instruction to re-select Steam's layout.
                    sync_handle.borrow_mut().cancel();
                    w.set_dirty(false);
                }
                Ok(sync::Change::Written) => {
                    ed.describe(&w);
                    ed.persist_delays(&w);
                    if w.get_file().as_str() != ed.file {
                        let keep = w.get_modal().then(|| {
                            (w.get_selected(), w.get_input_name(), w.get_trigger_index())
                        });
                        ed.draw(&w, w.get_set_index() as usize);
                        if let Some((sel, input, trig)) = keep {
                            w.set_selected(sel);
                            w.set_input_name(input);
                            w.set_trigger_index(trig);
                        }
                        w.invoke_refresh();
                    }
                    w.set_dirty(false);
                    w.set_document_changed(false);
                    w.set_status("当前布局已保存，正在等待 Steam 确认".into());
                    if let Some(p) = &ed.path {
                        sync_handle.borrow_mut().auto_send(&w, p, ed.version);
                    }
                }
                Err(e) => {
                    ed.describe(&w);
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
            ed.delays.cancel();
            ui.set_syncing(false);
            pause_handle.borrow_mut().pause_auto(&ui);
            ui.set_status("实时同步已关闭，后续更改需手动保存".into());
            desktop::remember(&ui, "LiveSync", false);
            return;
        }
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let msg = i18n::wide("是否为所有布局开启实时同步？当前及后续修改会自动保存并尝试应用到 Steam。首次写入前会备份原文件。切换游戏或重启后仍生效，示例和预览不会写回。");
        let ttl = dialog_title("开启实时同步");
        if unsafe {
            MessageBoxW(
                windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow(),
                msg.as_ptr(),
                ttl.as_ptr(),
                MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
            )
        } == IDYES
        {
            ed.sync_blocked = false;
            ui.set_sync_result(0);
            // A pending observation from a manual save while paused must
            // never become a new permission to repair when syncing resumes.
            ed.delays.cancel();
            ui.set_syncing(true);

            ui.set_status("实时同步已开启".into());
            desktop::remember(&ui, "LiveSync", true);
        }
    });
    let game_timer = slint::Timer::default();
    let weak = w.as_weak();
    let game_editor = state.clone();
    let mode_live = live.clone();
    let mode_pending = menu_pending.clone();
    game_timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(850),
        move || {
            if let Some(w) = weak.upgrade() {
                if regular && !w.get_game_mode() && w.get_panel_app() == 0
                    && mode_pending.get().is_none() && w.get_running()
                    && let (Ok(mut ed), Ok(mut sync)) = (game_editor.try_borrow_mut(), mode_live.try_borrow_mut())
                {
                    if !catalog::shared::attached() { return; }
                    let game = desktop::game_panel::foreground_game().filter(|g| catalog::shared::matches_focus(Some(*g)));
                    if let Err(e) = catalog::shared::follow(&w, &mut ed, &mut sync, game) {
                        w.set_status(e.into());
                    }
                    return;
                }
                if !w.get_game_mode() || w.get_panel_app() != 0 || mode_pending.get().is_some()
                    || !desktop::game_panel::can_follow(&w) {
                    return;
                }
                if regular && let Some(game) = desktop::game_panel::foreground_game() {
                    if let Err(err) = desktop::game_panel::follow(&w, &game_editor, &mode_live, game) {
                        w.set_status(err.into());
                    }
                    return;
                }
                let id = catalog::selected_game().unwrap_or(0) as i32;
                let phys_changed = pads::detected_physical_mode(&w).is_some_and(|m| m != w.get_mode());
                // The old game may have exited while Studio or another app
                // held focus. Treat this fallback as a read on game changes.
                let next_game = (id > 0 && w.get_layout_game_id() != id).then(|| catalog::GameIdentity {
                    app: id as u32,
                    user: catalog::input_account(),
                });
                if let Ok(mut e) = game_editor.try_borrow_mut()
                    && (w.get_layout_game_id() != id || phys_changed
                        // The account / target can become available after a template was drawn.
                        || (id > 0 && e.path.is_none() && !e.sync_blocked && catalog::target(true).is_some()))
                    && let Ok(mut sync) = mode_live.try_borrow_mut()
                    && desktop::game_panel::can_replace(&w, &e, &sync)
                    && let Err(err) = load_mode_for(&w, &mut e, &mut sync, true, next_game)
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
    let weak = w.as_weak();
    let test_catalog = args.first().is_some_and(|arg| arg == "--smoke")
        .then(smoke::TestCatalog::new).transpose()?;
    let fixture_settings = test_catalog.as_ref().map(|fixture| fixture.0.join("Data"));
    w.on_refresh(move || {
        let Some(ui) = weak.upgrade() else { return };
        let (dest, mut list) = match &test_catalog {
            Some(fixture) => catalog::smoke_inventory(&fixture.0),
            None => catalog::inventory(),
        };
        let target = if test_catalog.is_some() {
            PRODUCT_NAME.to_owned()
        } else if ui.get_game_mode() {
            catalog::selected_game().unwrap_or(0).to_string()
        } else {
            shortcut::layout_folder()
        };
        desktop::library::prioritize(&mut list,&target);
        ui.set_status(format!("{} 份配置 · 点击打开", list.len()).into());
        desktop::library::publish(&ui,&update_folders,&other,dest,list);
    });
    let destinations = folders.clone();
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
            match Editor::browse(&p, ui.get_game_mode()) {
                Ok(other) => {
                    *ed = other;
                    ed.draw(&ui, 0);
                    if !ui.get_running() && ui.get_paused_device() < 0 {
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
    bind!(on_change_set, |ui, ed, i| {
        let Ok(index) = usize::try_from(i) else { return };
        if index >= ed.profile.sets.len() { return; }
        if ed.profile.layer.is_some() && index < ed.profile.sets.len().saturating_sub(1) {
            match Profile::parse(ed.profile.text.clone()) {
                Ok(base) => ed.profile = base,
                Err(reason) => {
                    ui.set_status(reason.into());
                    return;
                }
            }
        }
        ed.draw(&ui, index);
    });
    bind!(on_select_row, |ui, ed, i| {
        if let Some(row) = ed.profile.sets.get(ui.get_set_index() as usize)
            .and_then(|s| s.rows.get(i as usize))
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
        let (Some(&label), Some(set)) = (edit::LABELS.get(i as usize),
            ed.profile.sets.get(ui.get_set_index() as usize)) else { return };
        ui.set_trigger_index(i);
        let idx = set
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
        let mut draft = macros.borrow_mut();
        match draft.action(&ui, op, value, &ed.profile, &ed.delays.rules) {
            Ok(Some((next,mut rules))) => {
                let before=ed.version;
                let note = if ed.path.is_none() {
                    "宏已加入布局。按 Ctrl+S 另存副本。"
                } else if !ui.get_syncing() {
                    "宏已加入布局。按 Ctrl+S 应用到 Steam。"
                } else {
                    "宏已添加至当前布局"
                };
                ed.apply(&ui,ui.get_set_index() as usize,Ok(next),note);
                if ed.version!=before {
                    rules.retain_after_edit(ed.history.last().map_or("",|r|r.text.as_str()),&ed.profile.text);
                    ed.delays.rules=rules;
                    ed.persist_delays(&ui);
                } else {
                    ui.set_timeline(true);
                }
            }
            Ok(None) => {}
            Err(e) => ui.set_status(e.into()),
        }
        if !ui.get_timeline() { draft.close(&ui); }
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
                ed.edited_at = Some(std::time::SystemTime::now());
                ed.redo.clear();
                ed.remember_revision(old.text);
                ed.draw(&ui, set);
                let Some(binding) = ed.profile.sets.get(set).and_then(|s| s.rows.get(row as usize)) else {
                    ui.set_selected(-1);
                    ui.set_input_name("".into());
                    ui.set_trigger_index(-1);
                    return;
                };
                ui.set_input_name(binding.source.as_str().into());
                ui.set_trigger_index(
                    edit::LABELS
                        .iter()
                        .position(|t| *t == binding.trigger)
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
        match ed.restore_revision(false) {
            Ok(true) => {
                ed.persist_delays(&ui);
                ed.draw(&ui, ui.get_set_index() as usize);
                ui.set_status("已撤销上一步".into());
            }
            Ok(false) => {}
            Err(reason) => ui.set_status(reason.into()),
        }
    });
    bind!(on_save, |ui, ed| {
        match ed.export() {
            Ok(p) => {
                ui.set_dirty(false);
                ui.set_exported_copy(p.to_string_lossy().as_ref().into());
                ui.set_status(format!("副本已校验  ·  {}", p.display()).into())
            }
            Err(e) => ui.set_status(e.into()),
        }
    });
    if regular {
        // Show the active document immediately. The first menu or the
        // desktop timer will populate the browse list on the index worker.
        w.set_scan_requested(true);
    } else {
        let startup_status = w.get_status();
        w.invoke_refresh();
        w.set_status(startup_status);
    }
    if let Some(e) = retention_error { notify(&w, -1, format!("备份归档未完成 · {e}")); }
    let (desk, draw_timer) = desktop::wire(&w, state.clone(), timeline_ref, live, files.clone(), destinations.clone(), menu_pending);
    desk.borrow_mut().fixture_settings = fixture_settings;
    let weak = w.as_weak();
    let _ = meter_view.set(Rc::downgrade(&desk));
    let access = Rc::downgrade(&desk);
    let eng = engine.clone();
    w.on_toggle(move || {
        if let Some(w) = weak.upgrade() {
            let starting = !w.get_running() && !w.get_game_mode()
                && w.get_startup_check().is_empty() && engine::steam_session();
            if !w.get_running() && hid::winusb::input_stopped() { return; }
            // Menu actions already hold Desk and prepare access themselves.
            if starting && let Some(desk) = access.upgrade()
                && let Ok(mut d) = desk.try_borrow_mut() {
                d.prepare_access(&w);
            }
            if let Err(e) = eng.borrow_mut().toggle(&w) {
                if starting { w.set_paused(true); }
                w.set_status(e.into())
            }
        }
    });
    let weak = w.as_weak();
    let closing = Rc::downgrade(&desk);
    w.window().on_close_requested(move || {
        if weak
            .upgrade()
            .is_some_and(|w| w.get_dirty() || w.get_timeline())
        {
            use windows_sys::Win32::UI::WindowsAndMessaging::*;

            let question = i18n::wide("当前布局有未保存的更改。是否放弃更改并关闭？");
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
            if let Some(w) = weak.upgrade() { desk.leave_motion(&w); }
            if let Err(error) = desk.release_access() {
                drop(desk);
                if !desktop::ask(&format!("GIH 释放失败。{error}\n\n退出后授权将在续期停止后超时。是否退出？")) {
                    if let Some(w) = weak.upgrade() { w.invoke_operate("nav:1".into(),0); }
                    return slint::CloseRequestResponse::KeepWindowShown;
                }
            }
        }
        if let Err(error) = crate::hid::kbm_guard::stop()
            && !desktop::ask(&format!("{error}\n仍要退出吗？退出后可能需要在 HidHide 中手动恢复。"))
        {
            return slint::CloseRequestResponse::KeepWindowShown;
        }
        slint::CloseRequestResponse::HideWindow
    });
    if args.first().is_some_and(|a| a == "--smoke") {
        // A UI test may advance Slint timers to verify real pointer dwell.
        // Keep the sampling, hardware access, output and sync callbacks stopped.
        // The smoke harness paints frames explicitly.
        draw_timer.stop();
        timer.stop();
        game_timer.stop();
        file_timer.stop();
        let result = smoke::run(w, &args, desk, state, files, destinations);
        i18n::finish_audit();
        return result;
    }
    // Only normal interactive starts may resume a requested Steam console setting.
    // QA, registration and command-line probes must leave the client untouched.
    if boot || args.first().is_some_and(|s| !s.to_string_lossy().starts_with("--")) {
        desk.borrow_mut().polling.init(&preferences);
    }
    if let Some(e) = gyro_error {
        notify(&w, -1, format!("本次启动已暂停 MS 进阶曲线 · {e}"));
    }
    if boot {
        let _ = std::thread::Builder::new().name("library-art".into()).spawn(|| {
            if let Err(e)=shortcut::art::install(){ eprintln!("Steam 图片补全失败：{e}"); }
        });
    }
    w.set_panel_scope(i32::from(preferences["GamePanelScope"].as_u64() == Some(1)));
    desk.borrow_mut().background_scan = regular;
    desk.borrow_mut().bindings = preferences["GamePanelBindings"].clone();
    desk.borrow_mut().custom_games = desktop::game_panel::custom_paths(&preferences["GamePanelGames"]);
    desktop::game_panel::load_shortcut(preferences["GamePanelShortcut"].as_u64());
    w.set_panel_enabled(preferences["GamePanel"].as_bool().unwrap_or(true));
    if regular { desktop::game_panel::start_brake(&w, preferences["MappingStopShortcut"].as_u64()); }
    let _game_panel = regular.then(|| desktop::game_panel::wire(&w, &desk, &state));
    let _isolation = boot.then(|| isolation::Session::start(&w));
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
    let watchdog = regular.then(ui_watch::start);
    let result = w.run();
    drop(watchdog);
    catalog::shared::detach();
    if let Ok(mut desk) = desk.try_borrow_mut() { desk.leave_motion(&w); }
    // Also cover non-window exits, including event-loop failures.
    if let Err(error) = hid::kbm_guard::stop() {
        eprintln!("{error}");
    }
    // Disconnect the owned output after hiding the window. No process-name
    // termination and no synchronous wait inside the UI close callback.
    hid::switcher::finish_shutdown();
    result?;
    Ok(())
}

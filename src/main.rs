#![windows_subsystem = "windows"]
mod advanced;
mod catalog;
mod desktop;
mod diagnostic;
mod edit;
mod engine;
mod hid;
mod pads;
mod picker;
mod profile;
mod sets;
mod shortcut;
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
const PRODUCT_NAME: &str = "Steam Input Studio Rust";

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
fn recent() -> Option<PathBuf> {
    catalog::preferred(false)
}
fn choices(category: i32) -> Vec<(String, String)> {
    desktop::choices(category)
}
fn version() -> u64 {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}
struct Editor {
    version: u64,
    redo: Vec<String>,
    profile: Profile,
    file: String,
    history: Vec<String>,
    saved: String,
    base: String,
    path: Option<PathBuf>,
    backed: bool,
}
impl Editor {
    fn load(p: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(p).map_err(|e| e.to_string())?;
        let profile = Profile::parse(text.clone())?;
        Ok(Self {
            profile,
            file: p.file_name().unwrap_or_default().to_string_lossy().into(),
            history: vec![],
            version: version(),
            redo: vec![],
            base: text.clone(),
            path: Some(p.to_owned()),
            backed: false,
            saved: text,
        })
    }
    fn draw(&self, w: &Studio, set: usize) {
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
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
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
    w.window().set_size(slint::LogicalSize::new(1400., 880.));
    let initial = args
        .first()
        .filter(|a| !a.to_string_lossy().starts_with("--") || *a == "--smoke")
        .map(PathBuf::from)
        .or_else(recent);
    let first = initial.as_deref().map(Editor::load);
    let mut editor = match first {
        Some(Ok(e)) => {
            w.set_status("已打开本地布局。更改暂未保存，另存副本不会修改原文件。".into());
            e
        }
        _ => {
            let text = include_str!("../examples/demo.vdf").to_string();
            w.set_status("当前为示例布局。请选择「打开本地布局文件」载入 Steam 手柄布局。".into());
            Editor {
                profile: Profile::parse(text.clone())?,
                file: "示例 · PS4".into(),
                history: vec![],
                version: version(),
                redo: vec![],
                base: text.clone(),
                path: None,
                backed: false,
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
                    p.poll(&w)
                }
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
    let eng = engine.clone();
    w.on_change_mode(move |i| {
        if let Some(w) = weak.upgrade() {
            if let Err(e) = eng.borrow_mut().mode(&w, i) {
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
    let sync_handle = live.clone();
    if args.is_empty() || args.iter().any(|a| a == "--studio-relay") {
        live.borrow_mut().follow()
    }
    let file_timer = slint::Timer::default();
    let weak = w.as_weak();
    let session = state.clone();
    file_timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(700),
        move || {
            let Some(w) = weak.upgrade() else { return };
            if w.get_timeline() || w.get_modal() {
                return;
            }
            let Ok(mut ed) = session.try_borrow_mut() else {
                return;
            };
            sync_handle.borrow_mut().tick(&w, &mut ed);
            if !w.get_syncing() && ed.base != ed.profile.text {
                return;
            }
            match ed.sync(w.get_syncing(), &desktop::backup_dir().join("session")) {
                Ok(sync::Change::No) => {}
                Ok(sync::Change::Read) => {
                    ed.draw(&w, w.get_set_index() as usize);
                    w.set_status("已加载其他应用对布局的更改".into())
                }
                Ok(sync::Change::Written) => {
                    w.set_dirty(false);
                    w.set_status("布局已保存，正在等待 Steam 确认".into());
                    if let Some(p) = &ed.path {
                        sync_handle.borrow_mut().send(&w, p, ed.version);
                    }
                }
                Err(e) => {
                    w.set_syncing(false);
                    w.set_status(e.into())
                }
            }
        },
    );
    bind!(on_sync_toggle, |ui, ed| {
        if ui.get_syncing() {
            ui.set_syncing(false);
            ui.set_status("实时同步已关闭，后续更改需手动保存".into());
            return;
        }
        let Some(path) = ed.path.as_ref() else {
            ui.set_status("示例布局无法同步，请先打开布局文件".into());
            return;
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let msg: Vec<_> = format!(
            "是否开启实时同步？当前及后续更改将自动保存至 {}。首次保存前将备份原文件。\0",
            path.display()
        )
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
            ui.set_syncing(true);

            ui.set_status("实时同步已开启".into())
        }
    });
    let game_timer = slint::Timer::default();
    let weak = w.as_weak();
    let mut last = None;
    let game_editor = state.clone();
    let mode_live = live.clone();
    game_timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(850),
        move || {
            if let Some(w) = weak.upgrade() {
                let game = catalog::active();
                if w.get_game_mode() && (w.get_timeline() || w.get_modal() || w.get_dirty()) {
                    return;
                }
                if last != Some(game) {
                    last = Some(game);
                    if w.get_game_mode() && !w.get_timeline() && !w.get_modal() {
                        w.invoke_refresh();
                        if !w.get_dirty() {
                            if let Ok(mut e) = game_editor.try_borrow_mut() {
                                if let Ok(next) = catalog::preferred(true)
                                    .as_deref()
                                    .map(Editor::load)
                                    .unwrap_or_else(|| catalog::template(w.get_mode()))
                                {
                                    *e = next;
                                    w.set_syncing(false);
                                    e.draw(&w, 0);
                                    mode_live.borrow_mut().follow();
                                }
                            }
                        } else {
                            w.set_status("当前游戏已切换，尚未保存的更改已保留".into())
                        }
                    }
                    w.set_game(if game == 0 {
                        slint::SharedString::default()
                    } else {
                        catalog::title(&game.to_string()).into()
                    });
                }
            }
        },
    );
    let files = Rc::new(RefCell::new(Vec::new()));
    let other = files.clone();
    let folders = Rc::new(RefCell::new(Vec::new()));
    let update_folders = folders.clone();
    let docs = files.clone();
    bind!(on_refresh, |ui, _ed| {
        let dest = catalog::destinations();
        ui.set_copy_index(-1);
        ui.set_folders(ModelRc::from(
            dest.iter()
                .map(|(n, _)| SharedString::from(n))
                .collect::<Vec<_>>()
                .as_slice(),
        ));
        *update_folders.borrow_mut() = dest;
        let mut list = catalog::scan();
        let target = if ui.get_game_mode() {
            catalog::active().to_string()
        } else {
            "steaminput studio".to_string()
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
    bind!(on_duplicate, |ui, _ed, i, j| {
        let result = match (
            docs.borrow().get(i as usize),
            folders.borrow().get(j as usize),
        ) {
            (Some((_, src)), Some((_, dst))) => catalog::duplicate(src, dst),
            _ => Err("请先复制布局，再选择目标游戏".into()),
        };
        if result.is_ok() {
            let weak = ui.as_weak();
            let msg = result.unwrap();
            slint::Timer::single_shot(std::time::Duration::from_millis(1), move || {
                if let Some(w) = weak.upgrade() {
                    w.invoke_refresh();
                    w.set_status(msg.into())
                }
            });
        } else {
            ui.set_status(result.unwrap_err().into())
        }
    });
    let pick_sync = live.clone();
    bind!(on_pick, |ui, ed, i| {
        if ed.saved != ed.profile.text {
            ui.set_status("请先另存副本或撤销当前更改".into());
            return;
        }
        if let Some((_, p)) = files.borrow().get(i as usize) {
            match Editor::load(p) {
                Ok(next) => {
                    ui.set_syncing(false);
                    *ed = next;
                    ed.draw(&ui, 0);
                    ui.set_page(0);
                    if !ui.get_running() {
                        ui.set_mode(match ui.get_pad().as_str() {
                            "ps" => 1,
                            "ns" => 2,
                            _ => 0,
                        });
                    }
                    ui.set_status("已读取配置文件".into());
                    if p.parent().and_then(Path::file_name).is_some_and(|name| {
                        if ui.get_game_mode() {
                            name == std::ffi::OsStr::new(&catalog::active().to_string())
                        } else {
                            name.eq_ignore_ascii_case("steaminput studio")
                        }
                    }) {
                        pick_sync.borrow_mut().send(&ui, p, ed.version)
                    }
                }
                Err(e) => ui.set_status(e.into()),
            }
        }
    });
    bind!(on_manage, |ui, _ed, i| {
        let result = (|| -> Result<String, String> {
            let mut cmd = match i {
                1 => std::process::Command::new(
                    PathBuf::from(std::env::var_os("ProgramFiles").ok_or("找不到安装目录")?)
                        .join(r"Nefarius Software Solutions\HidHide\x64\HidHideClient.exe"),
                ),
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
                6 | 7 => {
                    return desktop::launch(&engine::verified(if i == 6 {
                        "Drivers/USBip-0.9.8.1-x64.exe"
                    } else {
                        "Drivers/HidHide_1.5.230_x64.exe"
                    })?)
                    .map(|_| "安装程序已打开".into());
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
                    ui.set_syncing(false);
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
    let weak = w.as_weak();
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
        slint::CloseRequestResponse::HideWindow
    });
    let startup_status = w.get_status();
    w.invoke_refresh();
    w.set_status(startup_status);
    let (desk, _draw) = desktop::wire(&w, state.clone(), timeline_ref, live);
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
        w.invoke_change_mode(2);
        w.invoke_change_mode(0);
        w.invoke_change_mode(1);
        w.invoke_change_set(1);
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
            act("view:1");
            for (idx, name) in [
                "all",
                "buttons",
                "dpad",
                "triggers",
                "joysticks",
                "trackpad_gyro",
                "virtual_menus",
                "actionsets",
            ]
            .iter()
            .enumerate()
            {
                act(&format!("section:{idx}"));
                show(&format!("editor-{name}"))?;
            }
            act("section:1");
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
            for i in stick::FIRST..stick::COUNT {
                use slint::Model;
                act("view:1");
                act("section:4");
                redraw();
                let t = w
                    .get_tiles()
                    .iter()
                    .find(|t| {
                        t.pad == i as i32
                            && t.action == format!("source:{}", pads::NAMES[i]).as_str()
                    })
                    .unwrap();
                click((t.x + t.w / 2) as f32, (t.y + t.h / 2) as f32);
                assert_eq!(w.get_input_name().as_str(), pads::NAMES[i]);
                assert_eq!(state.borrow().profile.text, snapshot);
            }
            stick_log.push_str("Advanced editor direction clicks=8 PASS\n");
            act("view:1");
            act("section:4");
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
            act("section:1");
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
            for (j, name) in ["hidhide", "backup", "settings", "setup"]
                .iter()
                .enumerate()
            {
                act(&format!("nav:{}", j + 1));
                show(name)?
            }
            act("nav:0");
            act("view:0");
            diagnostic::verify_sticks(&w, redraw, &mut stick_log)?;
            assert_eq!(state.borrow().profile.text, snapshot);
            for i in stick::FIRST..stick::COUNT {
                act(&format!("pad:{i}"));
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
                act(&format!("pad:{i}"));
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
            act("gmode:3");
            assert_eq!(w.get_gyro(), 3);
            assert_eq!(w.get_input_name().as_str(), "陀螺仪");
            shot("quick-gyro-test.png")?;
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
            ("view:1", "advanced"),
            ("gyro", "gyro"),
            ("section:6", "menus"),
            ("section:7", "actionsets"),
            ("nav:1", "shield"),
            ("nav:2", "backup"),
            ("nav:3", "settings"),
            ("nav:4", "install"),
            ("nav:0", "main"),
            ("view:0", "quick"),
            ("picker", "picker"),
        ] {
            w.invoke_operate(id.into(), 0);
            shot(&format!("{name}-test.png"))?;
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
        diagnostic::verify_sticks(&w, redraw, &mut stick_log)?;
        fs::write(root().join("stick-check.txt"), stick_log)?;
        w.invoke_operate("cursor".into(), 0);
        shot("minimum-dialog-test.png")?;
        w.hide()?;
        return Ok(());
    }
    if args.iter().any(|a| a == "--studio-relay") {
        w.invoke_toggle();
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

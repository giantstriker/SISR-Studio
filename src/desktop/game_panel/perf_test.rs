// Test-only. Use an isolated Win32 desktop, real Winit software paints and a
// synthetic catalog. No live shortcut, HID, engine, network or Steam writes.
// Run via tools/qa/panel-perf.py. This measures submission, not scan-out.
use super::*;
use crate::{
    catalog,
    desktop::{
        Desk,
        game_panel::{Session, repaint},
    },
};
use slint::{Model, ModelRc, SharedString};
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

#[repr(C)]
#[derive(Default)]
struct Counters {
    size: u32,
    faults: u32,
    peak: usize,
    ws: usize,
    paged_peak: usize,
    paged: usize,
    nonpaged_peak: usize,
    nonpaged: usize,
    page_file: usize,
    page_file_peak: usize,
    private: usize,
}
#[link(name = "psapi")]
unsafe extern "system" {
    fn GetProcessMemoryInfo(
        process: *mut std::ffi::c_void,
        counters: *mut Counters,
        size: u32,
    ) -> i32;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn GetGuiResources(process: *mut std::ffi::c_void, flags: u32) -> u32;
}
fn metrics() -> (usize, usize, u32, u32) {
    let mut c = Counters {
        size: std::mem::size_of::<Counters>() as u32,
        ..Default::default()
    };
    unsafe {
        let p = GetCurrentProcess();
        assert_ne!(GetProcessMemoryInfo(p, &mut c, c.size), 0);
        (
            c.ws,
            c.private,
            GetGuiResources(p, 0),
            GetGuiResources(p, 1),
        )
    }
}

#[derive(Clone, Copy)]
struct Paint {
    at: Instant,
    // Read the native rectangle in the paint callback itself. A later
    // tracking tick can silently correct an incorrectly sized first frame.
    client: Option<(i32, i32)>,
}

thread_local! {
    static EXPECT_OPEN:Cell<Option<bool>>=const{ Cell::new(None) };
    static PAINT:Cell<Option<Paint>>=const{ Cell::new(None) };
    static WAITING:Cell<bool>=const{ Cell::new(false) };
}
unsafe extern "system" fn observer(
    h: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    let waiting = msg == WM_PAINT
        && WAITING.get()
        && EXPECT_OPEN.get().is_none_or(|open| {
            OPEN.get() == open && (!open || FIRST_FRAME.get().is_none_or(|f| f.ready))
        });
    let out = unsafe { DefSubclassProc(h, msg, w, l) };
    if waiting && WAITING.replace(false) {
        let at = Instant::now();
        let mut rect = RECT::default();
        let client =
            (unsafe { GetClientRect(h, &mut rect) } != 0).then_some((rect.right, rect.bottom));
        PAINT.set(Some(Paint { at, client }));
    }
    out
}

#[test]
#[ignore = "opt-in performance trial on a private desktop"]
fn panel_submission() {
    use std::io::Write;
    let rounds = std::env::var("SISR_PERF_N")
        .unwrap()
        .parse::<usize>()
        .unwrap()
        .clamp(2, 5000);
    let files = std::env::var("SISR_PERF_FILES")
        .unwrap()
        .parse::<usize>()
        .unwrap()
        .clamp(1, 10000);
    let frames = std::env::var("SISR_PERF_FRAMES")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0)
        .min(5000);
    let dimension = |key, default| {
        std::env::var(key)
            .map(|v| v.parse::<i32>().unwrap())
            .unwrap_or(default)
    };
    let width = dimension("SISR_PERF_WIDTH", 1920);
    let height = dimension("SISR_PERF_HEIGHT", 1080);
    assert!((480..=7680).contains(&width) && (320..=4320).contains(&height));
    let top = std::env::temp_dir().join(format!(
        "sisr-perf-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&top).unwrap();
    let desk: Vec<_> = format!("SISR-Perf-{}\0", std::process::id())
        .encode_utf16()
        .collect();
    unsafe {
        let d = CreateDesktopW(desk.as_ptr(), null(), null_mut(), 0, 0x01ff, null_mut());
        assert!(!d.is_null());
        assert_ne!(SetThreadDesktop(d), 0);
    }
    let mut log = std::io::BufWriter::new(
        std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(std::env::var_os("SISR_PERF_CSV").unwrap())
            .unwrap(),
    );
    writeln!(
        log,
        "round,op,prepare_us,submit_us,ws,private,gdi,user,tiles,width,height,interval_us,native_width,native_height,scale"
    )
    .unwrap();
    let _slot = reserve_test_key();
    catalog::GAME_FIXTURE.replace(Some((top.clone(), 42, vec![480])));
    let folder = catalog::target(false).unwrap();
    assert!(folder.starts_with(&top));
    std::fs::create_dir_all(&folder).unwrap();
    let home = folder.join("home.vdf");
    std::fs::write(&home, include_str!("../../../templates/gamepad.vdf")).unwrap();
    let disk = std::env::var("SISR_PERF_DISK").is_ok_and(|s| s == "1");
    if disk {
        let source = include_str!("../../../templates/gamepad.vdf");
        for i in 0..files {
            // Make each file distinct, so identical-text memoization cannot
            // turn this into a test of a single repeated parse.
            std::fs::write(
                folder.join(format!("Demo_{i}.vdf")),
                format!("{source}\n// layout {i}\n"),
            )
            .unwrap();
        }
    }
    let state = Rc::new(RefCell::new(catalog::mapped(&home).unwrap()));
    let u = Studio::new().unwrap();
    let theme = std::env::var("SISR_PERF_THEME").unwrap_or_else(|_| "steam".to_owned());
    crate::desktop::theme::init(&u, &serde_json::json!({"UiTheme": theme}), false);
    assert_eq!(["steam", "mist", "eclipse"][u.get_theme_index() as usize], theme);
    println!("SISR_PANEL_THEME {theme}");
    let mut d = Desk::default();
    if let Some(steam) = std::env::var_os("SISR_PERF_ART").map(std::path::PathBuf::from) {
        d.art = ["x360", "ps4", "switch_pro", "gordon"].map(|name| {
            if name == "gordon" {
                return slint::Image::load_from_path(&steam.join("cropped_controller_config_controller.png")).unwrap_or_default();
            }
            slint::Image::load_from_path(
                &steam.join(format!("controller_config_controller_{name}.png")),
            )
            .unwrap_or_default()
        });
    }
    let queued = std::env::var("SISR_PERF_QUEUE").is_ok_and(|s| s == "1");
    let maximized = std::env::var("SISR_PERF_MAXIMIZED").is_ok_and(|s| s == "1");
    let exe = if queued {
        crate::desktop::game_panel::normalized(&std::env::current_exe().unwrap().to_string_lossy())
    } else {
        String::from(r"c:\qa\demo.exe")
    };
    d.custom_games = vec![exe.clone()];
    d.bindings = serde_json::json!({exe.clone():[folder.join("Demo_0.vdf")]});
    let entries: Vec<_> = (0..files)
        .map(|i| {
            let name = format!("Demo_{i}.vdf");
            (format!("SISR Studio   /   {name}"), folder.join(&name))
        })
        .collect();
    u.set_catalog(ModelRc::from(
        entries
            .iter()
            .map(|(s, _)| SharedString::from(s))
            .collect::<Vec<_>>()
            .as_slice(),
    ));
    *d.files.borrow_mut() = entries;
    if disk {
        u.set_catalog(ModelRc::default());
        d.files.borrow_mut().clear();
        d.background_scan = true;
    }
    u.set_mode(1);
    u.set_target_mode(-1);
    u.set_game_mode(false);
    u.set_page(0);
    u.set_panel_enabled(true);
    state.borrow().draw(&u, 0);
    repaint(&u, &mut d, &state);
    let weak = u.as_weak();
    let desk = Rc::new(RefCell::new(d));
    u.set_panel_scope(1);
    let _service = queued.then(|| crate::desktop::game_panel::wire(&u, &desk, &state));
    let mut host = null_mut::<std::ffi::c_void>();
    let mut original_bounds = None;
    let mut key = None;
    let mut game = null_mut();
    let mut current = None;
    let mut start = Instant::now();
    let mut prep = 0;
    let mut step = 0;
    let mut frame = 0;
    let mut anchor = Instant::now();
    let mut previous = None;
    let mut round = 0;
    let mut waiting = false;
    let mut scan_started = None::<Instant>;
    let home_parent = folder.clone();
    let mut scan_poll = Instant::now();
    let scanned = Rc::new(Cell::new(false));
    let scan_done = scanned.clone();
    let mut operation = "";
    let mut pause = Instant::now();
    let completed = Rc::new(Cell::new(false));
    let done = completed.clone();
    let timer = slint::Timer::default();
    let error = Rc::new(RefCell::new(None));
    let failure = error.clone();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(2),
        move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let u = weak.upgrade().unwrap();
                let mut d = desk.borrow_mut();
                if host.is_null() {
                    let handle = u.window().window_handle();
                    let Some(RawWindowHandle::Win32(raw)) =
                        handle.window_handle().ok().map(|h| h.as_raw())
                    else {
                        assert!(start.elapsed() < Duration::from_secs(5), "no Slint window");
                        return;
                    };
                    host = raw.hwnd.get() as HWND;
                    if !queued {
                        let mut k = Shortcut::new(&u).unwrap();
                        assert!(k.enable(true));
                        key = Some(k);
                    }
                    if maximized {
                        unsafe { ShowWindow(host, SW_SHOWMAXIMIZED); }
                        assert_ne!(unsafe { IsZoomed(host) }, 0);
                    }
                    game = fake();
                    if queued {
                        TEST_GAME.set(game);
                    }
                    unsafe {
                        assert_ne!(SetWindowSubclass(host, Some(observer), 957, 0), 0);
                        SetWindowLongW(game, GWL_STYLE, (WS_POPUP | WS_VISIBLE) as i32);
                        assert_ne!(
                            SetWindowPos(
                                game,
                                HWND_TOP,
                                0,
                                0,
                                width,
                                height,
                                SWP_FRAMECHANGED | SWP_SHOWWINDOW
                            ),
                            0
                        );
                        activate(game);
                    }
                    pause = Instant::now() + Duration::from_millis(if queued { 425 } else { 200 });
                    return;
                }
                if Instant::now() < pause {
                    return;
                }
                let desktop_bounds = original_bounds.get_or_insert_with(|| bounds(host));
                if let Some(begin) = scan_started
                    && Instant::now() >= scan_poll
                {
                    let before = Instant::now();
                    d.poll_files(&u);
                    let published = before.elapsed();
                    scan_poll = Instant::now() + Duration::from_millis(90);
                    assert!(
                        begin.elapsed() < Duration::from_secs(45),
                        "inventory timeout"
                    );
                    if !d.files.borrow().is_empty() {
                        let entries = d.files.borrow();
                        assert_eq!(entries.len(), files + 1);
                        assert!(
                            entries
                                .iter()
                                .all(|(_, p)| p.parent() == Some(home_parent.as_path()))
                        );
                        println!(
                            "SISR_DISK {} {} {}",
                            entries.len(),
                            begin.elapsed().as_micros(),
                            published.as_micros()
                        );
                        drop(entries);
                        d.background_scan = false;
                        scan_started = None;
                        scan_done.set(true);
                    }
                }
                if waiting {
                    let Some(Paint { at: end, client }) = PAINT.take() else {
                        assert!(
                            start.elapsed() < Duration::from_secs(3),
                            "no paint after {operation}"
                        );
                        return;
                    };
                    let (native_w, native_h) = client.expect("cannot measure painted window");
                    let scale = u.window().scale_factor();
                    if operation == "close" {
                        assert_eq!(unsafe { IsZoomed(host) } != 0, maximized);
                        assert_eq!(bounds(host), *desktop_bounds, "desktop bounds after round {round}");
                    } else {
                        assert_eq!(
                            (native_w, native_h), (width, height),
                            "wrong client size on {operation} in round {round}"
                        );
                        let (_, expected) = Area { x: 0, y: 0, w: width, h: height }
                            .panel(unsafe { GetDpiForWindow(game) }.max(96) as f32 / 96.);
                        assert!((scale - expected).abs() < 0.0001, "wrong scale on {operation}");
                        assert!((u.get_frame_w() as f32 - width as f32 / scale).abs() <= 1.);
                        assert!((u.get_frame_h() as f32 - height as f32 / scale).abs() <= 1.);
                    }
                    if queued {
                        assert!(!u.get_panel_conflict());
                        assert_eq!(u.get_panel_app(), if operation == "close" { 0 } else { -1 });
                        if operation == "open" {
                            assert_eq!(d.overlay_exe, exe);
                        }
                        if operation == "close" {
                            assert_eq!(foreground(), game);
                        }
                    }
                    let interval = if operation == "frame" {
                        previous
                            .replace(end)
                            .map_or(0, |t| end.duration_since(t).as_micros())
                    } else {
                        0
                    };
                    let (ws, pv, gdi, user) = metrics();
                    writeln!(
                        log,
                        "{round},{operation},{prep},{},{ws},{pv},{gdi},{user},{},{},{},{interval},{native_w},{native_h},{scale}",
                        end.duration_since(start).as_micros(),
                        u.get_tiles().row_count(),
                        u.get_frame_w(),
                        u.get_frame_h()
                    )
                    .unwrap();
                    if round % 10 == 0 && operation != "frame" {
                        log.flush().unwrap()
                    }
                    waiting = false;
                    if operation == "frame" {
                        frame += 1;
                    } else {
                        step += 1;
                    }
                    if step == 6 {
                        step = 0;
                        round += 1;
                    }
                }
                if round == rounds {
                    if scan_started.is_some() {
                        return;
                    }
                    log.flush().unwrap();
                    unsafe {
                        RemoveWindowSubclass(host, Some(observer), 957);
                        TEST_GAME.set(null_mut());
                        DestroyWindow(game);
                    }
                    done.set(true);
                    slint::quit_event_loop().unwrap();
                    return;
                }
                let animating = round == 0 && step == 1 && frame < frames;
                if animating {
                    if frame == 0 {
                        anchor = Instant::now();
                    }
                    if Instant::now() < anchor + Duration::from_secs_f64(frame as f64 / 60.) {
                        return;
                    }
                }
                start = Instant::now();
                operation = match step {
                    1 if animating => {
                        let t = frame as f32 * 0.12;
                        u.set_left_x(t.cos());
                        u.set_left_y(t.sin());
                        u.set_right_x(-t.sin());
                        u.set_right_y(-t.cos());
                        if frame % 8 == 0 {
                            let mut pressed = [false; crate::stick::COUNT];
                            pressed[(frame / 8) % 4] = true;
                            crate::ui::update_rows(u.get_pressed(), &pressed, |rows| {
                                u.set_pressed(rows)
                            });
                        }
                        "frame"
                    }
                    0 | 5 if queued => {
                        let msg = ((shortcut_key() << 16) | modifiers()) as isize;
                        let open = step == 0;
                        assert_eq!(foreground(), if open { game } else { host });
                        unsafe {
                            SendMessageW(host, WM_HOTKEY, ID as usize, msg);
                        }
                        if open { "open" } else { "close" }
                    }
                    0 => {
                        let k = key.as_ref().unwrap();
                        let target = Target {
                            window: game,
                            pid: std::process::id(),
                        };
                        assert_eq!(foreground(), game);
                        let msg = ((shortcut_key() << 16) | MODS) as isize;
                        unsafe {
                            SendMessageW(k.host, WM_HOTKEY, ID as usize, msg);
                        }
                        assert!(k.pressed());
                        current = Some(Session::open(&u, &mut d, &state, k, target, None).unwrap());
                        assert_eq!(u.get_panel_app(), -1);
                        d.overlay_exe = exe.clone();
                        d.group_exe = exe.clone();
                        "open"
                    }
                    1 | 3 | 4 => {
                        let action = match step {
                            1 => "sets",
                            3 => "files",
                            _ => "dismiss",
                        };
                        if disk && step == 3 && round == 0 {
                            scan_started = Some(start);
                            scan_poll = start + Duration::from_millis(90);
                        }
                        d.action(&u, &state, action, 0).unwrap();
                        d.paint(&u, &state.borrow().profile);
                        if step == 4 {
                            assert!(d.popup.is_empty());
                        } else {
                            assert_eq!(d.popup, action);
                        }
                        action
                    }
                    2 => {
                        d.action(&u, &state, "dismiss", 0).unwrap();
                        d.paint(&u, &state.borrow().profile);
                        assert!(d.popup.is_empty());
                        "unmenu"
                    }
                    5 => {
                        current.take().unwrap().close(&u, &mut d, &state, true);
                        assert_eq!(u.get_panel_app(), 0);
                        "close"
                    }
                    _ => unreachable!(),
                };
                prep = start.elapsed().as_micros();
                let key_op = queued && matches!(step, 0 | 5);
                EXPECT_OPEN.set(key_op.then_some(step == 0));
                WAITING.set(true);
                waiting = true;
                if !key_op {
                    u.window().request_redraw();
                }
            }));
            if let Err(e) = result {
                *failure.borrow_mut() = Some(e);
                let _ = slint::quit_event_loop();
            }
        },
    );
    u.run().unwrap();
    timer.stop();
    drop(timer);
    if let Some(e) = error.borrow_mut().take() {
        std::panic::resume_unwind(e)
    }
    assert!(completed.get());
    assert!(!disk || scanned.get());
    catalog::GAME_FIXTURE.replace(None);
    if disk {
        for i in 0..files {
            std::fs::remove_file(folder.join(format!("Demo_{i}.vdf"))).unwrap();
        }
    }
    std::fs::remove_file(home).unwrap();
    let mut dir = Some(folder.as_path());
    while let Some(path) = dir.filter(|p| p.starts_with(&top)) {
        std::fs::remove_dir(path).unwrap();
        dir = path.parent();
    }
}

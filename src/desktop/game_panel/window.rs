//! A temporary placement of Studio's own window. All window changes, input
//! registration and cleanup run on its GUI thread. The game's HWND is read
//! only, except for returning foreground focus on an explicit dismissal.
use crate::Studio;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::{ComponentHandle, platform::WindowEvent};
use std::{cell::Cell, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute},
    Graphics::Gdi::ClientToScreen,
    UI::{
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::{
            MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
        },
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

const ID: i32 = 0x5354;
const MODS: u32 = MOD_CONTROL | MOD_ALT;
const DEFAULT: u32 = (77 << 16) | MODS;

thread_local! {
    static BINDING: Cell<u32> = const { Cell::new(DEFAULT) };
}

const STOP_ID: i32 = ID + 2;
const STOP_KEY: u32 = 0x79; // F10
thread_local! {
    static BRAKE: std::cell::RefCell<Option<Brake>> = const { std::cell::RefCell::new(None) };
}
pub(in crate::desktop) fn emergency_key() -> u32 { BRAKE.with_borrow(|v| v.as_ref().map_or(0, |b| b.code)) }
pub(super) fn requested() -> bool { BRAKE.with_borrow(|v| v.as_ref().is_some_and(Brake::requested)) }

pub(crate) fn start_brake(u: &Studio, pref: Option<u64>) {
    let code = pref.and_then(|n| u32::try_from(n).ok()).filter(|&n| valid_stop(n));
    BRAKE.replace(code.and_then(|n| Brake::start(u,Some(n))).or_else(|| Brake::start(u,None)));
}

pub(in crate::desktop) fn assign_stop(u: &Studio, text: &str, mods: i32) -> Result<(),String> {
    let code = parse_key(Some((text,mods)))?;
    if !valid_stop(code) || code == BINDING.get() { return Err("请换一个不与浮窗或编辑快捷键冲突的组合".into()); }
    if code == emergency_key() { return Ok(()); }
    let next = Brake::start(u,Some(code)).ok_or("快捷键被占用，请重新设置")?;
    super::super::update_setting(&super::super::root().join("Data"), "MappingStopShortcut", code.into())?;
    BRAKE.replace(Some(next));
    Ok(())
}

fn valid_stop(code: u32) -> bool {
    let key = code >> 16;
    let mods = code & 0xffff;
    valid(code) && !(mods == MOD_CONTROL && matches!(key, 65|67|86|88|89|90|83))
        && !(mods == MOD_ALT && key == 115)
}

#[test]
fn emergency_custom_shortcuts() {
    assert!(valid_stop(parse_key(Some(("K",3))).unwrap()));
    assert!(!valid_stop(parse_key(Some(("s",2))).unwrap()));
    assert!(!valid_stop(65 << 16));
    assert!(stop_message(75 << 16 | 3, STOP_ID as usize, (75 << 16) | 3));
}


fn stop_message(key: u32, w: usize, l: isize) -> bool {
    w == STOP_ID as usize && (l as u32 >> 16) == key >> 16
        && l as u32 & 0xffff & !MOD_NOREPEAT == key & 7
}

fn claim_stop(overlay: u32, mut register: impl FnMut(u32) -> bool) -> u32 {
    [STOP_KEY, 0x78, 0x76, 0x7a].into_iter()
        .find(|&key| (key << 16 | MODS) != overlay && register(key)).unwrap_or(0)
}

#[test]
fn emergency_fallback_skips_busy_keys_and_overlay() {
    let key = claim_stop(0x78 << 16 | MODS, |k| k != STOP_KEY);
    assert_eq!(key, 0x76);
    assert_eq!(claim_stop(DEFAULT, |_| false), 0);
    let msg = ((key << 16) | MODS) as isize;
    assert!(stop_message(key << 16 | MODS, STOP_ID as usize, msg));
    assert!(!stop_message(key << 16 | MODS, ID as usize, msg));
    assert!(!stop_message(key << 16 | MODS, STOP_ID as usize, msg ^ MOD_CONTROL as isize));
    assert!(!stop_message(key << 16 | MODS, STOP_ID as usize, DEFAULT as isize));
}

// The emergency key has its own blocking message queue, independent of the overlay HWND.
pub(super) struct Brake {
    code: u32,
    tid: u32,
    pending: std::sync::Arc<std::sync::atomic::AtomicBool>,
    worker: std::thread::JoinHandle<()>,
}

impl Brake {
    pub(super) fn start(u: &Studio, custom: Option<u32>) -> Option<Self> {
        let (tx, rx) = std::sync::mpsc::channel();
        let pending = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = pending.clone();
        let ui = u.as_weak();
        let overlay = BINDING.get();
        let worker = std::thread::Builder::new().name("mapping-stop".into()).spawn(move || unsafe {
            let mut msg: MSG = std::mem::zeroed();
            PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
            let tid = windows_sys::Win32::System::Threading::GetCurrentThreadId();
            let key = if let Some(code) = custom {
                if code != overlay && RegisterHotKey(null_mut(), STOP_ID, (code & 7) | MOD_NOREPEAT, code >> 16) != 0 { code } else { 0 }
            } else {
                match claim_stop(overlay, |k| RegisterHotKey(null_mut(), STOP_ID, MODS | MOD_NOREPEAT, k) != 0) {
                    0 => 0, k => k << 16 | MODS,
                }
            };
            if tx.send((tid,key)).is_ok() && key != 0 {
                while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                    if msg.message == WM_HOTKEY && stop_message(key, msg.wParam, msg.lParam) {
                        flag.store(true, std::sync::atomic::Ordering::Release);
                        let event = flag.clone();
                        let _ = ui.upgrade_in_event_loop(move |u| {
                            if consume_press(&event) { u.invoke_operate("mappingtoggle".into(),0); }
                        });
                    }
                }
            }
            if key != 0 { UnregisterHotKey(null_mut(), STOP_ID); }
        }).ok()?;
        let (tid,key) = rx.recv().ok()?;
        if key == 0 { return None; }
        Some(Self {code:key,tid,pending,worker})
    }

    pub(super) fn requested(&self) -> bool {
        consume_press(&self.pending)
    }
}

// MOD_NOREPEAT suppresses key repeats. The timer and callback share one event.
fn consume_press(flag: &std::sync::atomic::AtomicBool) -> bool {
    flag.swap(false, std::sync::atomic::Ordering::AcqRel)
}

#[test]
fn one_toggle_per_press_even_when_timer_and_callback_both_run() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let pending = AtomicBool::new(false);
    for _ in 0..1000 {
        pending.store(true, Ordering::Release);
        assert!(consume_press(&pending));
        assert!(!consume_press(&pending));
    }
}

impl Drop for Brake {
    fn drop(&mut self) {
        if !self.worker.is_finished() { unsafe { PostThreadMessageW(self.tid, WM_QUIT, 0, 0); } }
    }
}

fn valid(code: u32) -> bool {
    let key = code >> 16;
    let mods = code & 0xffff;
    mods <= 7 && (matches!(key, 112..=122)
        || (mods & MODS != 0 && matches!(key, 48..=57 | 65..=90)))
}

pub(crate) fn load_shortcut(raw: Option<u64>) {
    BINDING.set(raw.and_then(|n| u32::try_from(n).ok()).filter(|n| valid(*n)).unwrap_or(DEFAULT));
}

fn shortcut_key() -> u32 {
    #[cfg(test)]
    if tests::TEST_KEY.get() != 0 {
        return tests::TEST_KEY.get();
    }
    BINDING.get() >> 16
}

fn modifiers() -> u32 {
    BINDING.get() & 7
}

pub(super) fn label() -> String {
    display_key(shortcut_key() << 16 | modifiers())
}

pub(in crate::desktop) fn display_key(code: u32) -> String {
    let mut s = String::new();
    for (bit, name) in [(2, "Ctrl + "), (1, "Alt + "), (4, "Shift + ")] {
        if code & bit != 0 { s.push_str(name); }
    }
    let key = code >> 16;
    if key >= 112 { s.push_str(&format!("F{}", key - 111)); }
    else { s.push(key as u8 as char); }
    s
}

pub(in crate::desktop) fn assign(input: Option<(&str, i32)>) -> Result<(), String> {
    let code = parse_key(input)?;
    if code == emergency_key() { return Err("快捷键被占用，请重新设置".into()); }
    save_overlay(code)
}

fn parse_key(input: Option<(&str, i32)>) -> Result<u32,String> {
    let code = if let Some((text, mods)) = input {
        use slint::platform::Key;
        let keys = [Key::F1, Key::F2, Key::F3, Key::F4, Key::F5, Key::F6,
            Key::F7, Key::F8, Key::F9, Key::F10, Key::F11];
        let key = if let Some(index) = keys.into_iter().position(|k| slint::SharedString::from(k).as_str() == text) {
            112 + index as u32
        } else if text.len() == 1 && text.as_bytes()[0].is_ascii_alphanumeric() {
            text.as_bytes()[0].to_ascii_uppercase() as u32
        } else {
            return Err("请使用 Ctrl 或 Alt 加字母、数字，或 F1–F11".into());
        };
        (key << 16) | mods as u32
    } else { DEFAULT };
    if !valid(code) {
        return Err("请使用 Ctrl 或 Alt 加字母、数字，或 F1–F11".into());
    }
    Ok(code)
}

fn save_overlay(code:u32) -> Result<(),String> {
    // Probe without disturbing the previous preference or claiming a global
    // shortcut while the user is outside a game.
    unsafe {
        if RegisterHotKey(null_mut(), ID + 1, (code & 7) | MOD_NOREPEAT, code >> 16) == 0 {
            return Err("快捷键被占用，请重新设置".into());
        }
        UnregisterHotKey(null_mut(), ID + 1);
    }
    super::super::update_setting(&super::super::root().join("Data"), "GamePanelShortcut", code.into())?;
    BINDING.set(code);
    REQUEST.set(None);
    Ok(())
}

#[test]
fn shortcut_validation_and_restore() {
    assert!(valid_stop(STOP_KEY << 16 | MODS));
    let old = BINDING.get();
    for code in [0, 65 << 16, (65 << 16) | 4, (65 << 16) | 8, 123 << 16, u64::MAX] {
        load_shortcut(Some(code));
        assert_eq!(label(), "Ctrl + Alt + M");
    }
    load_shortcut(Some((75 << 16) | 6));
    assert_eq!(label(), "Ctrl + Shift + K");
    load_shortcut(Some(119 << 16));
    assert_eq!(label(), "F8");
    BINDING.set(old);
}

// Keep the existing renderer and window. Only withhold the old desktop
// surface from composition while the final game layout is being built.
fn cloak(hwnd: HWND, hidden: bool) -> bool {
    let value = i32::from(hidden);
    unsafe {
        DwmSetWindowAttribute(hwnd, DWMWA_CLOAK as u32, (&raw const value).cast(), 4) >= 0
    }
}

#[derive(Clone, Copy)]
struct FirstFrame {
    host: HWND,
    ready: bool,
    started: std::time::Instant,
}

fn reveal(host: HWND) {
    if FIRST_FRAME.get().is_some_and(|p| p.host == host) && cloak(host, false) {
        FIRST_FRAME.set(None);
    }
}

thread_local! {
    // Window messages may re-enter during a resize or a native prompt.
    // Never borrow the editor or Slint from that call stack.
    static FIRST_FRAME: Cell<Option<FirstFrame>> = const { Cell::new(None) };
    static REQUEST: Cell<Option<HWND>> = const { Cell::new(None) };
    static WAKE: std::cell::RefCell<Option<std::rc::Weak<dyn Fn()>>> = const { std::cell::RefCell::new(None) };
    static OPEN: Cell<bool> = const { Cell::new(false) };
    static RESTORING: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn set_waker(wake: &std::rc::Rc<dyn Fn()>) {
    WAKE.with_borrow_mut(|w| *w = Some(std::rc::Rc::downgrade(wake)));
}

fn queue_request(window: HWND) {
    if REQUEST.replace(Some(window)).is_some() || !WAKE.with_borrow(|w| w.is_some()) {
        return;
    }
    // Always post to the UI event queue. A hotkey may arrive while a
    // native resize callback holds the desk. The timer remains a fallback.
    let _ = slint::invoke_from_event_loop(|| {
        if REQUEST.get().is_some()
            && let Some(tick) = WAKE.with_borrow(|w| w.as_ref().and_then(|w| w.upgrade()))
        {
            tick();
        }
    });
}

// The frameless main window still has WS_THICKFRAME. Expose native sizing
// borders inside the client area, including on negative-coordinate monitors.
fn resize_hit(r: RECT, x: i32, y: i32, edge: i32) -> Option<u32> {
    if !(r.left..r.right).contains(&x) || !(r.top..r.bottom).contains(&y) { return None; }
    let left = x-r.left < edge;
    let right = r.right-x <= edge;
    let top = y-r.top < edge;
    let bottom = r.bottom-y <= edge;
    Some(match (left, right, top, bottom) {
        (true, _, true, _) => HTTOPLEFT,
        (_, true, true, _) => HTTOPRIGHT,
        (true, _, _, true) => HTBOTTOMLEFT,
        (_, true, _, true) => HTBOTTOMRIGHT,
        (true, _, _, _) => HTLEFT,
        (_, true, _, _) => HTRIGHT,
        (_, _, true, _) => HTTOP,
        (_, _, _, true) => HTBOTTOM,
        _ => return None,
    })
}

#[test]
fn frameless_resize_edges() {
    let r = RECT {left:-1400,top:-100,right:0,bottom:780};
    for (x,y,hit) in [(-1400,-100,HTTOPLEFT),(-1,-100,HTTOPRIGHT),
        (-1400,779,HTBOTTOMLEFT),(-1,779,HTBOTTOMRIGHT),(-1395,50,HTLEFT),
        (-5,50,HTRIGHT),(-700,-97,HTTOP),(-700,776,HTBOTTOM)] {
        assert_eq!(resize_hit(r,x,y,6),Some(hit));
    }
    assert_eq!(resize_hit(r,-700,50,6),None);
    assert_eq!(resize_hit(r,0,50,6),None);
}

unsafe extern "system" fn messages(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    unsafe {
        match msg {
            WM_NCHITTEST if !OPEN.get() && !RESTORING.get() && IsZoomed(hwnd)==0 => {
                let mut r = RECT::default();
                let edge = (GetDpiForWindow(hwnd).max(96) as i32 * 6 + 48) / 96;
                if GetWindowRect(hwnd, &mut r) != 0
                    && let Some(hit) = resize_hit(r, l as i16 as i32, (l >> 16) as i16 as i32, edge)
                {
                    return hit as LRESULT;
                }
            }
            WM_PAINT if FIRST_FRAME.get().is_some_and(|p| p.host == hwnd && p.ready) => {
                // Winit dispatches RedrawRequested inside WM_PAINT. Let Slint
                // submit its software buffer before making the HWND visible.
                let result = DefSubclassProc(hwnd, msg, w, l);
                reveal(hwnd);
                return result;
            }
            WM_HOTKEY
                if w == ID as usize
                    && (l as u32 >> 16) == shortcut_key()
                    && l as u32 & 0xffff & !MOD_NOREPEAT == modifiers() =>
            {
                queue_request(foreground());
                return 0;
            }
            WM_SYSCOMMAND if (w as u32 & 0xfff0) == SC_CLOSE && OPEN.get() => {
                queue_request(hwnd);
                return 0;
            }
            WM_WINDOWPOSCHANGING if RESTORING.get() && l != 0 => {
                // SW_SHOWMAXIMIZED would otherwise activate Studio on Alt+Tab.
                (*(l as *mut WINDOWPOS)).flags |= SWP_NOACTIVATE;
            }
            WM_NCDESTROY => {
                if FIRST_FRAME.get().is_some_and(|p| p.host == hwnd) {
                    FIRST_FRAME.set(None);
                }
                REQUEST.set(None);
                OPEN.set(false);
                RemoveWindowSubclass(hwnd, Some(messages), id);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

pub(super) struct Shortcut {
    host: HWND,
    registered: bool,
    binding: u32,
}

impl Shortcut {
    pub(super) fn new(u: &Studio) -> Option<Self> {
        let handle = u.window().window_handle();
        let RawWindowHandle::Win32(raw) = handle.window_handle().ok()?.as_raw() else {
            return None;
        };
        Self::attach(raw.hwnd.get() as HWND)
    }

    fn attach(host: HWND) -> Option<Self> {
        if pid(host) != Some(std::process::id())
            || unsafe { SetWindowSubclass(host, Some(messages), ID as usize, 0) } == 0
        {
            return None;
        }
        REQUEST.set(None);
        Some(Self {
            host,
            registered: false,
            binding: BINDING.get(),
        })
    }

    pub(super) fn enable(&mut self, on: bool) -> bool {
        if self.binding != BINDING.get() {
            if self.registered {
                unsafe { UnregisterHotKey(self.host, ID); }
                self.registered = false;
            }
            self.binding = BINDING.get();
        }
        if on != self.registered {
            REQUEST.set(None);
            if on {
                self.registered =
                    unsafe { RegisterHotKey(self.host, ID, modifiers() | MOD_NOREPEAT, shortcut_key()) != 0 };
            } else {
                unsafe {
                    UnregisterHotKey(self.host, ID);
                }
                self.registered = false;
            }
        }
        self.registered == on
    }

    pub(super) fn pressed(&self) -> bool {
        let requested = REQUEST.take();
        self.registered && requested.is_some_and(|hwnd| !hwnd.is_null() && hwnd == foreground())
    }

    pub(super) fn open(&self, u: &Studio, target: Target) -> Option<Placement> {
        if !self.registered || foreground() != target.window || target.window == self.host {
            return None;
        }
        Placement::open(u, self.host, target)
    }
}
impl Drop for Shortcut {
    fn drop(&mut self) {
        self.enable(false);
        unsafe {
            RemoveWindowSubclass(self.host, Some(messages), ID as usize);
        }
    }
}

fn pid(window: HWND) -> Option<u32> {
    let mut pid = 0;
    (!window.is_null() && unsafe { GetWindowThreadProcessId(window, &mut pid) } != 0 && pid != 0)
        .then_some(pid)
}

#[cfg(not(test))]
fn foreground() -> HWND {
    unsafe { GetForegroundWindow() }
}
#[cfg(not(test))]
fn activate(hwnd: HWND) {
    unsafe {
        SetForegroundWindow(hwnd);
    }
}

#[cfg(test)]
thread_local! {
    // The private-desktop performance fixture creates its own game window.
    static TEST_GAME: Cell<HWND> = const { Cell::new(null_mut()) };
}

// The non-input desktop deliberately has no system foreground window. In the
// isolated test child the fake game and Studio share one GUI input queue.
#[cfg(test)]
fn foreground() -> HWND {
    unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow() }
}
#[cfg(test)]
fn activate(hwnd: HWND) {
    unsafe {
        windows_sys::Win32::UI::Input::KeyboardAndMouse::SetActiveWindow(hwnd);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Target {
    window: HWND,
    pub pid: u32,
}

pub(crate) fn has_focus() -> bool {
    pid(foreground()) == Some(std::process::id())
}

/// Stop only the visual preview when completely covered by a foreground
/// application. Keep previews on other monitors and under translucent or
/// floating windows. Uncertain geometry always falls back to rendering.
pub(super) fn covered(u: &Studio) -> bool {
    if u.get_panel_app() != 0 || u.get_page() != 0 { return false; }
    if u.window().is_minimized() || !u.window().is_visible() { return true; }
    let Some(front) = Target::current() else { return false };
    let handle = u.window().window_handle();
    let Some(RawWindowHandle::Win32(raw)) = handle.window_handle().ok().map(|h| h.as_raw()) else {
        return false;
    };
    let host = Target { window: raw.hwnd.get() as HWND, pid: std::process::id() };
    unsafe {
        let style = GetWindowLongW(front.window, GWL_EXSTYLE) as u32;
        if style & (WS_EX_LAYERED | WS_EX_TRANSPARENT) != 0
            || GetWindowLongW(host.window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0
            || GetWindow(front.window, GW_OWNER) == host.window
        {
            return false;
        }
    }
    front.client().zip(host.client()).is_some_and(|(a, b)| a.covers(b))
}

#[test]
fn coverage_must_span_the_whole_window_on_the_same_screen() {
    let screen = Area { x: -1920, y: 0, w: 1920, h: 1080 };
    let host = Area { x: -1600, y: 60, w: 1400, h: 840 };
    assert!(screen.covers(host));
    assert!(host.covers(host));
    assert!(!screen.covers(Area { x: 40, ..host }));
    assert!(!screen.covers(Area { x: -1399, ..host }));
    assert!(!screen.covers(Area { y: -1, ..host }));
    assert!(!screen.covers(Area { y: 241, ..host }));
}

impl Target {
    pub(super) fn image(self) -> String {
        use windows_sys::Win32::{Foundation::CloseHandle, System::Threading::{
            OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
        }};
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, self.pid);
            if h.is_null() { return String::new(); }
            let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
            CloseHandle(h);
            if ok == 0 { return String::new(); }
        }
        String::from_utf16_lossy(&buf[..len as usize])
    }

    pub(super) fn app_name(self) -> String {
        std::path::Path::new(&self.image()).file_stem().map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| crate::i18n::tr("全局模式"))
    }

    pub(super) fn current() -> Option<Self> {
        let window = foreground();
        let pid = pid(window)?;
        let studio = pid == std::process::id();
        #[cfg(test)]
        let studio = studio && TEST_GAME.get() != window;
        if studio || unsafe {
            window == GetShellWindow() || window == GetDesktopWindow()
                || GetWindowLongW(window, GWL_EXSTYLE) as u32 & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0
        } {
            return None;
        }
        let target = Self { window, pid };
        target.client()?;
        Some(target)
    }

    fn client(self) -> Option<Area> {
        let mut client = RECT::default();
        let mut origin = POINT::default();
        unsafe {
            if pid(self.window) != Some(self.pid)
                || IsWindowVisible(self.window) == 0
                || IsIconic(self.window) != 0
                || GetClientRect(self.window, &mut client) == 0
                || ClientToScreen(self.window, &mut origin) == 0
            {
                return None;
            }
        }
        let (w, h) = (client.right, client.bottom);
        if !(480..=32768).contains(&w) || !(320..=32768).contains(&h) {
            return None;
        }
        Some(Area {
            x: origin.x,
            y: origin.y,
            w,
            h,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Area {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Area {
    fn covers(self, other: Area) -> bool {
        self.x <= other.x && self.y <= other.y
            && self.x.saturating_add(self.w) >= other.x.saturating_add(other.w)
            && self.y.saturating_add(self.h) >= other.y.saturating_add(other.h)
    }

    fn panel(self, dpi: f32) -> (Self, f32) {
        // Fill the exact physical client rectangle. Only the editor's logical
        // pixel density changes, so wide windows never get side gutters.
        let (w, h) = (self.w as f32, self.h as f32);
        let scale = dpi
            .clamp(1., 4.)
            .max((h / 980.).min(w / 1600.))
            .min(w / 1122.)
            .min(h / 722.);
        (self, scale)
    }
}

fn set_scale(u: &Studio, scale: f32) {
    let window = u.window();
    if (window.scale_factor() - scale).abs() > 0.0001 {
        window.dispatch_event(WindowEvent::ScaleFactorChanged {
            scale_factor: scale,
        });
    }
}

fn placement(hwnd: HWND) -> Option<WINDOWPLACEMENT> {
    let mut p = WINDOWPLACEMENT {
        length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    (unsafe { GetWindowPlacement(hwnd, &mut p) } != 0).then_some(p)
}

// Black, no-activate system window. It only covers the game's client area,
// never its resize border, its title bar or the rest of the monitor.
struct Shade(HWND);
impl Shade {
    fn create() -> Option<Self> {
        let class: Vec<_> = "STATIC\0".encode_utf16().collect();
        const BLACK_RECT: u32 = 4; // SS_BLACKRECT
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                class.as_ptr(),
                std::ptr::null(),
                WS_POPUP | BLACK_RECT,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                null_mut(),
                std::ptr::null(),
            )
        };
        if window.is_null() {
            return None;
        }
        let result = Self(window);
        (unsafe { SetLayeredWindowAttributes(window, 0, 142, LWA_ALPHA) } != 0).then_some(result)
    }
}
impl Drop for Shade {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

pub(super) struct Placement {
    host: HWND,
    pub target: Target,
    original: Option<WINDOWPLACEMENT>,
    original_scale: f32,
    topmost: bool,
    maximized_bounds: Option<RECT>,
    shade: Shade,
    last: Option<Area>,
}

impl Placement {
    fn open(u: &Studio, host: HWND, target: Target) -> Option<Self> {
        let home = placement(host)?;
        let maximized_bounds = if unsafe { IsZoomed(host) != 0 && IsIconic(host) == 0 } {
            let mut bounds = RECT::default();
            if unsafe { GetWindowRect(host, &mut bounds) } == 0 {
                return None;
            }
            Some(bounds)
        } else {
            None
        };
        let mut panel = Self {
            host,
            target,
            original: Some(home),
            maximized_bounds,
            original_scale: u.window().scale_factor(),
            topmost: unsafe { GetWindowLongW(host, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST != 0,
            shade: Shade::create()?,
            last: None,
        };
        OPEN.set(true);
        if cloak(host, true) {
            FIRST_FRAME.set(Some(FirstFrame {
                host, ready: false, started: std::time::Instant::now(),
            }));
        }
        unsafe {
            if IsIconic(host) != 0 || panel.maximized_bounds.is_some() {
                // A maximized frameless Winit window uses the monitor work
                // area for its client, even for a smaller or full-screen game.
                // Leave that state while still cloaked, before requesting size.
                let mut normal = home;
                normal.flags = 0;
                normal.showCmd = SW_SHOWNOACTIVATE as u32;
                if SetWindowPlacement(host, &normal) == 0 || IsZoomed(host) != 0 {
                    panel.close(u, false);
                    return None;
                }
            }
            if !panel.track(u) || ![host, target.window].contains(&foreground()) {
                panel.close(u, false);
                return None;
            }
            if foreground() != host {
                activate(host);
            }
            if foreground() != host {
                panel.close(u, false);
                return None;
            }
        }
        Some(panel)
    }

    pub(super) fn frame_ready(&self, u: &Studio) {
        if let Some(mut pending) = FIRST_FRAME.get().filter(|p| p.host == self.host) {
            pending.ready = true;
            pending.started = std::time::Instant::now();
            FIRST_FRAME.set(Some(pending));
            u.window().request_redraw();
        }
    }

    // Permit the title bar of a windowed game to be moved, as well as
    // Studio's own confirmation dialogs. Yield on unrelated activation.
    pub(super) fn in_scope(&self) -> bool {
        let fg = foreground();
        fg == self.host
            || fg == self.target.window
            || fg == self.shade.0
            || unsafe { GetAncestor(fg, GA_ROOTOWNER) } == self.host
    }

    pub(super) fn track(&mut self, u: &Studio) -> bool {
        let Some(client) = self.target.client() else {
            return false;
        };
        unsafe {
            // Use the destination monitor even before the editor moves there.
            let dpi = GetDpiForWindow(self.target.window).max(96) as f32 / 96.;
            let (panel, scale) = client.panel(dpi);
            let mut actual = RECT::default();
            if IsIconic(self.host) != 0 || GetWindowRect(self.host, &mut actual) == 0 {
                return false;
            }
            let moved = actual.left != panel.x
                || actual.top != panel.y
                || actual.right - actual.left != panel.w
                || actual.bottom - actual.top != panel.h;
            let changed = self.last != Some(client) || moved;
            if changed {
                let flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW;
                // Insert our shade immediately behind our editor. A topmost
                // placement is only held during the bounded panel session.
                if SetWindowPos(
                    self.host,
                    HWND_TOPMOST,
                    panel.x,
                    panel.y,
                    panel.w,
                    panel.h,
                    flags,
                ) == 0
                    || SetWindowPos(
                        self.shade.0,
                        self.host,
                        client.x,
                        client.y,
                        client.w,
                        client.h,
                        flags,
                    ) == 0
                {
                    return false;
                }
                self.last = Some(client);
            }
            let resized = changed
                || (u.window().scale_factor() - scale).abs() > 0.0001;
            let physical = slint::PhysicalSize::new(panel.w as u32, panel.h as u32);
            if resized && u.window().size() != physical {
                // SetWindowPos is synchronous, but Winit may deliver its WM_SIZE
                // after this hotkey callback. Register the same pending *physical*
                // size before publishing logical dimensions. Otherwise Winit can
                // reinterpret them at the monitor DPI and shrink the first frame.
                u.window().set_size(physical);
            }
            if resized {
                // A rejected or constrained resize must not leave the software
                // renderer targeting more pixels than the native surface owns.
                let mut rect = RECT::default();
                if GetClientRect(self.host, &mut rect) == 0
                    || rect.right != panel.w || rect.bottom != panel.h
                {
                    return false;
                }
            }
            set_scale(u, scale);
            if resized || FIRST_FRAME.get().is_some_and(|p| !p.ready) {
                // A WM_SIZE sent while running the opening timer can be queued
                // until after Desk::paint, even at an unchanged DPI.
                u.window().dispatch_event(WindowEvent::Resized {
                    size: physical.to_logical(scale),
                });
            }
            // Some remote or occluded desktops suppress paints. Reuse the
            // active session tick as a watchdog; never poll while idle.
            if FIRST_FRAME.get().is_some_and(|p| p.ready && p.started.elapsed().as_millis() >= 150) {
                reveal(self.host);
            }
        }
        true
    }

    fn restore(&mut self, focus_game: bool) {
        let Some(mut original) = self.original.take() else {
            return;
        };
        OPEN.set(false);
        reveal(self.host);
        unsafe {
            let was_host = foreground() == self.host;
            let front = if self.topmost {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            };
            RESTORING.set(true);
            ShowWindow(self.shade.0, SW_HIDE);
            SetWindowPos(
                self.host,
                front,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
            original.showCmd = match original.showCmd as i32 {
                SW_SHOWMINIMIZED | SW_MINIMIZE | SW_SHOWMINNOACTIVE => SW_SHOWMINNOACTIVE as u32,
                SW_SHOWMAXIMIZED => SW_SHOWMAXIMIZED as u32,
                _ => SW_SHOWNOACTIVATE as u32,
            };
            // SW_SHOWMAXIMIZED would steal foreground focus after Alt+Tab.
            // Restore and query our normal placement before reapplying the
            // zoom style, so Windows retains the correct Restore Down bounds.
            if let Some(rect) = self.maximized_bounds {
                original.flags = 0;
                original.showCmd = SW_SHOWNOACTIVATE as u32;
                if SetWindowPlacement(self.host, &original) != 0 && placement(self.host).is_some() {
                    let style = GetWindowLongW(self.host, GWL_STYLE);
                    SetWindowLongW(self.host, GWL_STYLE, style | WS_MAXIMIZE as i32);
                }
                SetWindowPos(
                    self.host,
                    null_mut(),
                    rect.left,
                    rect.top,
                    rect.right - rect.left,
                    rect.bottom - rect.top,
                    SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOZORDER | SWP_FRAMECHANGED,
                );
            } else {
                SetWindowPlacement(self.host, &original);
            }
            RESTORING.set(false);
            if focus_game
                && was_host
                && self.target.client().is_some()
                && [self.host, self.target.window].contains(&foreground())
            {
                activate(self.target.window);
            }
            // Restoring a normal window must not leave it in front of the
            // game or the app the user just switched to.
            if !self.topmost && foreground() != self.host {
                SetWindowPos(
                    self.host,
                    HWND_BOTTOM,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
            }
        }
    }
    pub(super) fn close(mut self, u: &Studio, focus_game: bool) {
        self.restore(focus_game);
        set_scale(u, self.original_scale);
        // WM_SIZE may still be queued. Slint's cached size then belongs to
        // the game. Applying the editor minimum to that stale size would
        // shrink the desktop window or undo maximization on the next paint.
        // A minimized window will supply its client size on restoration.
        let mut rect = RECT::default();
        if unsafe { IsIconic(self.host) == 0 && GetClientRect(self.host, &mut rect) != 0 }
            && rect.right > 0 && rect.bottom > 0
        {
            let client = slint::PhysicalSize::new(rect.right as u32, rect.bottom as u32);
            u.window().dispatch_event(WindowEvent::Resized {
                size: client.to_logical(self.original_scale),
            });
        }
    }
}

impl Drop for Placement {
    fn drop(&mut self) {
        // Defensive cleanup on shutdown, even if Slint's weak handle expired.
        self.restore(false);
        reveal(self.host);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    mod perf {include!("perf_test.rs");}
    use std::{os::windows::process::CommandExt, ptr::null};

    #[test]
    fn fits_the_client_at_all_dpis_and_keeps_the_drawer_clickable() {
        for x in [-8192, -1320, 0, 1920] {
            for (w, h) in [
                (480, 320),
                (720, 480),
                (800, 600),
                (1024, 768),
                (1280, 720),
                (1366, 768),
                (1440, 900),
                (1920, 1017),
                (1920, 1080),
                (2560, 1440),
                (3440, 1440),
                (3840, 2160),
                (5760, 1080),
                (1080, 1920),
                (7680, 4320),
            ] {
                let client = Area { x, y: -200, w, h };
                for dpi in [1., 1.25, 1.5, 1.75, 2., 3., 4.] {
                    let (r, scale) = client.panel(dpi);
                    assert_eq!(r, client);
                    assert!(r.w as f32 / scale >= 1120. && r.h as f32 / scale >= 720.);
                    assert!(scale.is_finite() && scale > 0.);
                }
            }
        }
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreateDesktopW(
            name: *const u16,
            device: *const u16,
            mode: *mut std::ffi::c_void,
            flags: u32,
            access: u32,
            sa: *mut std::ffi::c_void,
        ) -> *mut std::ffi::c_void;
        fn SetThreadDesktop(d: *mut std::ffi::c_void) -> i32;
    }

    thread_local! {
        pub(super) static TEST_KEY: Cell<u32> = const { Cell::new(0) };
    }

    // Private desktops can still compete for a shortcut. Claim a spare key
    // for the full test, including the gaps between unregister and re-register.
    fn reserve_test_key() -> std::os::windows::io::OwnedHandle {
        use std::os::windows::io::{FromRawHandle, OwnedHandle};
        use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_F13, VK_F24};

        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn CreateMutexW(
                attrs: *const std::ffi::c_void,
                owned: i32,
                name: *const u16,
            ) -> *mut std::ffi::c_void;
        }
        for key in u32::from(VK_F13)..=u32::from(VK_F24) {
            let name: Vec<_> = format!("Local\\SISR.Studio.TestHotkey.{key}\0")
                .encode_utf16()
                .collect();
            unsafe {
                let raw = CreateMutexW(null(), 0, name.as_ptr());
                if raw.is_null() {
                    continue;
                }
                let occupied = GetLastError() == ERROR_ALREADY_EXISTS;
                let claim = OwnedHandle::from_raw_handle(raw);
                if occupied || RegisterHotKey(null_mut(), ID, MODS | MOD_NOREPEAT, key) == 0 {
                    continue;
                }
                assert_ne!(UnregisterHotKey(null_mut(), ID), 0);
                TEST_KEY.set(key);
                return claim;
            }
        }
        panic!("No available private test shortcut");
    }

    fn fake() -> HWND {
        let name: Vec<_> = "STATIC\0".encode_utf16().collect();
        let win = unsafe {
            CreateWindowExW(
                0,
                name.as_ptr(),
                name.as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                25,
                18,
                1280,
                752,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        };
        assert!(!win.is_null());
        win
    }

    fn bounds(hwnd: HWND) -> (i32, i32, i32, i32) {
        let mut r = RECT::default();
        assert_ne!(unsafe { GetWindowRect(hwnd, &mut r) }, 0);
        (r.left, r.top, r.right - r.left, r.bottom - r.top)
    }

    // Real Winit/Slint, HWND, WM_HOTKEY and layered window on a separate,
    // non-interactive desktop. Never synthesize global keys or use Steam.
    #[test]
    fn private_desktop_shortcut_resize_focus_and_cleanup() {
        const CHILD: &str = "SISR_GAME_PANEL_QA_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let out=std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact","desktop::game_panel::window::tests::private_desktop_shortcut_resize_focus_and_cleanup",
                "--test-threads=1","--nocapture"])
                .env(CHILD,"1").env("RUST_MIN_STACK","8388608")
                .creation_flags(0x08000000).output().unwrap();
            assert!(
                out.status.success()
                    && String::from_utf8_lossy(&out.stdout).contains("1 passed; 0 failed;"),
                "{:?} {} {}",
                out.status,
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            return;
        }
        let desk: Vec<_> = format!("SISR-Panel-QA-{}\0", std::process::id())
            .encode_utf16()
            .collect();
        unsafe {
            let d = CreateDesktopW(desk.as_ptr(), null(), null_mut(), 0, 0x01ff, null_mut());
            assert!(!d.is_null());
            assert_ne!(SetThreadDesktop(d), 0);
        }
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(30));
            std::process::exit(51);
        });
        let _shortcut_claim = reserve_test_key();
        let u = Studio::new().unwrap();
        let outcome = std::rc::Rc::new(std::cell::RefCell::new(None));
        let done = outcome.clone();
        let view = u.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(100), move || {
            let trial = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                check_window(view.upgrade().unwrap());
            }));
            *done.borrow_mut() = Some(trial);
            let _ = slint::quit_event_loop();
        });
        u.run().unwrap();
        let result = outcome
            .borrow_mut()
            .take()
            .expect("test timer did not fire");
        if let Err(err) = result {
            std::panic::resume_unwind(err);
        }
    }

    fn check_window(u: Studio) {
        {
            let brake = Brake::start(&u,None).expect("no emergency key available");
            let msg = brake.code as isize;
            assert_ne!(unsafe { PostThreadMessageW(brake.tid, WM_HOTKEY, STOP_ID as usize, msg) }, 0);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            while !brake.pending.load(std::sync::atomic::Ordering::Acquire) {
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert!(brake.requested());
        }
        let mut key = Shortcut::new(&u).expect("Slint window handle not ready");
        let host = key.host;
        unsafe {
            let mut bounds = RECT::default();
            assert_ne!(GetWindowRect(host,&mut bounds),0);
            if IsZoomed(host)==0 {
                let point = ((bounds.top+1) << 16) | ((bounds.left+1)&0xffff);
                assert_eq!(SendMessageW(host,WM_NCHITTEST,0,point as isize),HTTOPLEFT as isize);
            }
        }
        let game = fake();
        let mut next = Shortcut::attach(game).unwrap();
        assert!(next.enable(true));
        assert!(!key.enable(true), "hotkey collision must not be hidden");
        drop(next);
        assert!(key.enable(true));
        let target = Target {
            window: game,
            pid: std::process::id(),
        };
        assert!(target.client().is_some());
        let wrong = Target { pid: 0, ..target };
        assert!(wrong.client().is_none());
        let original_scale = u.window().scale_factor();
        let home = bounds(host);
        let flags = SWP_NOACTIVATE | SWP_NOZORDER;
        unsafe {
            activate(game);
            let msg = ((shortcut_key() << 16) | MODS) as isize;
            assert_ne!(shortcut_key(), b'M' as u32);
            let regular = (((b'M' as u32) << 16) | MODS) as isize;
            SendMessageW(host, WM_HOTKEY, ID as usize, regular);
            assert!(!key.pressed());
            SendMessageW(host, WM_HOTKEY, ID as usize, msg + 1);
            assert!(!key.pressed());
            SendMessageW(host, WM_HOTKEY, ID as usize, msg);
            assert!(
                key.pressed(),
                "foreground was {:?}, expected {:?}",
                foreground(),
                game
            );
            assert!(!key.pressed());
            super::super::session_test::check(&u, &key, target);
            assert_eq!(foreground(), game);
            assert_eq!(bounds(host), home);
            u.set_panel_app(730);
            let mut open = key.open(&u, target).expect("open panel");
            assert!(open.in_scope());
            assert_eq!(foreground(), host);
            let shade = open.shade.0;
            for (x, y, w, h) in [
                (0, 0, 1920, 1017),
                (1, 31, 1280, 720),
                (18, 67, 1290, 777),
                (125, 88, 980, 630),
                (222, 134, 830, 550),
                (62, 55, 1470, 897),
            ] {
                assert_ne!(SetWindowPos(game, null_mut(), x, y, w, h, flags), 0);
                assert!(open.track(&u));
                let c = target.client().unwrap();
                let (_, scale) = c.panel(GetDpiForWindow(game) as f32 / 96.);
                assert_eq!(bounds(shade), (c.x, c.y, c.w, c.h));
                assert_eq!(bounds(host), (c.x, c.y, c.w, c.h));
                assert!((u.get_frame_w() as f32 - c.w as f32 / scale).abs() <= 1.);
                assert!((u.get_frame_h() as f32 - c.h as f32 / scale).abs() <= 1.);
                assert!((u.window().scale_factor() - scale).abs() < 0.001);
            }
            open.frame_ready(&u);
            SendMessageW(host, WM_PAINT, 0, 0);
            assert!(FIRST_FRAME.get().is_none());
            SendMessageW(host, WM_SYSCOMMAND, SC_CLOSE as usize, 0);
            assert!(key.pressed());
            assert_ne!(IsWindow(host), 0);
            u.set_panel_app(0);
            open.close(&u, true);
            assert_eq!(foreground(), game);
            assert_eq!(IsWindow(shade), 0);
            assert_eq!(bounds(host), home);
            assert_eq!(GetWindowLongW(host, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
            assert_eq!(u.window().scale_factor(), original_scale);
            // A shortcut addressed to a previous foreground window must not
            // fire on the next one. Repeated loss of focus is not dismissal.
            let other = fake();
            activate(game);
            SendMessageW(host, WM_HOTKEY, ID as usize, msg);
            activate(other);
            assert!(!key.pressed());
            assert!(key.open(&u, target).is_none());
            for cycle in 0..12 {
                activate(game);
                u.set_panel_app(730);
                let mut visible = key.open(&u, target).expect("re-open panel");
                let overlay = visible.shade.0;
                let (w, h) = if cycle % 2 == 0 {
                    (730, 460)
                } else {
                    (1543, 962)
                };
                assert_ne!(SetWindowPos(game, null_mut(), 35, 70, w, h, flags), 0);
                assert!(visible.track(&u));
                activate(other);
                assert!(!visible.in_scope());
                u.set_panel_app(0);
                visible.close(&u, false);
                assert_eq!(foreground(), other);
                assert_eq!(IsWindow(overlay), 0);
                assert_eq!(bounds(host), home);
                assert_eq!(GetWindowLongW(host, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
                assert_eq!(u.window().scale_factor(), original_scale);
            }
            DestroyWindow(other);
            ShowWindow(host, SW_SHOWMINNOACTIVE);
            assert_ne!(IsIconic(host), 0);
            activate(game);
            u.set_panel_app(730);
            let mut panel = key.open(&u, target).expect("open from taskbar");
            assert_eq!(IsIconic(host), 0);
            ShowWindow(game, SW_MINIMIZE);
            assert!(!panel.track(&u));
            u.set_panel_app(0);
            panel.close(&u, false);
            assert_ne!(IsIconic(host), 0);
            ShowWindow(host, SW_SHOWMAXIMIZED);
            let max_home = bounds(host);
            let normal_before = placement(host).unwrap().rcNormalPosition;
            ShowWindow(game, SW_RESTORE);
            // Opening from the taskbar must preserve Restore to Maximized,
            // including when the game occupies only part of that monitor.
            ShowWindow(host, SW_MINIMIZE);
            assert_ne!(IsIconic(host), 0);
            activate(game);
            u.set_panel_app(730);
            let taskbar = key.open(&u, target).expect("open from minimized maximized window");
            assert_eq!(IsIconic(host), 0);
            assert_eq!(IsZoomed(host), 0);
            u.set_panel_app(0);
            taskbar.close(&u, true);
            assert_ne!(IsIconic(host), 0);
            assert_eq!(foreground(), game);
            ShowWindow(host, SW_RESTORE);
            assert_ne!(IsZoomed(host), 0, "restore from taskbar must retain maximization");
            assert_eq!(bounds(host), max_home);
            activate(game);
            u.set_panel_app(730);
            let mut panel = key.open(&u, target).expect("open from maximized");
            let mut client = RECT::default();
            assert_ne!(GetClientRect(host, &mut client), 0);
            let desired = target.client().unwrap();
            assert_eq!((client.right, client.bottom), (desired.w, desired.h));
            let alt = fake();
            activate(alt);
            assert!(!panel.in_scope());
            DestroyWindow(game);
            assert!(!panel.track(&u));
            u.set_panel_app(0);
            panel.close(&u, false);
            assert_ne!(IsZoomed(host), 0);
            assert_eq!(bounds(host), max_home);
            let normal_after = placement(host).unwrap().rcNormalPosition;
            let tuple = |r: RECT| (r.left, r.top, r.right, r.bottom);
            assert_eq!(tuple(normal_before), tuple(normal_after));
            assert_eq!(
                foreground(),
                alt,
                "must not activate Studio over another application"
            );
            drop(key);
            let mut other = Shortcut::attach(alt).unwrap();
            assert!(other.enable(true));
            drop(other);
            DestroyWindow(alt);
        }
    }
}

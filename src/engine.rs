use crate::ui::Studio;
use libloading::Library;
use std::{
    ffi::{CStr, CString, c_char, c_void},
    fs,
    os::windows::io::{FromRawHandle, OwnedHandle},
    path::PathBuf,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
const SDL: &str = "8B2FA39BB73EB72431AFE9DD3599D1E36CCB95973CDB9DBBA8450464CC6DA9D1";
const CORE: &str = "66DC370C9FB8700E84B969477FAC6850D13093BC52E3F652DB5CA6EE968539C0";
pub(crate) mod output;
// The embedded endpoint admits exactly one gamepad and rejects both HID
// keyboard and mouse. Native Steam keyboard and mouse output is independent.
pub(crate) const USB_KBM_CAPABLE: bool = false;
const MODES: [&str; 6] = ["xbox360", "dualshock4", "ns2pro", "dualsense", "dualsenseedge", "ns1pro"];
#[link(name = "crypt32")]
unsafe extern "system" {
    fn CryptHashCertificate2(
        algorithm: *const u16,
        flags: u32,
        reserved: *mut c_void,
        data: *const u8,
        size: u32,
        hash: *mut u8,
        length: *mut u32,
    ) -> i32;
}
pub fn verified(file: &str) -> Result<PathBuf, String> {
    let expected = match file {
        "GIH.Mapped.exe" => option_env!("GIH_MAPPED_SHA256").filter(|s| s.len()==64).ok_or("缺少已校验的映射输出组件")?,
        "GIH.Switch.exe" => option_env!("GIH_SWITCH_SHA256").filter(|s| s.len()==64).ok_or("此构建未包含已校验的恢复组件")?,
        "Engine/vcruntime140.dll" => {
            "79FFF492268D30DD8A9B0D36AD40F9FB1128FE9C94F3B1FB5059F31A38584055"
        }
        "Engine/vcruntime140_1.dll" => {
            "6355AE86DA8AA1AE02ABD22DEC90EF1CF84157EB208312380674DFE056912A47"
        }
        "Engine/sisrcore.dll" => CORE,
        "Engine/SDL3.dll" | "Engine/StudioPads.dll" => SDL,
        "Drivers/USBip-0.9.8.1-x64.exe" => {
            "38CAD6D4432B52D5BB9409D9AD03B72FDFFC4ADA4CD3A48FBECA1A2752A8518A"
        }
        "Drivers/HidHide-1.5.230-x64.exe" => {
            "F4BBBCB82E6258641B887C74BC81C4C5F66E4AA811808DFC304347687B7605F6"
        }
        _ => return Err("未知组件".into()),
    };
    let path = crate::root().join(file);
    let bytes = fs::read(&path).map_err(|e| format!("{file} {e}"))?;
    let mut digest = [0u8; 32];
    let mut len = 32;
    let alg: Vec<u16> = "SHA256\0".encode_utf16().collect();
    let n = u32::try_from(bytes.len()).map_err(|_| "文件过大")?;
    // All slices remain alive for this synchronous CryptoAPI call.
    if unsafe {
        CryptHashCertificate2(
            alg.as_ptr(),
            0,
            std::ptr::null_mut(),
            bytes.as_ptr(),
            n,
            digest.as_mut_ptr(),
            &mut len,
        )
    } == 0
        || len != 32
        || digest
            .iter()
            .map(|x| format!("{x:02X}"))
            .collect::<String>()
            != expected
    {
        return Err(format!("{file} 完整性检查失败"));
    }
    Ok(path)
}
pub fn library(file: &str) -> Result<&'static Library, String> {
    let path = verified(file)?;
    static CRT: OnceLock<Result<(), String>> = OnceLock::new();
    CRT.get_or_init(|| {
        for name in ["Engine/vcruntime140.dll", "Engine/vcruntime140_1.dll"] {
            let dll = unsafe { Library::new(verified(name)?) }.map_err(|e| e.to_string())?;
            std::mem::forget(dll);
        }
        Ok(())
    })
    .as_ref()
    .map_err(Clone::clone)?;
    // Keep native runtimes alive for process lifetime, including Go background threads.
    unsafe { Library::new(path) }
        .map(|l| &*Box::leak(Box::new(l)))
        .map_err(|e| e.to_string())
}
// Called synchronously on the relay's SDL thread. Never unwind into the Go runtime.
pub(crate) unsafe extern "C" fn verify_controller(path: *const c_char) -> i32 {
    if path.is_null() {
        return 0;
    }
    std::panic::catch_unwind(|| {
        // The relay owns this NUL-terminated string for the duration of this call.
        unsafe { CStr::from_ptr(path) }
            .to_str()
            .is_ok_and(crate::hid::verified_source)
    })
    .unwrap_or(false) as i32
}
#[test]
fn source_callback_rejects_invalid_paths() {
    unsafe {
        assert_eq!(verify_controller(std::ptr::null()), 0);
        assert_eq!(verify_controller(c"keyboard".as_ptr()), 0);
        assert_eq!(verify_controller(c"\xff".as_ptr()), 0);
    }
}
type Invoke = unsafe extern "C" fn(*const c_char) -> i32;
struct Api {
    run: unsafe extern "C" fn(*const c_char, Invoke) -> i32,
    stop: unsafe extern "C" fn(),
    active: unsafe extern "C" fn() -> i32,
    stage: unsafe extern "C" fn() -> i32,
    switch: Invoke,
    effects: unsafe extern "C" fn(*mut u8,i32)->i32,
    rumble: unsafe extern "C" fn()->u64,
    snapshot: unsafe extern "C" fn(*mut u8, i32) -> i32,
    completed: unsafe extern "C" fn() -> u64,
    read_output: unsafe extern "C" fn(*mut u8, i32, u64) -> i32,
    gordon_motion: unsafe extern "C" fn(u32,u32,u32),
    menu_release:unsafe extern "C" fn(u64,u32),
    bridge_paddles: unsafe extern "C" fn(u64,u8)->i32,
}
fn writable_engine_log() -> PathBuf {
    let candidates = [
        crate::root().join("engine.log"),
        crate::root().join("Data").join("engine.log"),
        std::env::temp_dir().join("SISR-Studio-engine.log"),
    ];
    for p in &candidates {
        if let Some(dir) = p.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if fs::OpenOptions::new().create(true).append(true).open(p).is_ok() {
            return p.clone();
        }
    }
    candidates[2].clone()
}

pub fn effects()->[u8;32]{
    let mut bytes=[0;32];
    if let Ok(api)=load() && unsafe{(api.effects)(bytes.as_mut_ptr(),32)}==1 {bytes} else {[0;32]}
}
pub fn rumble() -> u64 { load().map(|a|unsafe{(a.rumble)()}).unwrap_or(0) }
pub(crate) fn gordon_motion(words: [u32; 3]) {
    if let Some(Ok(api)) = API.get() {
        unsafe { (api.gordon_motion)(words[0],words[1],words[2]); }
    }
}
pub(crate) fn completed_writes() -> u64 {
    if let Some(Ok(api)) = API.get() { unsafe { (api.completed)() } } else { 0 }
}
static API: OnceLock<Result<Api, String>> = OnceLock::new();

// Do not load or initialize Go on an input worker. The paired DLL accepts
// scalar masks only for its current, verified Edge / Switch 2 Pro bridge.
pub(crate) fn bridge_paddles(epoch:u64,keys:u8) {
    if let Some(Ok(api))=API.get(){
        unsafe { (api.bridge_paddles)(epoch,keys); }
    }
}
pub(crate) fn menu_release(cursor:u64,key:u32){
    if let Some(Ok(api))=API.get(){unsafe{(api.menu_release)(cursor,key);}}
}
fn load() -> Result<&'static Api, String> {
    API.get_or_init(|| {
        library("Engine/SDL3.dll")?;
        let lib = library("Engine/sisrcore.dll")?;
        // Signatures match the shared-library exports in the Studio overlay.
        unsafe {
            Ok(Api {
                run: *lib
                    .get(b"SisrRunWithSourceCheck")
                    .map_err(|e| e.to_string())?,
                stop: *lib.get(b"SisrStop").map_err(|e| e.to_string())?,
                stage: *lib.get(b"SisrOutputStage").map_err(|e| e.to_string())?,
                active: *lib.get(b"SisrOutputActive").map_err(|e| e.to_string())?,
                switch: *lib.get(b"SisrSwitchOutput").map_err(|e| e.to_string())?,
                effects: *lib.get(b"StudioEffects").map_err(|e|e.to_string())?,
                rumble: *lib.get(b"StudioRumble").map_err(|e|e.to_string())?,
                snapshot: *lib.get(b"SisrSnapshot").map_err(|e| e.to_string())?,
                gordon_motion:*lib.get(b"StudioGordonMotion").map_err(|e|e.to_string())?,
                menu_release:*lib.get(b"StudioMenuRelease").map_err(|e|e.to_string())?,
                bridge_paddles:*lib.get(b"StudioBridgePaddles").map_err(|e|e.to_string())?,
                completed: *lib.get(b"StudioCompletedWrites").map_err(|e| e.to_string())?,
                read_output: *lib.get(b"StudioReadOutput").map_err(|e| e.to_string())?,
            })
        }
    })
    .as_ref()
    .map_err(Clone::clone)
}
pub fn probe() -> Result<(), String> {
    verified("Drivers/USBip-0.9.8.1-x64.exe")?;
    verified("Engine/StudioPads.dll")?;
    let api = load()?;
    if unsafe {
        (api.active)() != 0
            || (api.read_output)(std::ptr::null_mut(), 0, 0) != 0
            || (api.switch)(c"keyboard".as_ptr()) != -1
            || (api.switch)(c"mouse".as_ptr()) != -1
    } {
        return Err("手柄输出限制检查失败".into());
    }
    if let Err(error) = snapshot()
        && error != "offline"
    {
        return Err("状态数据异常".into());
    }
    Ok(())
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateEventW(
        attributes: *mut c_void,
        manual: i32,
        state: i32,
        name: *const u16,
    ) -> *mut c_void;
    fn GetLastError() -> u32;
}
// Hold the named event for the full lifetime of every FFI worker. Even a
// timed-out window shutdown cannot lend the next relay a delayed stop/switch.
struct Token {
    _event: OwnedHandle,
    cancelled: AtomicBool,
}
impl Token {
    fn take() -> Result<Self, String> {
        // Shared with earlier releases to prevent duplicate virtual outputs during upgrades.
        let key = "Local\\SteamInputStudio.Rust.Output";
        #[cfg(test)]
        let key = &format!(
            "{key}.test.{}.{:?}",
            std::process::id(),
            thread::current().id()
        );
        let name: Vec<u16> = key.encode_utf16().chain([0]).collect();
        // Atomic named event prevents two Rust instances opening the same virtual output.
        unsafe {
            let h = CreateEventW(std::ptr::null_mut(), 1, 0, name.as_ptr());
            if h.is_null() {
                return Err("暂时无法使用手柄输出".into());
            }
            let already_exists = GetLastError() == 183;
            // The event is non-null, uniquely owned and closed by OwnedHandle.
            let event = OwnedHandle::from_raw_handle(h);
            if already_exists {
                return Err("另一个应用窗口正在使用手柄输出，请先停止该窗口的输出".into());
            }
            Ok(Self {
                _event: event,
                cancelled: AtomicBool::new(false),
            })
        }
    }

    fn spawn<T: Send + 'static>(
        self: &Arc<Self>,
        name: &str,
        work: impl FnOnce(&Token) -> T + Send + 'static,
    ) -> Result<JoinHandle<T>, String> {
        let lease = Arc::clone(self);
        thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || work(&lease))
            .map_err(|e| format!("无法启动输出线程 {name} · {e}"))
    }
}
#[test]
fn exclusive() {
    let guard = Token::take().unwrap();
    assert!(Token::take().is_err());
    drop(guard);
    assert!(Token::take().is_ok());
}
#[derive(Default)]
pub struct Engine {
    run: Option<JoinHandle<i32>>,
    switch: Option<(i32,i32, JoinHandle<i32>)>,
    switch_started: Option<Instant>,
    queued_mode: Option<(i32, i32)>,
    stopping: bool,
    switch_failed: bool,
    // Include both sides of an unconfirmed switch. The UI already shows
    // the requested family and need not describe the last attached device.
    release_candidates: i32,
    last_stop: Option<std::time::Instant>,
    stop_warning_at: Option<Instant>,
    token: Option<Arc<Token>>,
    stop_task: Option<JoinHandle<()>>,
    recovery: Recovery,
    startup_stall: StartupWatchdog,
    restarting: bool,
}
// Retry initial/post-switch Engine sessions that stall below stage=4 when SDL
// enumerates Virtual Controller A while its HID descriptor is still settling.
#[derive(Clone, Copy, Default)]
struct StartupWatchdog {
    since: Option<std::time::Instant>,
    retries: u8,
}
impl StartupWatchdog {
    const MAX_RETRIES: u8 = 4;
    const TIMEOUT: std::time::Duration = std::time::Duration::from_millis(2600);

    fn observe(&mut self, now: std::time::Instant, stage: i32, eligible: bool) -> bool {
        if stage == 4 {
            *self = Self::default();
            return false;
        }
        if !eligible || self.retries >= Self::MAX_RETRIES {
            self.since = None;
            return false;
        }
        let start = *self.since.get_or_insert(now);
        if now.saturating_duration_since(start) < Self::TIMEOUT {
            return false;
        }
        self.since = None;
        self.retries += 1;
        true
    }
}

#[test]
fn startup_watchdog_recovers_initial_stage1_stalls_and_resets_at_stage4() {
    let mut wd = StartupWatchdog::default();
    let t0 = std::time::Instant::now();
    let ms = |m| t0 + std::time::Duration::from_millis(m);
    assert!(!wd.observe(ms(0), 1, true));
    assert!(!wd.observe(ms(2500), 1, true));
    assert!(wd.observe(ms(2650), 1, true));
    assert_eq!(wd.retries, 1);
    // Once stage=4 connects, retry counter resets cleanly for future mode switches.
    assert!(!wd.observe(ms(3200), 4, true));
    assert_eq!(wd.retries, 0);
    // Bounded to MAX_RETRIES when persistently stalled.
    let mut t = 4000u64;
    for expected in 1..=StartupWatchdog::MAX_RETRIES {
        assert!(!wd.observe(ms(t), 1, true));
        t += 2700;
        assert!(wd.observe(ms(t), 1, true));
        assert_eq!(wd.retries, expected);
        t += 100;
    }
    assert!(!wd.observe(ms(t), 1, true));
    assert!(!wd.observe(ms(t + 5000), 1, true));
}
// Retry a stalled SDL discovery once per verified loss. Never restart
// on an ordinary Steam slot change or while the physical USB pad is absent.
#[derive(Default)]
struct Recovery {
    armed: bool,
    since: Option<std::time::Instant>,
}
impl Recovery {
    fn due(&mut self, now: std::time::Instant, stage: i32, eligible: bool) -> bool {
        if stage == 4 { self.armed = true; }
        if !self.armed || stage != 1 || !eligible {
            self.since = None;
            return false;
        }
        if now.duration_since(*self.since.get_or_insert(now)).as_secs() < 5 {
            return false;
        }
        *self = Self::default();
        true
    }
}

#[test]
fn only_one_restart_after_stalled_replug() {
    let mut state = Recovery::default();
    let t = std::time::Instant::now();
    let at = |s| t + std::time::Duration::from_secs(s);
    for (s, stage, connected) in [(0,1,true),(7,1,true),(8,4,true),(9,2,true),(15,2,true),(16,1,false),(30,1,true),(34,1,true)] {
        assert!(!state.due(at(s), stage, connected));
    }
    assert!(state.due(at(35), 1, true));
    assert!(!state.due(at(36), 1, true));
    assert!(!state.due(at(50), 1, true));
}

#[cfg(test)]
mod snapshot_tests;
#[cfg(test)]
mod teardown_tests;

#[cfg(test)]
mod lifecycle_tests {
    use super::*;
    use std::{sync::mpsc, time::{Duration, Instant}};

    #[test]
    fn switch_interrupts_the_replug_timer() {
        let mut recovery = Recovery::default();
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        assert!(!recovery.due(at(0), 4, true));
        assert!(!recovery.due(at(1), 1, true));
        assert!(!recovery.due(at(5), 1, false));
        assert!(!recovery.due(at(13), 1, true));
        assert!(!recovery.due(at(17), 1, true));
        assert!(recovery.due(at(18), 1, true));
        assert!(!recovery.due(at(25), 1, true));
    }

    fn finished(task: &JoinHandle<i32>) {
        while !task.is_finished() {
            thread::yield_now();
        }
    }

    fn session(run: JoinHandle<i32>) -> Engine {
        Engine {
            run: Some(run),
            switch: None,
            switch_started: None,
            queued_mode: None,
            stopping: false,
            switch_failed: false,
            release_candidates: 0,
            last_stop: None,
            stop_warning_at: None,
            token: None,
            stop_task: None,
            recovery: Recovery::default(),
            startup_stall: StartupWatchdog::default(),
            restarting: false,
        }
    }

    #[test]
    fn switch_deadline_does_not_extend_on_new_clicks_or_discard_a_worker() {
        let (tx, rx) = mpsc::channel();
        let mut e = Engine::default();
        let t = Instant::now();
        e.switch_started = Some(t);
        e.switch = Some((1, 1, thread::spawn(move || rx.recv().unwrap())));
        assert!(!e.switch_overdue(t + Duration::from_millis(14999)));
        e.queued_mode = Some((2, 5));
        assert!(e.switch_overdue(t + Duration::from_secs(15)));
        e.stopping = true;
        e.cancel_pending();
        assert!(!e.switch_overdue(t + Duration::from_secs(30)));
        assert!(e.changing() && e.queued_mode.is_none());
        tx.send(1).unwrap();
        finished(&e.switch.as_ref().unwrap().2);
        assert_eq!(e.take_switch(true), None);
        assert!(!e.changing() && e.switch_started.is_none());
    }

    #[test]
    fn outstanding_sender_blocks_a_new_relay_session() {
        let (tx, rx) = mpsc::channel();
        let mut engine = session(thread::spawn(|| 1));
        engine.switch = Some((2, 2, thread::spawn(move || rx.recv().unwrap())));
        finished(engine.run.as_ref().unwrap());
        assert_eq!(engine.take_exit(), None);
        assert!(engine.changing());
        tx.send(-4).unwrap();
        finished(&engine.switch.as_ref().unwrap().2);
        assert_eq!(engine.take_switch(true), None);
        assert_eq!(engine.take_exit(), Some(1));
        assert!(!engine.changing());
    }

    #[test]
    fn a_concurrent_stop_does_not_hide_a_relay_failure() {
        for code in [1, 4, -99] {
            let mut engine = session(thread::spawn(move || code));
            engine.stopping = true;
            engine.restarting = true;
            finished(engine.run.as_ref().unwrap());
            assert_eq!(engine.take_exit(), Some(code));
            assert!(!engine.restarting);
        }
    }

    #[test]
    fn slow_stop_warns_once_without_yielding_the_session() {
        let (tx, rx) = mpsc::channel();
        let mut engine = session(thread::spawn(move || rx.recv().unwrap()));
        let deadline = Instant::now() + Duration::from_secs(3);
        engine.stopping = true;
        engine.stop_warning_at = Some(deadline);
        assert!(!engine.slow_stop_due(deadline - Duration::from_millis(1)));
        assert!(engine.slow_stop_due(deadline));
        assert!(!engine.slow_stop_due(deadline + Duration::from_secs(5)));
        assert_eq!(engine.take_exit(), None);
        assert!(engine.stopping && engine.run.is_some());
        tx.send(0).unwrap();
        finished(engine.run.as_ref().unwrap());
        assert_eq!(engine.take_exit(), Some(0));
        assert!(engine.stop_warning_at.is_none() && !engine.stopping);
    }

    #[test]
    fn only_a_live_session_accepts_mode_results() {
        let (tx, rx) = mpsc::channel();
        let mut engine = session(thread::spawn(move || rx.recv().unwrap()));
        for stopping in [false, true] {
            engine.stopping = stopping;
            for result in [-4, 0, 1] {
                engine.switch = Some((1, 4, thread::spawn(move || result)));
                finished(&engine.switch.as_ref().unwrap().2);
                assert_eq!(engine.take_switch(true), (!stopping).then_some((1, 4, result)));
                assert!(!engine.changing());
            }
        }
        tx.send(0).unwrap();
        finished(engine.run.as_ref().unwrap());
        assert_eq!(engine.take_exit(), Some(0));
    }
}

pub fn steam_session() -> bool {
    ["SteamAppId", "SteamGameId"].iter().any(|k| {
        std::env::var(k)
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .is_some_and(|v| v > 0)
    })
}
fn stop_due(last: &mut Option<std::time::Instant>, now: std::time::Instant) -> bool {
    if last.is_some_and(|t| now.duration_since(t).as_millis() < 400) {
        return false;
    }
    *last = Some(now);
    true
}

#[test]
fn stop_retries_are_bounded() {
    let start = std::time::Instant::now();
    let mut last = None;
    for i in 0..100 {
        let now = start + std::time::Duration::from_millis(i * 40);
        assert_eq!(stop_due(&mut last, now), i % 10 == 0);
    }
}

fn release_confirmed(mask: i32, connected: Option<&[i32]>) -> bool {
    mask == 0 || connected.is_some_and(|models| {
        models.iter().all(|&id| (0..MODES.len() as i32).contains(&id) && mask & (1 << id) == 0)
    })
}

/// Only explicit user actions may clear a failed release. Never query PnP
/// in the rendering loop or for a normal pause/resume.
pub(crate) fn confirm_release_for_retry(w: &Studio) -> Result<(), String> {
    let mask = w.get_pending_release_mask();
    if mask == 0 {
        return Ok(());
    }
    if !release_confirmed(mask, crate::hid::windows_release_candidates(mask).as_deref()) {
        return Err("仍未确认上次虚拟手柄已释放，请检查设备连接后重试".into());
    }
    w.set_pending_release_mask(0);
    Ok(())
}

#[test]
fn a_failed_release_requires_an_explicit_absence_for_each_candidate() {
    assert!(release_confirmed(0, None));
    for prior in 0..6 {
        for next in 0..6 {
            let mask = (1 << prior) | (1 << next);
            assert!(!release_confirmed(mask, None));
            assert!(!release_confirmed(mask, Some(&[prior])));
            assert!(!release_confirmed(mask, Some(&[next])));
            assert!(!release_confirmed(mask, Some(&[prior, next])));
            assert!(!release_confirmed(mask, Some(&[-1])));
            assert!(release_confirmed(mask, Some(&[])));
            let foreign = (0..6).find(|i| *i != prior && *i != next).unwrap();
            assert!(release_confirmed(mask, Some(&[foreign])));
        }
    }
}

fn matches_output(device: i32, relay: i32, windows: Option<&[i32]>) -> bool {
    relay == device + 1 && windows == Some(&[device][..])
}

#[test]
fn switching_rejects_stale_duplicate_and_missing_devices() {
    assert!(matches_output(3,4,Some(&[3])));
    assert!(!matches_output(3,2,Some(&[3])));
    assert!(!matches_output(3,4,Some(&[1,3])));
    assert!(!matches_output(3,4,None));
    assert!(!matches_output(3,4,Some(&[])));
}

fn switch_verified(api: &'static Api, arg: CString, device: i32, lease: &Token) -> i32 {
    if lease.cancelled.load(Ordering::Acquire) {
        return -4;
    }
    let code = unsafe { (api.switch)(arg.as_ptr()) };
    if code < 0 {
        return code;
    }
    let start = std::time::Instant::now();
    let mut stable = 0;
    loop {
        if lease.cancelled.load(Ordering::Acquire) {
            return -4;
        }
        let relay = connected_virtual();
        if lease.cancelled.load(Ordering::Acquire) {
            return -4;
        }
        let windows = crate::hid::windows_outputs();
        if matches_output(device, relay, windows.as_deref()) {
            stable += 1;
            if stable == 2 {
                if !cfg!(test) {
                    crate::runtime_log::append(
                        &crate::root().join("Data/output-switch.log"),
                        &format!(
                            "target={device} relay={} windows={windows:?} result={code}",
                            relay - 1
                        ),
                    );
                }
                return code;
            }
        } else {
            stable = 0;
        }
        if start.elapsed() >= std::time::Duration::from_secs(3) {
            if !cfg!(test) {
                crate::runtime_log::append(
                    &crate::root().join("Data/output-switch.log"),
                    &format!(
                        "unconfirmed target={device} relay={} windows={windows:?} result={code}",
                        relay - 1
                    ),
                );
            }
            return -5;
        }
        thread::sleep(std::time::Duration::from_millis(100));
    }
}

impl Engine {
    fn cancel_pending(&mut self) {
        if let Some(token) = &self.token {
            token.cancelled.store(true, Ordering::Release);
        }
        if self.changing() {
            self.switch_failed = true;
            self.queued_mode = None;
        }
    }

    fn stop_idle(&mut self) -> bool {
        if self.stop_task.as_ref().is_some_and(|h| h.is_finished())
            && let Some(task) = self.stop_task.take()
        {
            let _ = task.join();
        }
        self.stop_task.is_none()
    }

    // SisrStop is a synchronous DLL call. Do not block the UI or the shutdown
    // deadline on the Go mutex. Only retry when the prior call has returned.
    fn poll_stop(&mut self) {
        if !self.stopping || !self.stop_idle() || self.run.as_ref().is_none_or(|r| r.is_finished())
        {
            return;
        }
        if let Some(token) = &self.token
            && stop_due(&mut self.last_stop, Instant::now())
            && let Ok(api) = load()
        {
            match token.spawn("relay-stop", move |_| unsafe { (api.stop)() }) {
                Ok(task) => self.stop_task = Some(task),
                Err(error) => log_shutdown(&error),
            }
        }
    }

    fn slow_stop_due(&mut self, now: Instant) -> bool {
        if self.stopping && self.stop_warning_at.is_some_and(|at| at <= now) {
            self.stop_warning_at = None;
            return true;
        }
        false
    }

    fn begin_stop(&mut self, w: &Studio) {
        self.stopping = true;
        self.stop_warning_at = Some(Instant::now() + Duration::from_secs(3));
        self.cancel_pending();
        w.set_stopping(true);
        w.set_output_stage(0);
        w.set_output_active(false);
        self.poll_stop();
    }

    fn request_auto_restart(&mut self, w: &Studio, status: &'static str) -> bool {
        if self.run.is_none() || self.stopping {
            return false;
        }
        self.restarting = true;
        self.begin_stop(w);
        w.set_status(status.into());
        true
    }

    pub fn toggle(&mut self, w: &Studio) -> Result<(), String> {
        self.restarting = false;
        self.recovery = Recovery::default();
        self.startup_stall = StartupWatchdog::default();
        if self.run.is_some() {
            if self.stopping {
                return Ok(());
            }
            self.begin_stop(w);
            w.set_status("正在停止输出".into());
            return Ok(());
        }
        if w.get_pending_release_mask() != 0 {
            return Err("上次虚拟手柄释放未确认，请点击开启输出重试".into());
        }
        if crate::hid::switcher::blocks_output() {
            return Err("WinUSB 使用独立的本地布局输出。要由 Steam 执行映射，请先恢复 HID。".into());
        }
        if w.get_game_mode() {
            return Err("Steam 游戏模式使用 Steam 原生映射。如需虚拟输出手柄，请切换至全局模式。".into());
        }
        if !["SteamAppId", "SteamGameId"]
            .iter()
            .any(|k| std::env::var(k).is_ok_and(|v| !v.is_empty()))
        {
            return Err("请先通过 Steam 启动本应用，再开启手柄输出。".into());
        }
        crate::desktop::require_usbip()?;
        let token = Arc::new(Token::take()?);
        if std::net::TcpStream::connect_timeout(
            &"127.0.0.1:1900".parse().unwrap(),
            std::time::Duration::from_millis(150),
        )
        .is_ok()
        {
            return Err("手柄输出端口已被占用，请关闭其他正在提供手柄输出的程序后重试。".into());
        }
        let api = load()?;
        let saved = w.get_paused_device();
        let device = if crate::ps::family_of(saved) == Some(w.get_mode()) {
            saved
        } else {
            crate::ps::wanted(w.get_mode())
        };
        let mode = MODES.get(device as usize).ok_or("未知手柄")?;
        let args = serde_json::json!([
            format!("--default-controller-type={mode}"),
            format!("--gyro-passthrough={}", w.get_passthrough()),
            "--touchpad-passthrough=true",
            "--back-button-passthrough=true",
            "--allow-steam-desktop-layout=false",
            "--immediate-sensor-updates=true",
            format!("--keyboard-mouse-emulation={}", crate::desktop::kbm_enabled()),
            "--no-steam=false",
            "--api.listen-address=127.0.0.1:1900",
            "--update-notify=none",
            format!("--log.file={}", writable_engine_log().display())
        ]);
        let json = CString::new(args.to_string()).map_err(|e| e.to_string())?;
        let run = token.spawn("relay-run", move |lease| {
            if lease.cancelled.load(Ordering::Acquire) {
                return 0;
            }
            unsafe { (api.run)(json.as_ptr(), verify_controller) }
        })?;
        self.token = Some(token);
        self.run = Some(run);
        self.release_candidates = 1 << device;
        self.switch_failed = false;
        crate::ps::commit(device);
        w.set_paused_device(-1);
        w.set_running(true);
        w.set_status("正在等待 Steam 手柄映射".into());
        Ok(())
    }
    pub fn failed_switch(&self) -> bool { self.switch_failed }
    pub fn changing(&self) -> bool { self.switch.is_some() || self.queued_mode.is_some() }
    pub fn mode(&mut self, w: &Studio, i: i32) -> Result<(), String> {
        let device = crate::ps::target(i, w.get_game_mode());
        MODES.get(device as usize).ok_or("未知手柄")?;
        if self.stopping || self.run.as_ref().is_some_and(|t| t.is_finished()) {
            self.queued_mode = None;
            return Err("输出正在停止，请稍后再切换".into());
        }
        self.switch_failed = false;
        // Optimistic 0ms UI update so rapid mode clicks feel instantaneous.
        w.set_mode(i);
        if self.run.is_none() {
            self.queued_mode = None;
            crate::ps::commit(device);
            return Ok(());
        }
        if self.switch.is_some() {
            // Latest-wins coalescing: queue the newest target while in-flight FFI finishes.
            self.queued_mode = Some((i, device));
            w.set_status("正在切换输出".into());
            return Ok(());
        }
        if let Err(e) = self.start_switch(i, device) {
            self.switch_failed = true;
            return Err(e);
        }
        w.set_status("正在切换输出".into());
        Ok(())
    }

    fn start_switch(&mut self, family: i32, device: i32) -> Result<(), String> {
        let api = load()?;
        let name = MODES.get(device as usize).ok_or("未知手柄")?;
        let arg = CString::new(*name).map_err(|_| "未知手柄")?;
        let lease = self.token.as_ref().ok_or("输出会话已结束")?;
        let task = lease.spawn("relay-switch", move |token| {
            switch_verified(api, arg, device, token)
        })?;
        self.release_candidates |= 1 << device;
        self.switch_started = Some(Instant::now());
        self.switch = Some((family, device, task));
        Ok(())
    }

    // Relay teardown returns -4 to pending requests, the same code used by a
    // live session waiting for USB. Never apply a result from a closing run.
    fn take_switch(&mut self, accept: bool) -> Option<(i32, i32, i32)> {
        if !self
            .switch
            .as_ref()
            .is_some_and(|(_, _, t)| t.is_finished())
        {
            return None;
        }
        let (mode, device, task) = self.switch.take()?;
        self.switch_started = None;
        let result = task.join().unwrap_or(-99);
        if !accept || self.stopping || self.run.as_ref().is_none_or(|t| t.is_finished()) {
            self.queued_mode = None;
            self.switch_failed = true;
            return None;
        }
        Some((mode, device, result))
    }

    fn take_exit(&mut self) -> Option<i32> {
        // The Go request channel outlives each relay session. A sender can
        // wait up to two seconds for a receiver. Keep the run and its token
        // until that sender exits so the next session cannot accept it.
        if !self.stop_idle()
            || self.switch.is_some()
            || !self.run.as_ref().is_some_and(|t| t.is_finished())
        {
            return None;
        }
        let code = self.run.take()?.join().unwrap_or(-99);
        self.cancel_pending();
        self.token = None;
        self.last_stop = None;
        self.stop_warning_at = None;
        self.stopping = false;
        // The DLL already returns zero for a normal cancellation. A concurrent
        // stop must neither hide an error nor immediately restart after one.
        if code != 0 {
            self.restarting = false;
        }
        Some(code)
    }

    // 2 s queue + 8 s DLL reply + 3 s Windows verification, plus margin.
    fn switch_overdue(&self, now: Instant) -> bool {
        !self.stopping
            && self.switch.as_ref().is_some_and(|(_, _, task)| !task.is_finished())
            && self.switch_started.is_some_and(|t| now.saturating_duration_since(t) >= Duration::from_secs(15))
    }

    pub fn tick(&mut self, w: &Studio) {
        if self.switch_overdue(Instant::now()) {
            // Keep the old lease until both threads exit. Never detach a
            // stuck DLL call and start a second producer against the same bus.
            self.restarting = false;
            self.begin_stop(w);
            log_shutdown("output switch exceeded 15s; requested guarded stop");
            w.set_status("切换超时，正在安全释放虚拟手柄".into());
        }
        let exited = self.run.as_ref().is_some_and(|t| t.is_finished());
        if exited && self.switch.is_some() {
            self.cancel_pending();
            // The UI must wait, but an unexpected relay error is not a user stop.
            w.set_stopping(true);
        }
        if self.run.is_some() {
            let stage = if self.stopping || exited {
                0
            } else {
                load().map_or(0, |api| unsafe { (api.stage)() })
            };
            if stage != w.get_output_stage() {
                w.set_output_stage(stage);
            }
            // Always observe interruptions. A long switch or a pause must
            // not count towards five continuous seconds of missing input.
            let has_source = crate::hid::mapped::source_active() || w.get_physical_count() == 1;
            let base_eligible = !self.stopping
                && !exited
                && !w.get_game_mode()
                && !w.get_paused()
                && self.switch.is_none()
                && w.get_target_mode() < 0
                && !crate::hid::switcher::blocks_output()
                && !crate::hid::switcher::transitioning();
            let now = std::time::Instant::now();
            if self.recovery.due(now, stage, base_eligible && has_source)
                && self.request_auto_restart(w, "重新连接实体手柄，正在恢复原输出型号")
            {
                return;
            }
            if self.startup_stall.observe(
                now,
                stage,
                base_eligible && (crate::hid::mapped::source_active() || w.get_physical_count() > 0),
            ) && self.request_auto_restart(w, "正在重新绑定 Steam 虚拟手柄映射通道…")
            {
                return;
            }
            let active = stage == 4;
            let standby = crate::hid::mapped::source_bridge()
                && !crate::hid::winusb::physical_connected();
            if active != w.get_output_active() {
                w.set_output_active(active);
                if active {
                    if standby {
                        w.set_status("预备屏蔽与虚拟手柄已就绪，等待插入实体手柄".into());
                    } else {
                        w.set_status("虚拟手柄已连接，映射状态见简易布局下方".into());
                    }
                } else if !self.stopping && self.switch.is_none() {
                    w.set_status("已暂停输出，正在等待 Steam 手柄映射".into());
                }
            } else if active && crate::hid::mapped::source_bridge() {
                let cur = w.get_status();
                if !standby && cur == "预备屏蔽与虚拟手柄已就绪，等待插入实体手柄" {
                    w.set_status("虚拟手柄已连接，映射状态见简易布局下方".into());
                } else if standby && cur == "虚拟手柄已连接，映射状态见简易布局下方" {
                    w.set_status("预备屏蔽与虚拟手柄已就绪，等待插入实体手柄".into());
                }
            }
        }
        self.poll_stop();
        if let Some((i, device, result)) = self.take_switch(!w.get_game_mode() && !w.get_paused()) {
            self.switch_failed = !matches!(result,0|1);
            if !self.switch_failed {
                self.release_candidates = 1 << device;
                crate::ps::commit(device);
            }
            if let Some((qi, qdev)) = self.queued_mode.take() {
                match self.start_switch(qi, qdev) {
                    Ok(()) => {
                        w.set_mode(qi);
                        w.set_status("正在切换输出".into());
                    }
                    Err(e) => {
                        self.switch_failed = true;
                        w.set_status(e.into());
                    }
                }
            } else if result == 0 {
                w.set_mode(i);
                w.set_status("已选择手柄类型，正在等待 Steam 手柄映射".into())
            } else if result == 1 {
                w.set_mode(i);
                w.set_status("Windows 已识别目标虚拟手柄".into())
            } else {
                w.set_status(
                    format!("未能切换虚拟手柄，请检查设备连接后重试（错误代码 {result}）").into(),
                )
            }
        }
        if let Some(code) = self.take_exit() {
            w.set_stopping(false);
            w.set_output_stage(0);
            w.set_running(false);
            w.set_output_active(false);
            if std::mem::take(&mut self.restarting) && !w.get_game_mode() && !w.get_paused() {
                let preserved_stall = self.startup_stall;
                if let Err(err) = self.toggle(w) {
                    crate::notify(w, -1, format!("重新连接失败 · {err}"));
                }
                self.startup_stall = preserved_stall;
                return;
            }
            if code == 4 {
                w.set_pending_release_mask(self.release_candidates);
                w.set_paused(true);
                crate::notify(w, -1, "虚拟手柄释放失败，已暂停自动重启，请检查设备后点击开启输出重试");
            } else if code != 0 {
                crate::notify(
                    w,
                    -1,
                    format!("手柄输出异常退出（{code}），请查看程序目录中的 engine.log"),
                );
            } else {
                w.set_status("手柄输出已停止".into())
            }
        } else if self.slow_stop_due(Instant::now()) {
            crate::notify(w, 0, "仍在等待虚拟手柄释放，完成后可重新启动输出，也可关闭 Studio");
        }
    }

    fn drain(&mut self, budget: Duration) -> bool {
        let start = Instant::now();
        self.stopping = true;
        self.cancel_pending();
        loop {
            self.poll_stop();
            self.take_switch(false);
            self.take_exit();
            if self.run.is_none() && self.switch.is_none() && self.stop_task.is_none() {
                return true;
            }
            let remaining = budget.saturating_sub(start.elapsed());
            if remaining.is_zero() {
                return false;
            }
            thread::sleep(remaining.min(Duration::from_millis(40)));
        }
    }
}

fn log_shutdown(message: &str) {
    if !cfg!(test) {
        crate::runtime_log::append(&crate::root().join("Data/output-switch.log"), message);
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        if !self.drain(Duration::from_secs(4)) {
            log_shutdown(&format!(
                "relay shutdown unconfirmed: run={} switch={} stop={}",
                self.run.as_ref().is_some_and(|r| !r.is_finished()),
                self.switch
                    .as_ref()
                    .is_some_and(|(_, _, h)| !h.is_finished()),
                self.stop_task.as_ref().is_some_and(|h| !h.is_finished())
            ));
        }
    }
}

const SNAPSHOT_MAX: usize = 1024 * 1024;

// Shared library contract: zero is offline, negative is required capacity,
// positive is the exact JSON length. Keep the common case stack-only until
// parsing and never allocate from an unchecked signed return value.
fn read_snapshot(
    mut fill: impl FnMut(&mut [u8]) -> i32,
) -> Result<serde_json::Value, &'static str> {
    let mut small = [0; 8192];
    let mut large = Vec::new();
    for _ in 0..3 {
        let buf: &mut [u8] = if large.is_empty() {
            &mut small
        } else {
            &mut large
        };
        let n = fill(buf);
        if n == 0 {
            return Err("offline");
        }
        if n < 0 {
            let needed = n.unsigned_abs() as usize;
            if needed <= buf.len() || needed > SNAPSHOT_MAX {
                return Err("invalid");
            }
            large.resize(needed.next_power_of_two(), 0);
            continue;
        }
        let bytes = buf.get(..n as usize).ok_or("invalid")?;
        let data: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| "invalid")?;
        return data.is_object().then_some(data).ok_or("invalid");
    }
    Err("invalid")
}

fn snapshot() -> Result<serde_json::Value, &'static str> {
    let api = load().map_err(|_| "unavailable")?;
    // SisrSnapshot copies synchronously and never retains the caller's buffer.
    read_snapshot(|buf| unsafe { (api.snapshot)(buf.as_mut_ptr(), buf.len() as i32) })
}

// One-based MODES ID, zero for no unique, open VIIPER device. Neither
// Steam's own virtual slot nor the configured output is connection evidence.
fn observed_virtual(data: &serde_json::Value) -> i32 {
    if let Some(usb) = data.get("USBModel") {
        // Only a legacy snapshot with no USBModel field can use the SDL pair.
        let Some(model) = usb.as_str() else { return 0 };
        return MODES
            .iter()
            .position(|known| *known == model)
            .map_or(0, |i| i as i32 + 1);
    }
    let Some(devices) = data["Devices"].as_array() else {
        return 0;
    };
    let mut open = devices
        .iter()
        .map(|d| &d["viiper_device"])
        .filter(|v| !v.is_null());
    let Some(device) = open.next() else { return 0 };
    if open.next().is_some() {
        return 0;
    }
    device["type"]
        .as_str()
        .and_then(|name| {
            MODES
                .iter()
                .position(|known| known.eq_ignore_ascii_case(name))
        })
        .map_or(0, |index| index as i32 + 1)
}

// SisrSnapshot can wait up to 200 ms. Only call from a worker.
pub(crate) fn connected_virtual() -> i32 {
    snapshot().map_or(0, |data| observed_virtual(&data))
}

#[test]
fn virtual_model_uses_one_open_relay_device_only() {
    use serde_json::json;
    for (i, mode) in MODES.iter().enumerate() {
        assert_eq!(observed_virtual(&json!({"USBModel":mode,"Devices":[]})), i as i32 + 1);
        let data = json!({"Devices":[{"steam_virtual_device":{"type":"xbox360"}},{"viiper_device":{"type":mode}}]});
        assert_eq!(observed_virtual(&data), i as i32 + 1);
    }
    for rows in [
        json!([]),
        json!([{"real_device":{"type":"dualshock4"},"steam_virtual_device":{"type":"xbox360"}}]),
        json!([{"viiper_device":{"type":"unknown"}}]),
        json!([{"viiper_device":{"type":"dualshock4"}},{"viiper_device":{"type":"dualsense"}}]),
    ] {
        assert_eq!(observed_virtual(&json!({"Devices":rows})), 0);
    }
}

pub fn summary() -> String {
    let data = match snapshot() {
        Ok(data) => data,
        Err(error) => return error.into(),
    };
    let Some(devs) = data["Devices"].as_array() else {
        return "no devices".into();
    };
    let count = |key: &str| devs.iter().filter(|d| !d[key].is_null()).count();
    let types = devs
        .iter()
        .filter_map(|d| d["viiper_device"]["type"].as_str())
        .collect::<Vec<_>>();
    format!(
        "physical={} steam={} virtual={} type={}",
        count("real_device"),
        count("steam_virtual_device"),
        count("viiper_device"),
        types.join(",")
    )
}

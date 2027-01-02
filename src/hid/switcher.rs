//! Explicit device switching. Only a verified, separate recovery app can change drivers.
use std::{
    fs::OpenOptions,
    os::windows::{
        ffi::OsStrExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::SeqCst},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::{GetExitCodeProcess, WaitForSingleObject},
    UI::Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
};

type Res<T> = Result<T, String>;

static RELEASED: AtomicBool = AtomicBool::new(false);
static SHIELD_PREF: Mutex<Option<ShieldMode>> = Mutex::new(None);
/// Active session mode: 0 = None, 1 = GIH (WinUSB + Virtual A + HidHide), 2 = HidHide with native Steam input.
static ACTIVE_MODE: AtomicU8 = AtomicU8::new(0);
static TAKING: AtomicBool = AtomicBool::new(false);
static STARTING: AtomicBool = AtomicBool::new(false);
static RESTORING: AtomicBool = AtomicBool::new(false);
static CLOSING: AtomicBool = AtomicBool::new(false);
static TRANSITIONING: AtomicBool = AtomicBool::new(false);
// Separate from TRANSITIONING so a failed rollback can be retried, but output
// cannot restart while the state of the driver or the cloak is unknown.
static RECOVERY_PENDING: AtomicBool = AtomicBool::new(false);
static TRANSITION_ID: AtomicU64 = AtomicU64::new(0);
static TAKE_LAUNCH_AT: Mutex<Option<Instant>> = Mutex::new(None);
static OP_LOCK: Mutex<()> = Mutex::new(());
// Admission is only held for flag changes. OP_LOCK spans a legacy HID lease.
static ADMISSION: Mutex<()> = Mutex::new(());
static ACTIVE_LEASE: Mutex<Option<thread::JoinHandle<Option<u32>>>> = Mutex::new(None);
static TRANSITION_RESULT: Mutex<Option<Res<ShieldMode>>> = Mutex::new(None);
static RESTORE_RESULT: Mutex<Option<Res<()>>> = Mutex::new(None);
static READER: Mutex<()> = Mutex::new(());
static NOTE: Mutex<Option<(Instant, String)>> = Mutex::new(None);
pub(super) static STEAM_READY: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShieldMode {
    None,
    Gih,
    HidHide,
}

impl ShieldMode {
    pub(crate) fn uses_relay(self) -> bool {
        self == Self::Gih
    }
    fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Gih => "gih",
            Self::HidHide => "hidhide",
        }
    }
    fn from_json(v: &serde_json::Value) -> Option<Self> {
        if let Some(s) = v.get("ShieldMode").and_then(|x| x.as_str()) {
            return match s.trim().to_ascii_lowercase().as_str() {
                "none" | "off" => Some(Self::None),
                "hidhide" => Some(Self::HidHide),
                "gih" => Some(Self::Gih),
                _ => None,
            };
        }
        v.get("GihShieldEnabled").and_then(|b| b.as_bool()).map(|on| {
            if on { Self::Gih } else { Self::None }
        })
    }
}

fn shield_install(dir: &std::path::Path) -> std::io::Result<Option<String>> {
    match std::fs::read_to_string(dir.join("shield-reset.id")) {
        Ok(value) if !value.is_empty() => Ok(Some(value)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
        _ => Err(std::io::Error::other("屏蔽设置标识无效")),
    }
}

fn saved_mode(prefs: &serde_json::Value, install: Option<&str>) -> ShieldMode {
    if prefs["ShieldInstall"].as_str() != install {
        return ShieldMode::None;
    }
    ShieldMode::from_json(prefs).unwrap_or(ShieldMode::None)
}

pub fn shield_mode() -> ShieldMode {
    let mut guard = SHIELD_PREF.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(m) = *guard {
        return m;
    }
    let mode = shield_install(&crate::root().join("Data"))
        .map(|id| saved_mode(&crate::desktop::prefs(), id.as_deref()))
        .unwrap_or(ShieldMode::None);
    *guard = Some(mode);
    mode
}

fn save_shield_mode(dir: &std::path::Path, mode: ShieldMode) -> Res<()> {
    let install = shield_install(dir).map_err(|e| e.to_string())?;
    crate::desktop::update_settings(dir, |j| {
        if let Some(id) = install {
            j["ShieldInstall"] = id.into();
        } else if let Some(obj) = j.as_object_mut() {
            obj.remove("ShieldInstall");
        }
        j["ShieldMode"] = mode.as_str().into();
        j["GihShieldEnabled"] = (mode != ShieldMode::None).into();
    })
}

pub fn set_shield_mode(mode: ShieldMode) -> Res<()> {
    let mut guard = SHIELD_PREF.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(mode);
    save_shield_mode(&crate::root().join("Data"), mode)
}

pub fn shield_pref_enabled() -> bool {
    shield_mode() != ShieldMode::None
}

pub fn active_shield_mode() -> ShieldMode {
    match ACTIVE_MODE.load(SeqCst) {
        1 => ShieldMode::Gih,
        2 => ShieldMode::HidHide,
        _ => ShieldMode::None,
    }
}

pub fn is_hidhide_only() -> bool {
    ACTIVE_MODE.load(SeqCst) == 2
}

pub fn taking() -> bool {
    TAKING.load(SeqCst)
}

pub fn restoring() -> bool {
    RESTORING.load(SeqCst) || CLOSING.load(SeqCst)
}

pub fn transitioning() -> bool {
    TRANSITIONING.load(SeqCst)
        || restoring()
        || (taking() && !recovery_pending()
            && !(super::mapped::source_bridge() && super::winusb::output_ready()))
}

pub fn take_transition_result() -> Option<Res<ShieldMode>> {
    TRANSITION_RESULT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
}

pub fn released() {
    RELEASED.store(true, SeqCst);
}

fn take_launch_elapsed_ms() -> u128 {
    TAKE_LAUNCH_AT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .map_or(u128::MAX, |t| t.elapsed().as_millis())
}

fn suspend_hid_state(
    is_restoring: bool,
    is_taking: bool,
    is_starting: bool,
    is_released: bool,
    mapped_started: bool,
    is_source_bridge: bool,
    hidhide_only: bool,
    winusb_attached: bool,
    has_usb_pad: bool,
    launch_elapsed_ms: u128,
) -> bool {
    if is_restoring {
        return true;
    }
    if !is_taking {
        return false;
    }
    // Check STARTING / RELEASED before mapped_started so probe_source_hid_id()
    // cannot momentarily unsuspend SDL handles while probing Virtual Controller A.
    if is_starting || !is_released {
        return true;
    }
    if mapped_started {
        return false;
    }
    if !is_source_bridge {
        return !winusb_attached;
    }
    if hidhide_only {
        return false;
    }
    !winusb_attached && has_usb_pad && launch_elapsed_ms < 2500
}

pub fn suspend_hid() -> bool {
    suspend_hid_state(
        restoring(),
        taking(),
        STARTING.load(SeqCst),
        RELEASED.load(SeqCst),
        super::mapped::started(),
        super::mapped::source_bridge(),
        is_hidhide_only(),
        super::winusb::attached(),
        super::has_physical_usb_pad(),
        take_launch_elapsed_ms(),
    )
}

pub(super) fn adopt(layout: super::layout::Layout) {
    super::mapped::prepare(layout);
    TAKING.store(true, SeqCst);
}

fn note(s: impl Into<String>) {
    *NOTE.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), s.into()));
}

pub fn status() -> Option<String> {
    let guard = NOTE.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .as_ref()
        .filter(|(t, _)| t.elapsed() < Duration::from_secs(14))
        .map(|(_, s)| s.clone())
}

pub(super) fn reader_lock() -> Res<MutexGuard<'static, ()>> {
    let lock = READER.try_lock().map_err(|_| "上一轮读取尚未结束")?;
    if restoring() {
        return Err("正在恢复原生驱动".into());
    }
    Ok(lock)
}

pub fn recovery_pending() -> bool {
    RECOVERY_PENDING.load(SeqCst) || super::mapped::release_pending()
}

pub fn blocks_output() -> bool {
    if TRANSITIONING.load(SeqCst) || restoring() || recovery_pending() {
        return true;
    }
    if super::mapped::source_bridge() && super::winusb::output_ready() {
        return false;
    }
    TAKING.load(SeqCst) || super::winusb::attached()
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateEventW(
        sa: *mut std::ffi::c_void,
        manual: i32,
        initial: i32,
        name: *const u16,
    ) -> *mut std::ffi::c_void;
    fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> *mut std::ffi::c_void;
    fn SetEvent(event: *mut std::ffi::c_void) -> i32;
    fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
}

// Closing Studio is not a user request to take over other installations.
// The local stop event and the helper's parent-process wait both identify us.
pub fn finish_shutdown() {
    CLOSING.store(true, SeqCst);
    signal_stop(false);
    super::mapped::finish_shutdown();
}

fn signal_local_stop() {
    signal_stop(true);
}

fn signal_stop(include_global: bool) {
    const EVENT_MODIFY_STATE: u32 = 0x0002;
    for name in [
        format!(r"Local\SISR.GIH.Stop.{}", std::process::id()),
        r"Global\SISR.GIH.Switch.Stop.v1".to_string(),
    ] {
        if !include_global && name.starts_with("Global") {
            continue;
        }
        let wide_name = super::wide(&name);
        unsafe {
            let h = OpenEventW(EVENT_MODIFY_STATE, 0, wide_name.as_ptr());
            if !h.is_null() {
                let _ = SetEvent(h);
                let _ = CloseHandle(h);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cleanup { Keep, Forget, Reconnect, Automatic }

impl Cleanup {
    pub fn reconnect(self) -> bool { matches!(self, Self::Reconnect | Self::Automatic) }
    fn command(self) -> &'static str {
        match self {
            Self::Reconnect => "--reconnect",
            Self::Automatic => "--auto-reconnect",
            _ => "--restore",
        }
    }
}

#[test]
fn reconnect_is_explicit_and_never_part_of_uninstall_or_restore() {
    assert_eq!(Cleanup::Automatic.command(), "--auto-reconnect");
    assert_eq!(Cleanup::Reconnect.command(), "--reconnect");
    for mode in [Cleanup::Keep, Cleanup::Forget] {
        assert!(!mode.reconnect());
        assert_eq!(mode.command(), "--restore");
    }
    for target in [ShieldMode::Gih, ShieldMode::HidHide] {
        assert!(transition_to(target, Cleanup::Reconnect).is_err());
    }
}

pub fn recovery_candidate() -> bool {
    use std::os::windows::process::CommandExt;
    let path = crate::root().join("GIH.Switch.exe");
    let Ok(_pin) = OpenOptions::new().read(true).share_mode(1).open(path) else { return false };
    crate::engine::verified("GIH.Switch.exe").is_ok_and(|exe|
        std::process::Command::new(exe).arg("--probe-reconnect").creation_flags(0x08000000)
            .status().is_ok_and(|s| s.success()))
}

fn launch(take: bool, cloak_hid: Option<&str>, hidhide_only: bool) -> Res<OwnedHandle> {
    launch_with_cleanup(take, cloak_hid, hidhide_only, Cleanup::Keep)
}

fn launch_with_cleanup(take: bool, cloak_hid: Option<&str>, hidhide_only: bool, cleanup: Cleanup) -> Res<OwnedHandle> {
    let path = crate::root().join("GIH.Switch.exe");
    // Keep the verified file locked against replacement until ShellExecute completes.
    let _pin = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&path)
        .map_err(|e| format!("无法打开恢复组件 · {e}"))?;
    let verified = crate::engine::verified("GIH.Switch.exe")?;
    let image: Vec<_> = verified.as_os_str().encode_wide().chain([0]).collect();
    let args = if take {
        let mut cmd = format!("--take {}", std::process::id());
        if hidhide_only || cloak_hid.is_some() {
            cmd.push_str(" --confirm-shield");
        }
        let known_path = super::known_devices_path();
        if let Some(ks) = known_path.to_str() {
            cmd.push_str(&format!(" --known-devices \"{ks}\""));
        }
        if hidhide_only {
            cmd.push_str(" --hidhide-only --allow-unplugged");
            // Native HidHide needs the same physical device visible to both
            // Steam Input and Studio. Never add the mapping helper here.
            for app in super::session::applications()? {
                cmd.push_str(&format!(" --allow-exe \"{app}\""));
            }
        } else {
            if cloak_hid.is_some()
                || (!super::has_physical_usb_pad() && super::has_known_devices())
            {
                cmd.push_str(" --allow-unplugged");
            }
            if let Some(hid_id) = cloak_hid {
                let apps = super::session::applications()?;
                cmd.push_str(&format!(" --cloak-hid \"{hid_id}\""));
                for app in apps {
                    cmd.push_str(&format!(" --allow-exe \"{app}\""));
                }
                if let Ok(mapped) = crate::engine::verified("GIH.Mapped.exe")
                    && let Some(s) = mapped.to_str()
                {
                    cmd.push_str(&format!(" --allow-exe \"{s}\""));
                }
            }
        }
        cmd
    } else {
        cleanup.command().to_string()
    };
    // When Studio is already elevated (e.g. launched from Admin Steam), spawn directly
    // with CREATE_BREAKAWAY_FROM_JOB | CREATE_NO_WINDOW so force-killing Studio via
    // Steam "Stop" (Job Object kill) does NOT kill GIH.Switch.exe before it restores drivers.
    if !cleanup.reconnect() {
        use std::os::windows::process::CommandExt;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut cmd = std::process::Command::new(&verified);
        cmd.raw_arg(&args)
            .creation_flags(CREATE_BREAKAWAY_FROM_JOB | CREATE_NO_WINDOW);
        if let Ok(child) = cmd.spawn() {
            // Keep the original process handle. Re-opening by PID can race exit
            // and previously caused a second elevated launch on OpenProcess failure.
            return Ok(OwnedHandle::from(child));
        }
    }
    let args = super::wide(&args);
    let verb = super::wide("runas");
    let mut info = SHELLEXECUTEINFOW::default();
    info.cbSize = std::mem::size_of_val(&info) as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
    info.lpVerb = verb.as_ptr();
    info.lpFile = image.as_ptr();
    info.lpParameters = args.as_ptr();
    if unsafe { ShellExecuteExW(&mut info) } == 0 || info.hProcess.is_null() {
        return Err(format!(
            "未启动驱动管理程序 · {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(info.hProcess) })
}

fn confirmation() -> Res<OwnedHandle> {
    named_confirmation("Ready")
}

fn named_confirmation(stage: &str) -> Res<OwnedHandle> {
    let key = super::wide(&format!(r"Local\SISR.GIH.{stage}.{}", std::process::id()));
    let raw = unsafe { CreateEventW(std::ptr::null_mut(), 1, 0, key.as_ptr()) };
    let error = std::io::Error::last_os_error();
    if raw.is_null() {
        return Err(format!("无法创建采集确认事件 · {error}"));
    }
    let event = unsafe { OwnedHandle::from_raw_handle(raw) };
    if error.raw_os_error() == Some(183) {
        return Err("上次接管尚未结束".into());
    }
    Ok(event)
}

// A GIH hot-plug can change the relay PID. The privileged lease checks
// the USB ancestry of the requested device independently. Never forward input
// until it has confirmed this specific HID collection; cancel on shutdown.
pub(super) fn confirm_new_relay(hid_id: &str) -> Res<()> {
    let live = || taking() && !restoring() && !is_hidhide_only() && super::mapped::source_bridge();
    if !live() { return Err("中转已停止".into()) }
    let key=hid_id.to_ascii_uppercase().replace('\\', "#");
    let ack = named_confirmation(&format!("Relay-{key}"))?;
    let _request = named_confirmation("RelayPending")?;
    let start = Instant::now();
    while live() && start.elapsed() < Duration::from_secs(10) {
        super::signal_switcher_rescan();
        match unsafe { WaitForSingleObject(ack.as_raw_handle(), 350) } {
            WAIT_OBJECT_0 if live() => return Ok(()),
            WAIT_TIMEOUT => {}
            _ => break,
        }
    }
    Err("未确认新中转手柄的屏蔽状态，已暂停转发".into())
}

fn confirmation_with_retry() -> Res<OwnedHandle> {
    let mut tries = 0;
    loop {
        match confirmation() {
            Ok(ev) => return Ok(ev),
            Err(_) if tries < 30 => {
                tries += 1;
                thread::sleep(Duration::from_millis(25));
            }
            Err(e) => return Err(e),
        }
    }
}

fn result_message(code: u32) -> String {
    match code {
        1 => "设备或驱动检查失败，请确认仅连接一只受支持的实体 USB 手柄",
        2 => "未取得管理员权限，未切换驱动",
        3 if crate::driver_status::hidhide() != crate::driver_status::State::Ready =>
            "HidHide 未就绪，请先到「组件管理」安装 HidHide",
        3 => "无法确认已恢复，请接回原端口并单独运行 GIH.Switch.exe",
        4 => "另一个驱动切换任务正在运行",
        12 => "无法确认手柄重连。请检查 USB 连接，必要时重新插拔手柄。",
        13 => "已自动重连手柄，本次改用原生直连",
        5 => "20 秒内未收到有效报告，已回退到原生 HID",
        6 => "已取消驱动切换",
        7 => "Windows 要求重启才能切换驱动，已恢复原生 HID。请先关闭占用手柄的程序再重试",
        _ => "无法确认驱动状态，请重新检测",
    }
    .into()
}

// A legacy mapper waits for Stop while it owns the operation lock. Waiting
// for the lock *before* sending Stop leaves both parties blocked indefinitely.
// A newly launched helper may not have created its stop event at the first try.
fn transition_guard(
    lock: &Mutex<()>,
    limit: Duration,
    mut stop: impl FnMut(),
) -> Res<MutexGuard<'_, ()>> {
    let start = Instant::now();
    loop {
        match lock.try_lock() {
            Ok(guard) => return Ok(guard),
            Err(std::sync::TryLockError::Poisoned(e)) => return Ok(e.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => {
                stop();
                if start.elapsed() >= limit {
                    return Err("上一轮接管尚未退出，未启动新模式，请稍后重试恢复".into());
                }
                thread::sleep(Duration::from_millis(25));
            }
        }
    }
}

fn wait_for_restore_child(child: OwnedHandle) -> Res<()> {
    let start = Instant::now();
    loop {
        if start.elapsed() > Duration::from_secs(90) {
            return Err("恢复助手仍在运行，尚未确认设备恢复，请稍后重试".into());
        }
        match unsafe { WaitForSingleObject(child.as_raw_handle(), 25) } {
            WAIT_TIMEOUT => continue,
            WAIT_OBJECT_0 => break,
            _ => return Err("无法确认驱动恢复结果，请重新检测".into()),
        }
    }
    let mut code = 0u32;
    if unsafe { GetExitCodeProcess(child.as_raw_handle(), &mut code) } == 0 || code != 0 {
        return Err(result_message(code));
    }
    if super::winusb::attached() {
        return Err("仍检测到 WinUSB 接口，请核查设备并重试恢复".into());
    }
    Ok(())
}

/// Deterministic clean-slate teardown & cache scrub executed before every mode transition.
fn scrub_clean_slate(require_explicit_restore_when_no_lease: bool, retry: bool, cleanup: Cleanup) -> Res<()> {
    RESTORING.store(true, SeqCst);
    note("正在后台清理旧屏蔽与缓存…");
    super::mapped::disable_source_bridge();
    super::winusb::clear_state();

    // Allow the 16ms UI timer to drop `Pads` / `Direct` cleanly; bound wait for headless CLI/tests.
    let release_deadline = Instant::now() + Duration::from_millis(1200);
    while !RELEASED.load(SeqCst) && Instant::now() < release_deadline {
        thread::sleep(Duration::from_millis(20));
    }

    // Acquire READER lock to guarantee `consume` / `consume_hidhide` and `Stream` have exited.
    let reader_guard = {
        let start = Instant::now();
        let mut interrupted = false;
        loop {
            if let Ok(g) = READER.try_lock() {
                break g;
            }
            if !interrupted && start.elapsed() >= Duration::from_secs(6) {
                super::mapped::interrupt_owned_output();
                interrupted = true;
            }
            if start.elapsed() >= Duration::from_secs(12) {
                signal_local_stop();
                return Err("读取线程尚未停止，请稍后重试".into());
            }
            thread::sleep(Duration::from_millis(25));
        }
    };

    // Keep restoring physical devices even if the virtual output failed
    // to detach. Only a subsequent confirmed retry may start another lease.
    let output_result = super::mapped::confirm_release(retry);

    let gih_result = if super::gih::active() { super::gih::stop() } else { Ok(()) };

    // Signal active `GIH.Switch.exe` lease to run its clean-slate `finally` teardown & join watcher.
    signal_local_stop();
    let prev_lease = ACTIVE_LEASE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    let had_lease = prev_lease.is_some();
    let lease_exit = if let Some(handle) = prev_lease {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !handle.is_finished() {
            if Instant::now() >= deadline {
                // Keep the watcher for a subsequent recovery attempt.
                *ACTIVE_LEASE.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle);
                return Err("旧屏蔽助手尚未完成恢复，未启动新模式".into());
            }
            signal_local_stop();
            thread::sleep(Duration::from_millis(50));
        }
        handle.join().ok().flatten()
    } else { None };

    // Run explicit elevated `GIH.Switch.exe --restore` if no live lease cleanly tore down
    // (when targeting `取消屏蔽`) or if any WinUSB device remains attached.
    let need_explicit_restore = ((require_explicit_restore_when_no_lease || had_lease)
        && lease_exit != Some(0))
        || super::winusb::attached();
    // Driver rollback is mandatory even if the output lease could not be
    // released. Only touch a port after both owners have actually stopped.
    let cleanup = if output_result.is_ok() && gih_result.is_ok() && !CLOSING.load(SeqCst) {
        cleanup
    } else { Cleanup::Keep };
    if need_explicit_restore || cleanup.reconnect() {
        note("正在后台恢复原生驱动和原有 HidHide 规则…");
        if cleanup.reconnect() { note("正在重新连接 USB 手柄，请勿拔线…"); }
        let child = launch_with_cleanup(false, None, false, cleanup)?;
        wait_for_restore_child(child)?;
    }

    // Purge in-memory and on-disk source caches so subsequent port-1 probing is deterministic.
    super::mapped::scrub_runtime(true);
    super::winusb::clear_state();
    ACTIVE_MODE.store(0, SeqCst);
    STARTING.store(false, SeqCst);
    TAKING.store(false, SeqCst);
    *TAKE_LAUNCH_AT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    drop(reader_guard);
    gih_result.map_err(|e| format!("GIH 限制未确认解除 · {e}"))?;
    output_result
}

// A port cycle can publish a replacement IG_nn before Steam recreates its
// mapped XInput slot. Opening SDL in that interval leaves only raw handles.
// Debounce the selected USB collection on the worker, never the UI thread.
fn stable_xusb(last: &mut Option<(String, Instant)>, current: Option<String>, now: Instant) -> bool {
    let Some(id) = current else { *last = None; return false };
    if let Some((previous, since)) = last && *previous == id {
        return now.duration_since(*since) >= Duration::from_secs(3);
    }
    *last = Some((id, now));
    false
}

fn settle_native_xusb(parent: &str) {
    note("正在等待 Xbox 手柄重新连接到 Steam…");
    let start = Instant::now();
    let mut last = None;
    while start.elapsed() < Duration::from_secs(7) && !CLOSING.load(SeqCst) {
        let current = super::checked_pads().and_then(|pads| {
            let mut ids = pads.into_iter().filter_map(|(id, _)| {
                (super::xinput_parent(&id).as_deref() == Some(parent)).then_some(id)
            });
            let id = ids.next()?;
            ids.next().is_none().then_some(id)
        });
        if stable_xusb(&mut last, current, Instant::now()) { break; }
        thread::sleep(Duration::from_millis(150));
    }
    super::nudge_scan();
}

#[test]
fn xusb_settle_restarts_after_disappearance_and_renumbering() {
    let mut last = None;
    let start = Instant::now();
    let mut check = |id: Option<&str>, seconds| stable_xusb(&mut last, id.map(String::from), start + Duration::from_secs(seconds));
    assert!(!check(Some("IG_01"), 0));
    assert!(!check(None, 2));
    assert!(!check(Some("IG_01"), 3));
    assert!(!check(Some("IG_02"), 5));
    assert!(!check(Some("IG_02"), 7));
    assert!(check(Some("IG_02"), 8));
}

fn execute_transition(seq: u64, target: ShieldMode, cleanup: Cleanup) -> Res<ShieldMode> {
    let retry = RECOVERY_PENDING.swap(true, SeqCst) || super::mapped::release_pending();
    let _op_guard = transition_guard(&OP_LOCK, Duration::from_secs(60), signal_local_stop)?;
    let xbox_parent = crate::physical::selected_xinput_parent();
    scrub_clean_slate(retry || target == ShieldMode::None, retry, cleanup)?;
    if CLOSING.load(SeqCst) {
        return Err("应用正在退出，已取消启动手柄输出".into());
    }
    RECOVERY_PENDING.store(false, SeqCst);
    STEAM_READY.store(false, SeqCst);
    if cleanup == Cleanup::Forget {
        super::clear_known_devices()?;
    }

    if target == ShieldMode::None {
        if let Some(parent) = xbox_parent.as_deref() {
            settle_native_xusb(parent);
        } else {
            thread::sleep(Duration::from_millis(350));
        }
        note(if cleanup.reconnect() { "USB 手柄已重连，当前使用原生直连" }
             else { "已清理旧屏蔽与缓存，当前使用原生 HID 直连" });
        super::nudge_scan();
        return Ok(ShieldMode::None);
    }

    // Device removal may have completed while the old output was draining.
    // Never cloak the native controller without a live virtual bus.
    crate::desktop::require_usbip()?;
    if super::winusb::input_stopped() {
        return Err("映射已暂停，请先开启映射再启用屏蔽。".into());
    }
    crate::engine::verified("GIH.Switch.exe")?;
    let hidhide_only = target == ShieldMode::HidHide;
    ACTIVE_MODE.store(if hidhide_only { 2 } else { 1 }, SeqCst);
    // TAKING owns the HID reader and blocks native output. A HidHide
    // lease is tracked by ACTIVE_MODE and ACTIVE_LEASE only.
    let mut wait_bus = false;
    if target.uses_relay() {
        crate::engine::verified("GIH.Mapped.exe")?;
        wait_bus = super::mapped::prime_source();
        super::mapped::enable_source_bridge();
        STARTING.store(true, SeqCst);
        TAKING.store(true, SeqCst);
    }
    // Keep STARTING=true before clearing RESTORING so suspend_hid() stays continuously true.
    RESTORING.store(false, SeqCst);

    let cloak_hid = if !hidhide_only {
        note("正在应用新模式：探测中转手柄实例…");
        let id = super::mapped::probe_source_hid_id()?;
        super::mapped::set_expected_cloak_id(Some(&id));
        Some(id)
    } else {
        super::mapped::set_expected_cloak_id(None);
        None
    };

    let event = confirmation_with_retry()?;
    let applied = named_confirmation("Applied")?;
    note(if hidhide_only {
        "正在应用 HidHide 屏蔽 · Steam 直连…"
    } else {
        "正在应用新模式：GIH WinUSB 截流 + 中转手柄 + HidHide…"
    });
    let child = launch(true, cloak_hid.as_deref(), hidhide_only)?;
    RECOVERY_PENDING.store(true, SeqCst);
    // XUSB and Switch Pro may keep the PnP lock through driver installation and a USB port
    // cycle. Do not start a standby USB/IP import while that lock is held.
    // Keep the worker interruptible and retain the normal unplugged fallback.
    if wait_bus {
        note("正在等待 USB 手柄切换到 WinUSB…");
        let start = Instant::now();
        let mut stable = None;
        while start.elapsed() < Duration::from_secs(12) && !CLOSING.load(SeqCst) {
            if unsafe { WaitForSingleObject(child.as_raw_handle(), 100) } != WAIT_TIMEOUT {
                break;
            }
            if super::winusb::single_verified_interface() {
                if stable.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(400) {
                    break;
                }
            } else {
                stable = None;
            }
        }
    }
    *TAKE_LAUNCH_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    STARTING.store(false, SeqCst);
    super::nudge_scan();

    let result = wait_for_shield(&child, &event, &applied, Duration::from_secs(90), || {
        hidhide_only || STEAM_READY.load(SeqCst) || super::winusb::output_ready_live()
    });
    let armed = result.is_ok();
    if !armed {
        if unsafe { WaitForSingleObject(child.as_raw_handle(), 0) } == WAIT_OBJECT_0 {
            // These exits either did not touch the driver or explicitly rolled back.
            if matches!(exit_code(&child), Some(0 | 2 | 5 | 6 | 7)) {
                RECOVERY_PENDING.store(false, SeqCst);
            }
            if exit_code(&child) == Some(13) {
                super::mapped::set_expected_cloak_id(None);
                super::mapped::scrub_runtime(false);
                super::winusb::clear_state();
                ACTIVE_MODE.store(0, SeqCst);
                TAKING.store(false, SeqCst);
                RECOVERY_PENDING.store(false, SeqCst);
                note(result_message(13));
                super::nudge_scan();
                return Ok(ShieldMode::None);
            }
            return result.map(|_| target);
        }
        signal_local_stop();
    } else {
        RECOVERY_PENDING.store(false, SeqCst);
    }
    // A timed-out assistant must remain owned until it has finished rollback.
    let lease_thread = thread::spawn(move || -> Option<u32> {
        let _events = (event, applied);
        let code = loop {
            let timeout = if armed { u32::MAX } else { 250 };
            match unsafe { WaitForSingleObject(child.as_raw_handle(), timeout) } {
                WAIT_OBJECT_0 => break exit_code(&child),
                WAIT_TIMEOUT => signal_local_stop(),
                _ => break None,
            }
        };
        // Admission excludes a new sequence between the check and cleanup.
        let _admission = ADMISSION.lock().unwrap_or_else(|e| e.into_inner());
        if armed && TRANSITION_ID.load(SeqCst) == seq {
            RECOVERY_PENDING.store(true, SeqCst);
            super::mapped::set_expected_cloak_id(None);
            super::mapped::scrub_runtime(false);
            super::winusb::clear_state();
            ACTIVE_MODE.store(0, SeqCst);
            STARTING.store(false, SeqCst);
            TAKING.store(false, SeqCst);
            let err = match code {
                Some(c) if c != 0 && c != 6 => result_message(c),
                _ => "屏蔽助手已退出，请重新确认设备恢复".into(),
            };
            note(err.clone());
            *TRANSITION_RESULT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Err(err));
        }
        code
    });
    *ACTIVE_LEASE.lock().unwrap_or_else(|e| e.into_inner()) = Some(lease_thread);
    if let Err(failure) = result {
        // The helper may already have cloaked the physical pad. Wait for
        // its rollback and verify native access before allowing any output.
        note("屏蔽未确认，正在恢复直接访问…");
        scrub_clean_slate(true, true, Cleanup::Keep)
            .map_err(|e| format!("{failure} · {e}"))?;
        RECOVERY_PENDING.store(false, SeqCst);
        STEAM_READY.store(false, SeqCst);
        super::nudge_scan();
        return Err(failure);
    }
    if hidhide_only && let Some(parent) = xbox_parent.as_deref() {
        settle_native_xusb(parent);
    }
    let live = ACTIVE_LEASE.lock().unwrap_or_else(|e| e.into_inner())
        .as_ref().is_some_and(|task| !task.is_finished());
    if !live || recovery_pending() || taking() != target.uses_relay() || active_shield_mode() != target {
        return Err("驱动助手在准备阶段退出，未确认屏蔽生效".into());
    }
    if target.uses_relay() { super::winusb::refresh_output_ready(); }
    note(if hidhide_only {
        "HidHide 屏蔽已就绪 · Steam 直连"
    } else {
        "WinUSB 中转手柄已就绪 · 正在由 HidHide 屏蔽"
    });
    Ok(target)
}

fn exit_code(child: &OwnedHandle) -> Option<u32> {
    let mut code = 0;
    (unsafe { GetExitCodeProcess(child.as_raw_handle(), &mut code) } != 0).then_some(code)
}

fn wait_for_shield(
    child: &OwnedHandle,
    ready: &OwnedHandle,
    applied: &OwnedHandle,
    timeout: Duration,
    mut source_ready: impl FnMut() -> bool,
) -> Res<()> {
    let start = Instant::now();
    let mut sent = false;
    let mut stable_since = None;
    while start.elapsed() < timeout {
        if CLOSING.load(SeqCst) {
            return Err("应用正在退出，已取消屏蔽接管".into());
        }
        match unsafe { WaitForSingleObject(child.as_raw_handle(), 25) } {
            WAIT_TIMEOUT => {}
            WAIT_OBJECT_0 => {
                return Err(match exit_code(child) {
                    Some(code) if code != 0 => result_message(code),
                    _ => "驱动管理程序提前退出，请重新检测".into(),
                });
            }
            _ => return Err("无法确认驱动切换结果，请重新检测".into()),
        }
        if !sent && source_ready() {
            if unsafe { SetEvent(ready.as_raw_handle()) } == 0 {
                return Err("无法确认采集，等待回退".into());
            }
            sent = true;
        }
        if sent {
            match unsafe { WaitForSingleObject(applied.as_raw_handle(), 0) } {
                WAIT_OBJECT_0 => {
                    // The first Ready may precede driver application and re-enumeration.
                    // Keep observing the child and source during the SDL settling window.
                    if !source_ready() {
                        stable_since = None;
                    } else if stable_since.get_or_insert_with(Instant::now).elapsed()
                        >= Duration::from_millis(450)
                    {
                        return Ok(());
                    }
                }
                WAIT_TIMEOUT => {}
                _ => return Err("无法读取屏蔽助手确认信号".into()),
            }
        }
    }
    Err("等待屏蔽助手确认超时，正在回退".into())
}

fn start_transition_internal(
    target: ShieldMode,
    cleanup: Cleanup,
    publish_ui_result: bool,
) -> Res<()> {
    if cleanup.reconnect() && target != ShieldMode::None {
        return Err("重连前必须恢复直接访问".into());
    }
    let _admission = ADMISSION.lock().unwrap_or_else(|e| e.into_inner());
    if STARTING.load(SeqCst) || TRANSITIONING.swap(true, SeqCst) {
        return Err("屏蔽模式切换正在进行中，请稍候".into());
    }
    let seq = TRANSITION_ID.fetch_add(1, SeqCst) + 1;
    if publish_ui_result {
        *TRANSITION_RESULT
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
    }
    if target == ShieldMode::None {
        *RESTORE_RESULT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    RELEASED.store(false, SeqCst);
    RESTORING.store(true, SeqCst);
    note("正在后台清理旧屏蔽与缓存…");

    thread::spawn(move || {
        let outcome = execute_transition(seq, target, cleanup);
        if let Err(ref e) = outcome {
            super::mapped::set_expected_cloak_id(None);
            super::mapped::scrub_runtime(false);
            super::winusb::clear_state();
            ACTIVE_MODE.store(0, SeqCst);
            STARTING.store(false, SeqCst);
            TAKING.store(false, SeqCst);
            note(e.clone());
        }
        if target == ShieldMode::None {
            *RESTORE_RESULT.lock().unwrap_or_else(|e| e.into_inner()) =
                Some(outcome.clone().map(|_| ()));
        }
        if publish_ui_result {
            *TRANSITION_RESULT
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(outcome);
        }
        // CLI consumers use restoring() as their completion fence.
        RESTORING.store(false, SeqCst);
        TRANSITIONING.store(false, SeqCst);
    });
    Ok(())
}

/// Automated zero-exit clean-slate background transition between `None <-> Gih <-> HidHide`.
pub fn transition_to(target: ShieldMode, cleanup: Cleanup) -> Res<()> {
    start_transition_internal(target, cleanup, true)
}

pub(crate) fn restore_result() -> Res<()> {
    RESTORE_RESULT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .ok_or("恢复尚未完成")?
}

fn run_legacy_layout_take() -> Res<()> {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !RELEASED.load(SeqCst) {
        if Instant::now() >= deadline {
            return Err("无法暂停原生读取，已取消接管".into());
        }
        thread::sleep(Duration::from_millis(40));
    }
    thread::sleep(Duration::from_millis(50));
    super::mapped::set_expected_cloak_id(None);
    let event = confirmation_with_retry()?;
    let child = launch(true, None, false)?;
    *TAKE_LAUNCH_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    STARTING.store(false, SeqCst);
    note("正在接管，请等待首份有效手柄报告");
    let mut ready = false;
    loop {
        match unsafe { WaitForSingleObject(child.as_raw_handle(), 25) } {
            WAIT_TIMEOUT => {
                if !ready && (STEAM_READY.load(SeqCst) || super::winusb::output_ready_live()) {
                    if unsafe { SetEvent(event.as_raw_handle()) } == 0 {
                        note("无法确认采集，等待回退");
                        continue;
                    }
                    ready = true;
                    note("WinUSB 本地映射已就绪 · 已检测到单个虚拟手柄输出");
                }
            }
            WAIT_OBJECT_0 => break,
            _ => return Err("无法确认驱动切换结果，请重新检测".into()),
        }
    }
    let mut code = 0;
    if unsafe { GetExitCodeProcess(child.as_raw_handle(), &mut code) } == 0 || code != 0 {
        return Err(result_message(code));
    }
    if super::winusb::attached() {
        return Err("仍检测到 WinUSB 接口，请核查设备并重试恢复".into());
    }
    Ok(())
}

pub fn take_layout(text: &str, model: i32) -> Res<()> {
    let mut layout = super::layout::Layout::parse(text)?;
    layout.model = model;
    begin(layout)
}

pub(crate) fn begin(layout: super::layout::Layout) -> Res<()> {
    super::mapped::require_idle()?;
    if taking() || is_hidhide_only() || restoring() || TRANSITIONING.load(SeqCst) || recovery_pending() {
        return Err("请等待驱动切换结束".into());
    }
    crate::engine::verified("GIH.Mapped.exe")?;
    crate::engine::verified("GIH.Switch.exe")?;
    let _admission = ADMISSION.lock().unwrap_or_else(|e| e.into_inner());
    if TRANSITIONING.load(SeqCst) || restoring() || recovery_pending() || TAKING.swap(true, SeqCst) {
        return Err("此操作正在进行中".into());
    }
    ACTIVE_MODE.store(1, SeqCst);
    STEAM_READY.store(false, SeqCst);
    RELEASED.store(false, SeqCst);
    STARTING.store(true, SeqCst);
    super::mapped::prepare(layout);
    note("等待管理员确认…");
    thread::spawn(move || {
        // Cover cleanup as well so this worker cannot clear a newer session's state.
        let _op_guard = OP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if let Err(e) = run_legacy_layout_take() {
            note(e);
        }
        super::mapped::set_expected_cloak_id(None);
        super::mapped::clear();
        super::mapped::disable_source_bridge();
        ACTIVE_MODE.store(0, SeqCst);
        STARTING.store(false, SeqCst);
        TAKING.store(false, SeqCst);
    });
    Ok(())
}

pub fn restore() -> Res<()> {
    if STARTING.load(SeqCst) && !TRANSITIONING.load(SeqCst) {
        return Err("请先取消或完成当前管理员确认，再恢复 HID".into());
    }
    if !recovery_pending() && super::gih::active() && !taking() && !super::winusb::attached() {
        super::mapped::disable_source_bridge();
        ACTIVE_MODE.store(0, SeqCst);
        let result = super::gih::stop();
        *RESTORE_RESULT.lock().unwrap_or_else(|e| e.into_inner()) = Some(result.clone());
        result?;
        note("已解除 GIH 限制，当前使用原生 HID");
        return Ok(());
    }
    start_transition_internal(ShieldMode::None, Cleanup::Keep, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_current_install_can_resume_a_shield() {
        use serde_json::json;
        assert_eq!(saved_mode(&json!({}), None), ShieldMode::None);
        let legacy = json!({"GihShieldEnabled": true});
        assert_eq!(saved_mode(&legacy, None), ShieldMode::Gih);
        assert_eq!(saved_mode(&legacy, Some("new")), ShieldMode::None);
        let user = json!({"ShieldMode":"hidhide","ShieldInstall":"old"});
        assert_eq!(saved_mode(&user, Some("new")), ShieldMode::None);
        assert_eq!(saved_mode(&user, None), ShieldMode::None);
        assert_eq!(saved_mode(&user, Some("old")), ShieldMode::HidHide);
    }

    #[test]
    fn legacy_owner_must_receive_stop_before_transition_can_lock() {
        use std::sync::mpsc::channel;
        let lock = Mutex::new(());
        let (held, ready) = channel();
        let (stop, event) = channel();
        thread::scope(|scope| {
            let shared = &lock;
            let worker = scope.spawn(move || {
                let _owner = shared.lock().unwrap();
                held.send(()).unwrap();
                event.recv_timeout(Duration::from_secs(2)).unwrap();
            });
            ready.recv().unwrap();
            let mut attempts = 0;
            let _guard = transition_guard(&lock, Duration::from_secs(2), || {
                attempts += 1;
                // The stop event did not exist on the first attempt.
                if attempts == 2 { stop.send(()).unwrap(); }
            }).unwrap();
            assert!(attempts >= 2);
            worker.join().unwrap();
        });
    }

    #[test]
    fn only_gih_requires_relay() {
        assert!(ShieldMode::Gih.uses_relay());
        assert!(!ShieldMode::HidHide.uses_relay());
        assert!(!ShieldMode::None.uses_relay());
    }

    #[test]
    fn shield_preferences_share_a_transaction_with_other_settings() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!("sisr-pref-{}-{}", std::process::id(), crate::version()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("settings.json");
        fs::write(&path, "\u{feff}{\"LiveSync\":true}").unwrap();
        thread::scope(|scope| {
            for i in 0..16 {
                let dir = &dir;
                scope.spawn(move || {
                    crate::desktop::update_setting(dir, &format!("key{i}"), i.into()).unwrap();
                    save_shield_mode(dir, if i % 2 == 0 { ShieldMode::None } else { ShieldMode::Gih }).unwrap();
                });
            }
        });
        crate::desktop::update_settings(&dir, |j| crate::motion_ms::record_route(j, true)).unwrap();
        save_shield_mode(&dir, ShieldMode::HidHide).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(ShieldMode::from_json(&json), Some(ShieldMode::HidHide));
        assert_eq!(json["GihShieldEnabled"], true);
        assert_eq!(json["MsGyroCurve"], true);
        assert_eq!(json["RelayMotionMode"], "ms_aim");
        assert_eq!(json["LiveSync"], true);
        for i in 0..16 { assert_eq!(json[format!("key{i}")], i); }
        for original in ["broken", "[]"] {
            fs::write(&path, original).unwrap();
            assert!(save_shield_mode(&dir, ShieldMode::None).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), original);
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn transition_timeout_never_steals_the_lease() {
        let lock = Mutex::new(());
        let _owner = lock.lock().unwrap();
        let mut sent = false;
        assert!(transition_guard(&lock, Duration::ZERO, || sent = true).is_err());
        assert!(sent && lock.try_lock().is_err());
    }

    #[test]
    fn confirmation_starts_unsignalled() {
        let e = confirmation().unwrap();
        assert_eq!(
            unsafe { WaitForSingleObject(e.as_raw_handle(), 0) },
            WAIT_TIMEOUT
        );
        assert!(confirmation().is_err());
        assert_ne!(unsafe { SetEvent(e.as_raw_handle()) }, 0);
        assert_eq!(
            unsafe { WaitForSingleObject(e.as_raw_handle(), 0) },
            WAIT_OBJECT_0
        );
        drop(e);
        // Verify reuse across multiple in-session switches once prior handle is dropped.
        let e2 = confirmation().unwrap();
        assert_eq!(
            unsafe { WaitForSingleObject(e2.as_raw_handle(), 0) },
            WAIT_TIMEOUT
        );
        assert_ne!(result_message(3), result_message(5));
        assert!(result_message(7).contains("已恢复原生 HID"));
        assert!(!result_message(3).contains("已恢复原生 HID"));
    }

    #[test]
    fn shield_requires_a_separate_receipt_and_a_live_assistant() {
        let child = named_confirmation("TestChild").unwrap();
        let ready = named_confirmation("TestReady").unwrap();
        let applied = named_confirmation("TestApplied").unwrap();
        let timeout = Duration::from_millis(50);
        let result = wait_for_shield(&child, &ready, &applied, timeout, || true);
        assert!(result.unwrap_err().contains("超时"));
        assert_eq!(unsafe { WaitForSingleObject(ready.as_raw_handle(), 0) }, WAIT_OBJECT_0);
        assert_ne!(unsafe { SetEvent(applied.as_raw_handle()) }, 0);
        assert!(wait_for_shield(&child, &ready, &applied, timeout, || false).is_err());
        assert!(wait_for_shield(&child, &ready, &applied, Duration::from_secs(2), || true).is_ok());
        assert_ne!(unsafe { SetEvent(child.as_raw_handle()) }, 0);
        assert!(wait_for_shield(&child, &ready, &applied, timeout, || true).is_err());
    }

    #[test]
    fn a_source_lost_after_ready_cannot_finish_a_shield_transition() {
        let child = named_confirmation("TransientChild").unwrap();
        let ready = named_confirmation("TransientReady").unwrap();
        let applied = named_confirmation("TransientApplied").unwrap();
        assert_ne!(unsafe { SetEvent(applied.as_raw_handle()) }, 0);
        let mut checks = 0;
        let lost = wait_for_shield(&child, &ready, &applied, Duration::from_millis(650), || {
            checks += 1;
            checks <= 2
        });
        assert!(lost.is_err());
        assert!(checks > 2);
        let mut recovered = false;
        wait_for_shield(&child, &ready, &applied, Duration::from_secs(2), || {
            std::mem::replace(&mut recovered, true)
        }).unwrap();
    }

    #[test]
    fn one_reader_at_a_time() {
        let r = reader_lock().unwrap();
        assert!(reader_lock().is_err());
        drop(r);
        assert!(reader_lock().is_ok());
    }

    #[test]
    fn suspend_hid_never_deadlocks_hidhide_mode_or_probe_window() {
        // HidHide-only mode with a connected USB pad (winusb_attached = false, has_usb_pad = true)
        // must unsuspend immediately once STARTING finishes and RELEASED is true!
        assert!(suspend_hid_state(
            false, true, true, false, false, true, true, false, true, 0
        ));
        assert!(suspend_hid_state(
            false, true, false, false, false, true, true, false, true, 10
        ));
        assert!(!suspend_hid_state(
            false, true, false, true, false, true, true, false, true, 10
        ));

        // During probe_source_hid_id() (is_starting = true), even if mapped_started
        // transiently flips true, suspend_hid must remain true.
        assert!(suspend_hid_state(
            false, true, true, true, true, true, false, false, true, 0
        ));

        // GIH WinUSB mode suspends briefly (<2500ms) while physical USB pad flips to WinUSB,
        // unsuspends immediately once winusb_attached = true, and bounds wait at 2500ms.
        assert!(suspend_hid_state(
            false, true, false, true, false, true, false, false, true, 500
        ));
        assert!(!suspend_hid_state(
            false, true, false, true, false, true, false, true, true, 500
        ));
        assert!(!suspend_hid_state(
            false, true, false, true, false, true, false, false, true, 2600
        ));
        assert!(!suspend_hid_state(
            false, true, false, true, false, true, false, false, false, 0
        ));
    }
}

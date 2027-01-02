//! Own one local output. Relay sessions pass normalized input to a model-specific
//! USB helper, while standalone layouts keep their separate mapped report format.
use crate::controller::Controller;
mod source;
pub(crate) use source::{source_controller, source_generation};
pub(super) use source::{follow_reader, prime_source, source_output};
use super::{layout::Layout, switcher};
mod preview;
pub(crate) use preview::standalone_reports;
use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::SeqCst},
    },
    thread,
    time::{Duration, Instant},
};
type Res<T> = Result<T, String>;
// Only a Child returned by our own spawn can be stopped. Keep its process
// handle available to a shutdown watchdog even when the reader is blocked on
// a full pipe. No PID lookup, executable-name match or cross-session kill.
type Process = Arc<Mutex<Child>>;
struct OutputOwner {
    process: Option<Process>,
    pending: Option<Detach>,
    retry_session: Option<u64>,
    error: Option<String>,
}
static OUTPUT: Mutex<OutputOwner> = Mutex::new(OutputOwner {
    process: None,
    pending: None,
    retry_session: None,
    error: None,
});
fn owner() -> std::sync::MutexGuard<'static, OutputOwner> {
    OUTPUT.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) const RUMBLE_MAX_AGE: Duration = Duration::from_millis(300);
// A probe can refresh its output every 120 ms for up to 1.6 s. Keep
// completions across refreshes and between two consecutive UI ticks.
const ACK_HISTORY: usize = 16;
#[derive(Default)]
struct Motors {
    seq: u64,
    receipts: VecDeque<(u64, bool)>,
}
impl Motors {
    fn submit(&mut self, large: u8, small: u8) -> u64 {
        // Keep the sequence assignment and the single-slot post in order.
        // The worker releases its mailbox lock before acknowledging.
        self.seq = self.seq.wrapping_add(1).max(1);
        if !super::winusb::feedback::submit(self.seq, large, small) {
            self.acknowledge(self.seq, false);
        }
        self.seq
    }

    fn stop_test(&mut self, pulse: u64) -> Option<u64> {
        if pulse == 0 || pulse != self.seq { return None; }
        Some(self.submit(0, 0))
    }

    fn acknowledge(&mut self, seq: u64, ok: bool) {
        if self.receipts.len() == ACK_HISTORY {
            self.receipts.pop_front();
        }
        self.receipts.push_back((seq, ok));
    }

    fn written(&self, seq: u64) -> Option<bool> {
        self.receipts.iter().rev().find(|a| a.0 == seq).map(|a| a.1)
    }
}
static MOTORS: Mutex<Motors> = Mutex::new(Motors {
    seq: 0,
    receipts: VecDeque::new(),
});
fn motors() -> std::sync::MutexGuard<'static,Motors> {
    MOTORS.lock().unwrap_or_else(|e|e.into_inner())
}
// Direct writers and relay submissions use distinct sequence spaces.
pub(super) fn direct_sequence() -> u64 {
    static DIRECT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1 << 63);
    DIRECT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}
pub(crate) fn push_rumble(large: u8, small: u8) -> u64 {
    motors().submit(large, small)
}
pub(crate) fn stop_test(pulse: u64) -> Option<u64> {
    motors().stop_test(pulse)
}
pub(super) fn acknowledge(seq: u64, ok: bool) {
    motors().acknowledge(seq, ok);
}
pub(crate) fn written(seq: u64) -> Option<bool> {
    motors().written(seq)
}

#[test]
fn game_test_never_stops_another_effect() {
    let mut m = Motors { seq: 10, ..Default::default() };
    assert_eq!(m.stop_test(9), None);
    assert_eq!(m.stop_test(1 << 63), None);
    assert_eq!(m.seq, 10);
    assert_eq!(m.stop_test(10), Some(11));
    assert_eq!(m.stop_test(10), None);
}

#[test]
fn unbound_rumble_is_rejected_instead_of_replayed_on_reconnect() {
    let seq = push_rumble(9, 7);
    assert_eq!(written(seq), Some(false));
}

#[test]
fn rumble_receipts_keep_matching_completions_across_refreshes_and_are_bounded() {
    let mut m = Motors::default();
    m.acknowledge(10, true);
    m.acknowledge(11, false);
    assert_eq!(m.written(10), Some(true));
    assert_eq!(m.written(11), Some(false));
    assert_eq!(m.written(12), None);
    for seq in 12..1000 {
        m.acknowledge(seq, true);
    }
    assert_eq!(m.receipts.len(), ACK_HISTORY);
    assert_eq!(m.written(10), None);
    assert_eq!(m.written(999), Some(true));
}

pub(crate) fn motor_route()->bool {
    source_bridge() || switcher::taking() || super::winusb::attached()
}
fn exit_error(code: Option<i32>, detached: bool) -> Option<String> {
    let error = match code {
        Some(0) => "",
        Some(3) => "无法核对 USB/IP 端口和虚拟设备身份",
        Some(4) => "USB/IP 端口断开未确认",
        Some(_) => "虚拟手柄进程异常退出",
        None => "虚拟手柄进程退出超时或意外终止",
    };
    match (error, detached) {
        ("", true) => None,
        ("", false) => Some("系统未及时移除虚拟手柄".into()),
        (s, true) => Some(s.into()),
        (s, false) => Some(format!("{s}，虚拟手柄仍待移除")),
    }
}
pub(super) fn release_result() -> Res<()> {
    owner().error.clone().map_or(Ok(()), Err)
}

pub(super) fn release_pending() -> bool {
    owner().error.is_some()
}

#[test]
fn output_exit_and_device_removal_are_independent() {
    assert_eq!(exit_error(Some(0), true), None);
    assert!(exit_error(Some(0), false).is_some());
    for code in [None, Some(1), Some(3), Some(4)] {
        assert!(exit_error(code, true).is_some());
        assert_ne!(exit_error(code, true), exit_error(code, false));
    }
}
static ACTIVE: AtomicBool = AtomicBool::new(false);
static SOURCE_MODE: AtomicBool = AtomicBool::new(false);
static SOURCE_HID_ID: Mutex<Option<String>> = Mutex::new(None);
static EXPECTED_CLOAK_ID: Mutex<Option<String>> = Mutex::new(None);
static COUNT: AtomicU64 = AtomicU64::new(0);
static LAYOUT: Mutex<Option<Layout>> = Mutex::new(None);

fn valid_source_hid_id(id: &str) -> bool {
    source::valid_id(id.trim()).is_some()
}

fn cache_path() -> std::path::PathBuf {
    crate::root().join("Data").join("gih_source_hid.cache")
}

fn machine_key() -> String {
    std::env::var("COMPUTERNAME")
        .unwrap_or_default()
        .trim()
        .to_ascii_uppercase()
}

#[cfg(test)]
pub(super) fn cached_source_hid_id() -> Option<String> {
    let raw = std::fs::read_to_string(cache_path()).ok()?;
    let mut lines = raw.lines().map(str::trim).filter(|l| !l.is_empty());
    let host = lines.next()?;
    let id = lines.next()?;
    let current = machine_key();
    if current.is_empty() || !host.eq_ignore_ascii_case(&current) {
        return None;
    }
    let up = id.to_ascii_uppercase();
    valid_source_hid_id(&up).then_some(up)
}

fn save_source_hid_id(id: &str) {
    let up = id.trim().to_ascii_uppercase();
    let host = machine_key();
    if host.is_empty() || !valid_source_hid_id(&up) {
        return;
    }
    let path = cache_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, format!("{host}\n{up}\n"));
}

pub(crate) fn clear_source_hid_cache() {
    let _ = std::fs::remove_file(cache_path());
}

pub(crate) fn scrub_runtime(clear_disk_cache: bool) {
    ACTIVE.store(false, SeqCst);
    SOURCE_MODE.store(false, SeqCst);
    SESSION_ID.fetch_add(1, SeqCst);
    NEXT.store(-1, SeqCst);
    COUNT.store(0, SeqCst);
    *SOURCE_HID_ID.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *EXPECTED_CLOAK_ID.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *LAYOUT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    if clear_disk_cache {
        clear_source_hid_cache();
    }
}

fn spawn_owned(
    command: &mut Command,
) -> Res<(
    Process,
    ChildStdin,
    std::process::ChildStdout,
    Option<std::process::ChildStderr>,
)> {
    {
        let slot = owner();
        if slot.process.is_some() || slot.error.is_some() || switcher::restoring() {
            return Err("上一轮虚拟手柄输出尚未确认释放，请先恢复".into());
        }
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(|e| e.to_string())?;
    let stdout = child.stdout.take().ok_or("映射进程没有状态通道")?;
    let stdin = child.stdin.take().ok_or("映射进程没有输入通道")?;
    let stderr = child.stderr.take();
    // Recheck after spawn without blocking the UI on CreateProcess. No frame
    // has been sent, so a cancelled helper will see EOF before attaching.
    let mut slot = owner();
    if slot.process.is_some() || slot.error.is_some() || switcher::restoring() {
        return Err("虚拟手柄启动已取消".into());
    }
    let process = Arc::new(Mutex::new(child));
    slot.process = Some(process.clone());
    Ok((process, stdin, stdout, stderr))
}

fn wait_ready<T>(rx: &std::sync::mpsc::Receiver<T>, budget: Duration) -> Option<T> {
    use std::sync::mpsc::RecvTimeoutError;
    let start = Instant::now();
    while !switcher::restoring() && start.elapsed() < budget {
        match rx.recv_timeout(Duration::from_millis(40)) {
            Ok(value) if !switcher::restoring() => return Some(value),
            Err(RecvTimeoutError::Timeout) => continue,
            _ => return None,
        }
    }
    None
}

fn wait_exit(process: &Process, budget: Duration) -> Option<std::process::ExitStatus> {
    let start = Instant::now();
    loop {
        if let Some(status) = process
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .try_wait()
            .ok()?
        {
            return Some(status);
        }
        let left = budget.saturating_sub(start.elapsed());
        if left.is_zero() {
            return None;
        }
        thread::sleep(left.min(Duration::from_millis(20)));
    }
}

fn terminate_if_running(process: &Process) {
    let mut child = process.lock().unwrap_or_else(|e| e.into_inner());
    if matches!(child.try_wait(), Ok(None)) {
        let _ = child.kill();
    }
}

// Reader ownership normally lasts through EOF, USB/IP detach and process exit.
// This fallback only wakes a blocked writer after the cooperative grace period.
pub(super) fn interrupt_owned_output() {
    let process = owner().process.clone();
    if let Some(process) = process {
        terminate_if_running(&process);
    }
}

// Called after the reader has left and before any new output is admitted.
// Never forget a failed release just because the runtime caches were cleared.
pub(super) fn confirm_release(retry: bool) -> Res<()> {
    confirm_release_in(&OUTPUT, retry, |target| {
        target.wait(Duration::from_millis(2500))
    })
}

fn confirm_release_in(
    registry: &Mutex<OutputOwner>,
    retry: bool,
    detached: impl FnOnce(&Detach) -> bool,
) -> Res<()> {
    let lock = || registry.lock().unwrap_or_else(|e| e.into_inner());
    let (process, pending, error) = {
        let slot = lock();
        (
            slot.process.clone(),
            slot.pending.clone(),
            slot.error.clone(),
        )
    };
    if let Some(process) = process {
        // A process can already be gone while Drop still owns its PnP check.
        // Never clear that in-flight record from a concurrent recovery.
        if error.is_none() {
            return Err("映射输出仍在回收，请重试恢复".into());
        }
        if retry {
            // A previous watchdog may have timed out before process exit.
            terminate_if_running(&process);
        }
        if wait_exit(&process, Duration::from_millis(500)).is_none() {
            return Err("映射输出进程尚未退出，请重试恢复".into());
        }
        lock().process = None;
    }
    if let Some(err) = error {
        if !retry || pending.as_ref().is_some_and(|target| !detached(target)) {
            return Err(err);
        }
        let mut slot = lock();
        slot.retry_session = None;
        slot.pending = None;
        slot.error = None;
    }
    Ok(())
}

// Called only by the exclusive WinUSB reader. Never kill a process on
// reconnect. Only retry a previously published relay from this same lease.
pub(super) fn retry_reader_release() -> Res<()> {
    if !source_bridge() || !switcher::taking() || switcher::restoring() {
        return Err("中转已停止".into());
    }
    retry_reader_in(&OUTPUT, session_id(), |target| {
        target.wait(Duration::from_millis(250)) && !switcher::restoring()
    })
}

fn retry_reader_in(
    registry: &Mutex<OutputOwner>,
    session: u64,
    detached: impl FnOnce(&Detach) -> bool,
) -> Res<()> {
    {
        let slot = registry.lock().unwrap_or_else(|e| e.into_inner());
        let Some(error) = &slot.error else { return Ok(()) };
        if slot.process.is_some() || slot.retry_session != Some(session)
            || !matches!(slot.pending, Some(Detach::Source(..)))
        {
            return Err(error.clone());
        }
    }
    confirm_release_in(registry, true, detached)
}

pub(super) fn finish_shutdown() {
    if let Err(e) = wait_for_shutdown() {
        crate::runtime_log::append(
            &crate::root().join("Data/output-switch.log"),
            &format!("退出时映射输出未正常释放 · {e}"),
        );
    }
}

fn wait_for_shutdown() -> Res<()> {
    let start = Instant::now();
    let process = owner().process.clone();
    let Some(process) = process else {
        return release_result();
    };
    if wait_exit(&process, Duration::from_secs(6)).is_none() {
        terminate_if_running(&process);
        wait_exit(&process, Duration::from_millis(500)).ok_or("映射输出进程未退出")?;
    }
    // Process exit can precede PnP removal. Wait for Drop to record the
    // actual removal result without extending shutdown indefinitely.
    loop {
        {
            let slot = owner();
            if let Some(error) = &slot.error {
                return Err(error.clone());
            }
            if slot.process.is_none() {
                return Ok(());
            }
        }
        if start.elapsed() >= Duration::from_secs(7) {
            return Err("未及时确认虚拟手柄已移除".into());
        }
        thread::sleep(Duration::from_millis(20));
    }
}

pub(super) fn set_expected_cloak_id(id: Option<&str>) {
    *EXPECTED_CLOAK_ID.lock().unwrap_or_else(|e| e.into_inner()) =
        id.map(|s| s.trim().to_ascii_uppercase());
}

pub(crate) fn enable_source_bridge() {
    SESSION_ID.fetch_add(1, SeqCst);
    NEXT.store(-1, SeqCst);
    COUNT.store(0, SeqCst);
    *LAYOUT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *SOURCE_HID_ID.lock().unwrap_or_else(|e| e.into_inner()) = None;
    SOURCE_MODE.store(true, SeqCst);
}

pub(crate) fn disable_source_bridge() {
    SOURCE_MODE.store(false, SeqCst);
    *SOURCE_HID_ID.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub(crate) fn source_bridge() -> bool {
    SOURCE_MODE.load(SeqCst)
}

pub(crate) fn source_active() -> bool {
    source_bridge() && started() && source_hid_id().is_some()
}

pub(crate) fn source_hid_id() -> Option<String> {
    SOURCE_HID_ID
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// Probe Virtual Controller A's deterministic HID instance ID, then immediately
/// detach so `csrss.exe` (`win32kbase!RIMCloseDev`) releases its handle before
/// `GIH.Switch.exe` enables HidHide. `mapped::output()` will later re-attach
/// Virtual Controller A behind active HidHide, blocking `WM_INPUT` leaks.
pub(super) fn probe_source_hid_id() -> Res<String> {
    let stream = Stream::new_source(source::preferred(), Attachment::Probe)?;
    let Detach::Source(_, ref id) = stream.detach else {
        return Err("未获取到中转手柄的 HID 实例 ID".into());
    };
    let id = id.clone();
    drop(stream);
    release_result()?;
    Ok(id)
}

pub(super) fn prepare(l: Layout) {
    SOURCE_MODE.store(false, SeqCst);
    *SOURCE_HID_ID.lock().unwrap_or_else(|e| e.into_inner()) = None;
    SESSION_ID.fetch_add(1, SeqCst);
    NEXT.store(-1, SeqCst);
    COUNT.store(0, SeqCst);
    *LAYOUT.lock().unwrap() = Some(l)
}
pub(super) fn clear() {
    SESSION_ID.fetch_add(1, SeqCst);
    NEXT.store(-1, SeqCst);
    SOURCE_MODE.store(false, SeqCst);
    *SOURCE_HID_ID.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *LAYOUT.lock().unwrap() = None
}
pub(super) fn reports() -> u64 {
    COUNT.load(SeqCst)
}
// XInput can drop its slot before Windows removes the USB/IP HID collection.
pub(crate) fn virtual_counts() -> Option<[usize; 3]> {
    let mut counts = [0; 3];
    for path in super::checked_interfaces(std::ptr::null())? {
        let Some(id) = super::interface_id(&path) else {
            continue;
        };
        let super::Origin::UsbIp(kind) = super::origin(&id, &[], true) else {
            continue;
        };
        let (_, usbip) = super::ancestry(&id)?;
        if usbip {
            counts[kind as usize] += 1;
        }
    }
    Some(counts)
}

pub(crate) fn virtual_count() -> Option<usize> {
    virtual_counts().map(|counts| counts[0])
}

fn check_outputs(counts: Option<[usize; 3]>) -> Res<()> {
    let [xbox, ps, switch] = counts.ok_or("无法确认 USB/IP 虚拟手柄清单，请重新检测")?;
    if ps + switch != 0 {
        return Err(format!(
            "已有虚拟手柄输出（PS {ps}，Switch {switch}），请先停止输出再开启 WinUSB 截流"
        ));
    }
    check_idle(Some(xbox))
}

#[test]
fn reject_other_virtual_models() {
    for counts in [
        None,
        Some([0, 1, 0]),
        Some([0, 0, 1]),
        Some([1, 1, 0]),
        Some([1, 0, 0]),
    ] {
        assert!(check_outputs(counts).is_err());
    }
    assert!(check_outputs(Some([0; 3])).is_ok());
}
fn check_idle(count: Option<usize>) -> Res<()> {
    match count {
        Some(0) => Ok(()),
        Some(n) => Err(format!(
            "检测到 {n} 个 USB/IP Xbox 接口。请先停止已有输出。若退出后仍残留，请保存工作并重启 Windows。"
        )),
        None => Err("无法确认 USB/IP Xbox 接口清单，请重新检测".into()),
    }
}
pub(crate) fn require_idle() -> Res<()> {
    check_outputs(virtual_counts())
}
#[test]
fn reject_unresolved_output() {
    assert!(check_idle(Some(0)).is_ok());
    for count in [None, Some(1), Some(2)] {
        assert!(check_idle(count).is_err());
    }
}
static SESSION_ID: AtomicU64 = AtomicU64::new(0);
pub(crate) fn session_id() -> u64 { SESSION_ID.load(SeqCst) }

static NEXT: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);
pub(crate) fn request(model: i32) -> bool {
    (0..=2).contains(&model)
        && started() && !source_bridge() && !switcher::restoring()
        && NEXT.compare_exchange(-1, model, SeqCst, SeqCst).is_ok()
}
pub(super) fn pending() -> bool {
    NEXT.load(SeqCst) >= 0
}
pub(super) fn replace_output(old: Stream) -> Res<Option<Stream>> {
    super::winusb::invalidate_output();
    drop(old);
    COUNT.store(0, SeqCst);
    let model = NEXT.swap(-1, SeqCst);
    release_result()?;
    if !(0..=2).contains(&model) || switcher::restoring() {
        return Err("输出切换已取消".into());
    }
    super::winusb::raw_guard::verify()?;
    if !switcher::taking() || switcher::restoring() || source_bridge() {
        return Err("截流会话已结束，取消切换".into());
    }
    LAYOUT.lock().unwrap().as_mut().ok_or("布局已关闭")?.model = model;
    output()
}
pub(crate) fn model() -> i32 {
    if source_bridge() {
        return source::preferred().family();
    }
    LAYOUT.lock().unwrap().as_ref().map_or(-1, |l| l.model)
}
pub fn started() -> bool {
    ACTIVE.load(SeqCst)
}
pub fn status() -> Option<String> {
    started().then(|| {
        if source_bridge() {
            format!(
                "中转手柄 {} · 已转发 {} 份报告",
                source::preferred().name(),
                COUNT.load(SeqCst)
            )
        } else {
            format!(
                "本地 VDF → {} · 已处理 {} 份报告",
                if model() == 1 {
                    "DualShock 4"
                } else if model() == 2 {
                    "Switch 2 Pro"
                } else {
                    "Xbox 360"
                },
                COUNT.load(SeqCst)
            )
        }
    })
}
pub(super) fn output() -> Res<Option<Stream>> {
    if !switcher::taking() {
        return Ok(None);
    }
    if source_bridge() {
        return source_output(None);
    }
    let l = LAYOUT.lock().unwrap().clone().ok_or("没有已验证的布局")?;
    Stream::new(l).map(Some)
}
fn neutral_ds4() -> [u8; 64] {
    let mut f = [0u8; 64];
    f[0] = 1;
    f[1..5].fill(128);
    f[5] = 8;
    f[35] = 0x80;
    f[39] = 0x80;
    f
}
pub(super) struct Stream {
    detach: Detach,
    child: Process,
    pipe: Option<ChildStdin>,
    layout: Option<Layout>,
    raw_source: Option<Controller>,
    guide: crate::guide_relay::Held,
    last: [u8; 12],
    last_raw: [u8; 64],
    at: Instant,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Attachment {
    Probe, // no input authority before the shield is ready
    Reader,
    Recheck, // at most one post-cloak reconnection
}

impl Stream {
    fn new(layout: Layout) -> Res<Self> {
        require_idle()?;
        let exe = crate::engine::verified("GIH.Mapped.exe")?;
        let generation=preview::next_id();
        let output_model=layout.model+1;
        let detach = Detach::Standalone(states());
        let (child, pipe, mut rx, _) = spawn_owned(
            Command::new(exe)
                .env("SISR_STUDIO_OUTPUT_GENERATION",generation.to_string())
                .args(match layout.model {
                    1 => Some("--ps"),
                    2 => Some("--ns"),
                    _ => None,
                })
                .stderr(Stdio::null()),
        )?;
        let mut s = Self {
            detach,
            child,
            pipe: Some(pipe),
            layout: Some(layout),
            raw_source: None,
            guide: Default::default(),
            last: [0; 12],
            last_raw: [0; 64],
            at: Instant::now(),
        };
        s.write([0; 12])?;
        let (tx, out) = std::sync::mpsc::channel();
        preview::begin(generation, output_model);
        thread::Builder::new().name("local-output-preview".into()).spawn(move || {
            let mut ack = [0; 6];
            let ready=rx.read_exact(&mut ack).is_ok() && ack == *b"READY\n";
            if tx.send(ready).is_ok() && ready { preview::consume(generation,rx); }
        }).map_err(|e|e.to_string())?;
        if wait_ready(&out, Duration::from_secs(9)) != Some(true) {
            return Err("虚拟手柄启动失败，检查 USB/IP 及输出占用".into());
        }
        ACTIVE.store(true, SeqCst);
        Ok(s)
    }
    fn new_source(model: Controller, phase: Attachment) -> Res<Self> {
        *SOURCE_HID_ID.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let exe = crate::engine::verified("GIH.Mapped.exe")?;
        let detach = Detach::StartingSource(model, relay_interfaces(model, false));
        let (child, pipe, rx, err_rx) =
            spawn_owned(Command::new(exe).arg(model.relay_arg()).stderr(Stdio::piped()))?;
        let (err_tx, err_out) = std::sync::mpsc::channel();
        if let Some(err_pipe) = err_rx {
            thread::spawn(move || {
                let mut last_line = String::new();
                for line in BufReader::new(err_pipe).lines().map_while(Result::ok) {
                    let t = line.trim();
                    if !t.is_empty() {
                        last_line = t.to_owned();
                    }
                }
                // After READY the startup receiver is gone. Keep runtime failures
                // visible instead of reporting just the subsequent broken pipe.
                if let Err(err) = err_tx.send(last_line)
                    && !err.0.is_empty() && !err.0.contains("level=INFO") && !cfg!(test)
                {
                    crate::runtime_log::append(&crate::root().join("winusb-errors.log"),
                        &format!("relay stderr: {}", err.0.chars().take(512).collect::<String>()));
                }
            });
        }
        let init = neutral_ds4();
        let mut s = Self {
            detach,
            child,
            pipe: Some(pipe),
            layout: None,
            raw_source: Some(model),
            guide: Default::default(),
            last: [0; 12],
            last_raw: init,
            at: Instant::now(),
        };
        s.write_raw(&init)?;
        let (tx, out) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let mut reader = BufReader::new(rx);
            let mut line = String::new();
            let id = if reader.read_line(&mut line).is_ok() {
                line.trim()
                    .strip_prefix("READY ")
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(str::to_owned)
            } else {
                None
            };
            let ok = id.is_some();
            let _ = tx.send(id);
            if ok {
                loop {
                    line.clear();
                    match reader.read_line(&mut line) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            if let Some(rest) = line.trim().strip_prefix("RUMBLE ") {
                                let mut parts = rest.split_whitespace();
                                if let (Some(l), Some(s)) = (
                                    parts.next().and_then(|v| v.parse::<u8>().ok()),
                                    parts.next().and_then(|v| v.parse::<u8>().ok()),
                                ) {
                                    if !source_bridge() { push_rumble(l, s); }
                                }
                            }
                        }
                    }
                }
            }
        });
        let hid_id = match wait_ready(&out, Duration::from_secs(12)).flatten() {
            Some(id) => id,
            None => {
                let detail = err_out
                    .recv_timeout(Duration::from_millis(200))
                    .ok()
                    .filter(|s| !s.is_empty());
                return Err(match detail {
                    Some(d) => format!("中转手柄启动失败（{d}）"),
                    None => "中转手柄启动失败，检查 USB/IP 及输出占用".into(),
                });
            }
        };
        if source::valid_id(&hid_id) != Some(model) {
            return Err("中转手柄的 HID 型号与实体手柄不符".into());
        }
        s.detach = Detach::Source(model, hid_id.clone());
        if phase == Attachment::Probe {
            return Ok(s);
        }
        let expected = EXPECTED_CLOAK_ID.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(expected) = expected
            && !hid_id.eq_ignore_ascii_case(&expected)
        {
            if phase != Attachment::Reader {
                return Err("中转手柄实例已改变，请重新开启屏蔽".into());
            }
            // Switching physical models in GIH mode changes the USB identity.
            // While still neutral, ask the lease owner to confirm this exact
            // collection, then reattach it behind the verified cloak.
            switcher::confirm_new_relay(&hid_id)?;
            set_expected_cloak_id(Some(&hid_id));
            drop(s);
            release_result()?;
            if !switcher::taking() || switcher::restoring() || !source_bridge() {
                return Err("中转已停止".into());
            }
            return Self::new_source(model, Attachment::Recheck);
        }
        if !switcher::taking() || switcher::restoring() || !source_bridge() {
            return Err("中转已停止".into());
        }
        save_source_hid_id(&hid_id);
        source::publish(model, hid_id);
        Ok(s)
    }
    fn write(&mut self, f: [u8; 12]) -> Res<()> {
        self.pipe
            .as_mut()
            .ok_or("输出已停止")?
            .write_all(&f)
            .map_err(|e| e.to_string())?;
        crate::detection::sent(false);
        self.last = f;
        self.at = Instant::now();
        Ok(())
    }
    fn write_raw(&mut self, f: &[u8; 64]) -> Res<()> {
        self.pipe
            .as_mut()
            .ok_or("输出已停止")?
            .write_all(f)
            .map_err(|e| e.to_string())?;
        crate::detection::sent(true);
        self.last_raw = *f;
        self.at = Instant::now();
        Ok(())
    }
    pub(super) fn send_physical(&mut self, report: &[u8;64], native_buttons:u32) -> Res<()> {
        match self.raw_source {
            None | Some(Controller::Ds4) => self.send(report),
            Some(model) => {
                let mut packet = super::relay_wire::packet(*report, native_buttons);
                if model == Controller::Edge && crate::guide_relay::eligible(super::winusb::physical_kind()) {
                    packet = self.guide.translate(model, packet, crate::guide_relay::route(source_generation()));
                }
                self.send(&packet)
            }
        }
    }
    pub(super) fn send(&mut self, report: &[u8; 64]) -> Res<()> {
        if self.raw_source.is_some() {
            let has_gyro = report[13..19] != [0; 6];
            if has_gyro || *report != self.last_raw || self.at.elapsed() >= Duration::from_millis(70) {
                self.write_raw(report)?;
            }
            COUNT.fetch_add(1, SeqCst);
            return Ok(());
        }
        let f = self.layout.as_ref().ok_or("没有已验证的布局")?.map(report)?;
        if f != self.last || self.at.elapsed() >= Duration::from_millis(70) {
            self.write(f)?;
        }
        COUNT.fetch_add(1, SeqCst);
        Ok(())
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        let published = ACTIVE.swap(false, SeqCst);
        let session = session_id();
        if self.raw_source.is_none() {preview::stop();}
        if self.raw_source.is_some() {
            *SOURCE_HID_ID.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        // Both Go pumps send a final neutral frame on EOF. Writing it here
        // first can hang forever when the helper stopped reading the pipe.
        drop(self.pipe.take());
        let status = wait_exit(&self.child, Duration::from_secs(5));
        let stopped = status.is_some() || {
            terminate_if_running(&self.child);
            wait_exit(&self.child, Duration::from_millis(500)).is_some()
        };
        let detached = stopped && self.detach.wait(Duration::from_secs(5));
        let mut slot = owner();
        if stopped {
            slot.process = None;
        }
        let code = status.and_then(|s| s.code());
        slot.error = exit_error(code, detached);
        // Even when Windows already removed the HID, retain its identity so
        // the next reader can verify removal again. Binding/port errors still
        // require explicit recovery, as do probes and standalone outputs.
        slot.retry_session = (published && stopped && slot.error.is_some()
            && matches!(self.detach, Detach::Source(..))
            && !matches!(code, Some(3 | 4)) && !switcher::restoring())
            .then_some(session);
        slot.pending = (!detached || slot.retry_session.is_some()).then(|| self.detach.clone());
        if slot.error.is_some() && !cfg!(test) {
            let retry = slot.retry_session.is_some();
            drop(slot);
            crate::runtime_log::append(&crate::root().join("winusb-errors.log"),
                &format!("relay exit={code:?} stopped={stopped} detached={detached} retry={retry}"));
        }
    }
}

#[derive(Clone)]
enum Detach {
    Standalone(Vec<(u32, u16)>),
    StartingSource(Controller, Option<Vec<String>>),
    Source(Controller, String),
}

fn relay_interfaces(model: Controller, skip_physical: bool) -> Option<Vec<String>> {
    Some(
        super::checked_interfaces(std::ptr::null())?
            .iter()
            .filter_map(|path| super::interface_id(path))
            .filter(|id| source::valid_id(id) == Some(model))
            // During a cancelled startup a physical pad may have just returned
            // from WinUSB. Ignore only positively identified physical pads.
            .filter(|id| !skip_physical || super::inspect(id).is_none())
            .collect(),
    )
}

impl Detach {
    // READY identifies the exact newly-created HID collection. Controller B,
    // unrelated USB/IP pads and a returning physical XInput slot are not A.
    fn source_gone(&self, now: Option<Vec<String>>) -> bool {
        let Some(ids) = now else { return false };
        match self {
            Self::Source(_, source) => !ids.iter().any(|id| id.eq_ignore_ascii_case(source)),
            Self::StartingSource(_, before) => ids
                .iter()
                .all(|id| before.as_ref().is_some_and(|old| old.contains(id))),
            Self::Standalone(_) => false,
        }
    }
    fn wait(&self, budget: Duration) -> bool {
        let start = Instant::now();
        loop {
            let detached = match self {
                Self::Standalone(before) => {
                    virtual_counts() == Some([0; 3])
                        && !states()
                            .iter()
                            .any(|x| !before.iter().any(|old| old.0 == x.0))
                }
                Self::StartingSource(model, _) => self.source_gone(relay_interfaces(*model, true)),
                Self::Source(model, _) => self.source_gone(relay_interfaces(*model, false)),
            };
            if detached || start.elapsed() >= budget {
                return detached;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
}
// The USB/IP child can exit while Windows is still retiring the pad.
// Keep the USB reader guard through that interval. Always bound recovery.
pub(super) fn wait_detach(before: &[(u32, u16)]) -> bool {
    Detach::Standalone(before.to_vec()).wait(Duration::from_secs(5))
}
#[link(name = "xinput1_4", kind = "raw-dylib")]
unsafe extern "system" {
    fn XInputGetState(index: u32, state: *mut u32) -> u32;
}
pub(crate) fn states() -> Vec<(u32, u16)> {
    (0..4)
        .filter_map(|i| {
            let mut buf = [0u32; 4];
            (unsafe { XInputGetState(i, buf.as_mut_ptr()) } == 0).then_some((i, buf[1] as u16))
        })
        .collect()
}
#[test]
fn source_detach_ignores_external_pads_but_never_an_unknown_inventory() {
    let ours = r"HID\VID_054C&PID_09CC\THIS-SESSION".to_owned();
    let other = r"HID\VID_054C&PID_09CC\OTHER-SESSION".to_owned();
    let target = Detach::Source(Controller::Ds4, ours.clone());
    assert!(!target.source_gone(None));
    assert!(!target.source_gone(Some(vec![other.clone(), ours.to_ascii_lowercase()])));
    assert!(target.source_gone(Some(vec![other.clone()])));
    let pending = Detach::StartingSource(Controller::Ds4, Some(vec![other.clone()]));
    assert!(!pending.source_gone(None));
    assert!(!pending.source_gone(Some(vec![other.clone(), ours])));
    assert!(pending.source_gone(Some(vec![other.clone()])));
    assert!(!Detach::StartingSource(Controller::Ds4, None).source_gone(Some(vec![other])));
}

#[test]
fn release_failure_is_reported_then_rechecked_before_retry() {
    let state = Mutex::new(OutputOwner {
        process: None,
        pending: Some(Detach::Source(Controller::Ds4, "old".into())),
        retry_session: None,
        error: exit_error(Some(4), false),
    });
    assert!(confirm_release_in(&state, false, |_| true).is_err());
    assert!(confirm_release_in(&state, true, |target| target.source_gone(None)).is_err());
    assert!(state.lock().unwrap().pending.is_some());
    assert!(confirm_release_in(&state, true, |target| target.source_gone(Some(vec![]))).is_ok());
    let state = state.lock().unwrap();
    assert!(state.pending.is_none() && state.error.is_none());
}

#[test]
fn scoped_child_stop_and_pipe_eof_leave_identical_sibling_alive() {
    const CHILD: &str = "SISR_TEST_PRIVATE_STDIN";
    if std::env::var_os(CHILD).is_some() {
        // The test child owns no devices, or other resources beyond this pipe.
        let mut input = Vec::new();
        std::io::stdin().read_to_end(&mut input).unwrap();
        assert_eq!(input, b"private");
        return;
    }
    let spawn = || {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "hid::mapped::scoped_child_stop_and_pipe_eof_leave_identical_sibling_alive",
            ])
            .env(CHILD, "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000)
            .spawn()
            .unwrap();
        let mut pipe = child.stdin.take().unwrap();
        pipe.write_all(b"private").unwrap();
        (Arc::new(Mutex::new(child)), pipe)
    };
    let (owned, _blocked_pipe) = spawn();
    let (other, other_pipe) = spawn();
    assert!(wait_exit(&owned, Duration::from_millis(20)).is_none());
    terminate_if_running(&owned);
    assert!(!wait_exit(&owned, Duration::from_secs(3)).unwrap().success());
    assert!(wait_exit(&other, Duration::from_millis(20)).is_none());
    drop(other_pipe);
    assert!(wait_exit(&other, Duration::from_secs(3)).unwrap().success());
    let in_flight = Mutex::new(OutputOwner {
        process: Some(other),
        pending: None,
        retry_session: None,
        error: None,
    });
    assert!(confirm_release_in(&in_flight, true, |_| true).is_err());
    assert!(in_flight.lock().unwrap().process.is_some());
}

#[test]
fn scrub_runtime_clears_all_in_memory_and_disk_source_state() {
    save_source_hid_id(r"HID\VID_054C&PID_09CC\3&15A27548&0&0000");
    assert_eq!(
        cached_source_hid_id().as_deref(),
        Some(r"HID\VID_054C&PID_09CC\3&15A27548&0&0000")
    );
    enable_source_bridge();
    set_expected_cloak_id(Some(r"HID\VID_054C&PID_09CC\TEST"));
    *SOURCE_HID_ID.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(r"HID\VID_054C&PID_09CC\TEST".into());
    COUNT.store(42, SeqCst);
    scrub_runtime(true);
    assert!(cached_source_hid_id().is_none());
    assert!(!source_bridge());
    assert!(!started());
    assert!(source_hid_id().is_none());
    assert!(EXPECTED_CLOAK_ID.lock().unwrap_or_else(|e| e.into_inner()).is_none());
    assert_eq!(reports(), 0);
    assert!(release_result().is_ok());
}

pub fn loopback() -> Res<()> {
    let before = states();
    let mut output = Stream::new(Layout::swap_test()?)?;
    let mut packet = [0u8; 64];
    packet[..6].copy_from_slice(&[1, 128, 128, 128, 128, 8]);
    let mut log = std::fs::File::create(crate::root().join("mapped-loopback.txt"))
        .map_err(|e| e.to_string())?;
    let mut slot = None;
    for (input, expected) in [(8, 0u16), (0x28, 0x2000), (8, 0), (0x48, 0x1000), (8, 0)] {
        packet[5] = input;
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            output.send(&packet)?;
            thread::sleep(Duration::from_millis(16));
            let found = states().into_iter().find(|(idx, b)| {
                !before.iter().any(|p| p.0 == *idx)
                    && *b == expected
                    && slot.is_none_or(|s| s == *idx)
            });
            if let Some((i, b)) = found {
                slot = Some(i);
                let _ = writeln!(log, "fixture {input:02x} -> XInput {i}: {b:04x}");
                break;
            }
            if Instant::now() >= until {
                let _ = writeln!(log, "FAIL {:?}", states());
                return Err("XInput 回读超时".into());
            }
        }
    }
    drop(output);
    release_result()?;
    require_idle()
}
pub fn trial() -> Res<()> {
    run_for(Layout::swap_test()?, 16).map(|_| ())
}
pub(crate) fn run_for(layout: Layout, seconds: u64) -> Res<u64> {
    let mut completed = false;
    let mut log =
        std::fs::File::create(crate::root().join("mapped-live.txt")).map_err(|e| e.to_string())?;
    let before = states();
    writeln!(
        log,
        "Steam session={} Before: {before:?}",
        crate::engine::steam_session()
    )
    .ok();
    switcher::begin(layout)?;
    switcher::released();
    let mut reader = super::winusb::Direct::default();
    let begin = Instant::now();
    let mut active = None;
    let mut last = None;
    let mut failure = None;
    while switcher::taking() && begin.elapsed() < Duration::from_secs(85 + seconds) {
        if super::winusb::attached() {
            if let Err(e) = reader.scan_session(super::checked_pads().map(|v| !v.is_empty())) {
                failure = Some(e);
                break;
            }
        }
        let sample = reader.state();
        let current = (
            super::winusb::status(),
            switcher::status(),
            states(),
            sample.map(|s| (s.buttons[0], s.buttons[1])),
        );
        if last.as_ref() != Some(&current) {
            writeln!(log, "{} ms {current:?}", begin.elapsed().as_millis()).ok();
            last = Some(current);
        }
        if started()
            && sample.is_some()
            && states()
                .iter()
                .filter(|(i, _)| !before.iter().any(|(j, _)| i == j))
                .count()
                == 1
        {
            let since = active.get_or_insert_with(Instant::now);
            if since.elapsed() > Duration::from_secs(seconds) {
                completed = true;
                break;
            }
        } else if active.is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(40));
    }
    drop(reader);
    if switcher::taking() {
        switcher::restore()?;
    }
    for _ in 0..350 {
        if !switcher::taking() && !switcher::restoring() {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    writeln!(
        log,
        "reports={} final={:?} status={:?} remaining={:?}",
        COUNT.load(SeqCst),
        states(),
        switcher::status(),
        super::winusb::attached()
    )
    .ok();
    if switcher::restoring() || super::winusb::attached() || switcher::taking() {
        return Err(format!("未通过接管或恢复检查 {:?}", switcher::status()));
    }
    switcher::restore_result()?;
    if !completed {
        let reason = failure.unwrap_or_else(|| "未完成映射".into());
        return Err(format!("{reason} · 已恢复原生 HID"));
    }
    release_result()?;
    require_idle()?;
    Ok(COUNT.load(SeqCst))
}

#[test]
fn reconnect_requires_same_lease_and_verified_relay_removal() {
    let state = Mutex::new(OutputOwner {
        process: None,
        pending: Some(Detach::Source(Controller::Ds4, "old".into())),
        retry_session: Some(8),
        error: exit_error(Some(1), true),
    });
    assert!(retry_reader_in(&state, 9, |_| true).is_err());
    assert!(retry_reader_in(&state, 8, |d| d.source_gone(None)).is_err());
    assert!(retry_reader_in(&state, 8, |d| d.source_gone(Some(vec!["OLD".into()]))).is_err());
    assert!(retry_reader_in(&state, 8, |d| d.source_gone(Some(vec!["other".into()]))).is_ok());
    let mut slot = state.lock().unwrap();
    assert!(slot.pending.is_none() && slot.error.is_none() && slot.retry_session.is_none());
    slot.error = exit_error(Some(4), false);
    slot.pending = Some(Detach::Source(Controller::Ds4, "old".into()));
    drop(slot);
    assert!(retry_reader_in(&state, 8, |_| true).is_err());
}

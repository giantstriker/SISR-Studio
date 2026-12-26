//! Local interpretation only. No DS4 report leaves this process.
use super::{layout::Layout, switcher};
use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::SeqCst},
    },
    thread,
    time::{Duration, Instant},
};
type Res<T> = Result<T, String>;
static RELEASE_ERROR: Mutex<Option<String>> = Mutex::new(None);
pub(super) const RUMBLE_MAX_AGE: Duration = Duration::from_millis(300);
// A probe can refresh its output every 120 ms for up to 1.6 s. Keep
// completions across refreshes and between two consecutive UI ticks.
const ACK_HISTORY: usize = 16;
#[derive(Default)]
struct Motors {
    seq: u64,
    pending: Option<(u8, u8, Instant)>,
    receipts: VecDeque<(u64, bool)>,
}
impl Motors {
    fn take(&mut self, now: Instant) -> Option<(u64, u8, u8, Instant)> {
        let (large, small, at) = self.pending.take()?;
        if (large, small) != (0, 0) && now.saturating_duration_since(at) > RUMBLE_MAX_AGE {
            self.acknowledge(self.seq, false);
            return Some((self.seq, 0, 0, at));
        }
        Some((self.seq, large, small, at))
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
    pending: None,
    receipts: VecDeque::new(),
});
fn motors() -> std::sync::MutexGuard<'static,Motors> {
    MOTORS.lock().unwrap_or_else(|e|e.into_inner())
}
pub(super) fn take_rumble() -> Option<(u64, u8, u8, Instant)> {
    motors().take(Instant::now())
}
pub(crate) fn push_rumble(large:u8,small:u8)->u64 {
    let mut m=motors();
    m.seq=m.seq.wrapping_add(1).max(1);
    m.pending=Some((large,small,std::time::Instant::now()));
    m.seq
}
pub(super) fn acknowledge(seq: u64, ok: bool) {
    motors().acknowledge(seq, ok);
}
pub(crate) fn written(seq: u64) -> Option<bool> {
    motors().written(seq)
}

#[test]
fn rumble_age_includes_both_queues_and_expired_pulse_becomes_stop() {
    let at = Instant::now();
    let mut m = Motors {
        seq: 11,
        pending: Some((9, 7, at)),
        ..Default::default()
    };
    let first_poll = at + Duration::from_millis(230);
    let pulse = m.take(first_poll).unwrap();
    assert_eq!(pulse, (11, 9, 7, at));
    let writer_ready = first_poll + Duration::from_millis(180);
    assert!(writer_ready.duration_since(pulse.3) > RUMBLE_MAX_AGE);
    assert_eq!(m.take(writer_ready), None);
    m.seq = 12;
    m.pending = Some((9, 7, at));
    assert_eq!(m.take(writer_ready), Some((12, 0, 0, at)));
    assert_eq!(m.written(12), Some(false));
    m.seq = 13;
    m.pending = Some((0, 0, at));
    assert_eq!(m.take(writer_ready), Some((13, 0, 0, at)));
    assert_eq!(m.written(13), None);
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
    match RELEASE_ERROR
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
    {
        Some(s) => Err(s),
        None => Ok(()),
    }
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
    let up = id.trim().to_ascii_uppercase();
    up.starts_with(r"HID\VID_054C&PID_09CC\") && up.len() <= 199 && !up.contains('\0')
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
    motors().pending=None;
    *SOURCE_HID_ID.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *EXPECTED_CLOAK_ID.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *LAYOUT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *RELEASE_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = None;
    if clear_disk_cache {
        clear_source_hid_cache();
    }
}

pub(crate) fn kill_stray_mapped() {
    let _ = Command::new("taskkill.exe")
        .args(["/F", "/IM", "GIH.Mapped.exe"])
        .creation_flags(0x0800_0000)
        .status();
    let deadline = Instant::now() + Duration::from_millis(2500);
    while Instant::now() < deadline {
        if virtual_counts().unwrap_or([0; 3]) == [0; 3] {
            break;
        }
        thread::sleep(Duration::from_millis(30));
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
    let stream = Stream::new_source()?;
    let id = source_hid_id().ok_or("未获取到虚拟源 DS4 的 HID 实例 ID")?;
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
        return 1;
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
                "GIH 虚拟源 DS4 · 已转发 {} 份报告",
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
        return Stream::new_source().map(Some);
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
    before: Vec<(u32, u16)>,
    child: Child,
    pipe: Option<ChildStdin>,
    layout: Option<Layout>,
    raw_source: bool,
    last: [u8; 12],
    last_raw: [u8; 64],
    at: Instant,
}
impl Stream {
    fn new(layout: Layout) -> Res<Self> {
        require_idle()?;
        *RELEASE_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let exe = crate::engine::verified("GIH.Mapped.exe")?;
        let mut child = Command::new(exe)
            .args(match layout.model {
                1 => Some("--ps"),
                2 => Some("--ns"),
                _ => None,
            })
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(0x08000000)
            .spawn()
            .map_err(|e| e.to_string())?;
        let pipe = child.stdin.take();
        let mut rx = child.stdout.take().ok_or("映射进程没有状态通道")?;
        let mut s = Self {
            before: states(),
            child,
            pipe,
            layout: Some(layout),
            raw_source: false,
            last: [0; 12],
            last_raw: [0; 64],
            at: Instant::now(),
        };
        s.write([0; 12])?;
        let (tx, out) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let mut ack = [0; 6];
            let _ = tx.send(rx.read_exact(&mut ack).is_ok() && ack == *b"READY\n");
        });
        if out.recv_timeout(Duration::from_secs(9)) != Ok(true) {
            return Err("虚拟手柄启动失败，检查 USB/IP 及输出占用".into());
        }
        ACTIVE.store(true, SeqCst);
        Ok(s)
    }
    fn new_source() -> Res<Self> {
        *RELEASE_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *SOURCE_HID_ID.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let exe = crate::engine::verified("GIH.Mapped.exe")?;
        let mut child = Command::new(exe)
            .arg("--source-ds4")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(0x08000000)
            .spawn()
            .map_err(|e| e.to_string())?;
        let pipe = child.stdin.take();
        let rx = child.stdout.take().ok_or("虚拟源进程没有状态通道")?;
        let err_rx = child.stderr.take();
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
                let _ = err_tx.send(last_line);
            });
        }
        let init = neutral_ds4();
        let mut s = Self {
            before: states(),
            child,
            pipe,
            layout: None,
            raw_source: true,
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
        let hid_id = match out.recv_timeout(Duration::from_secs(12)).ok().flatten() {
            Some(id) => id,
            None => {
                let detail = err_out
                    .recv_timeout(Duration::from_millis(200))
                    .ok()
                    .filter(|s| !s.is_empty());
                return Err(match detail {
                    Some(d) => format!("虚拟源 DS4 启动失败（{d}）"),
                    None => "虚拟源 DS4 启动失败，检查 USB/IP 及输出占用".into(),
                });
            }
        };
        save_source_hid_id(&hid_id);
        if let Some(expected) = EXPECTED_CLOAK_ID
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            && !hid_id.eq_ignore_ascii_case(&expected)
        {
            return Err(format!(
                "虚拟源 DS4 实例 ID 变更（预期 {expected}，实际 {hid_id}），已更新缓存，请重试开启"
            ));
        }
        *SOURCE_HID_ID.lock().unwrap_or_else(|e| e.into_inner()) = Some(hid_id);
        ACTIVE.store(true, SeqCst);
        Ok(s)
    }
    fn write(&mut self, f: [u8; 12]) -> Res<()> {
        self.pipe
            .as_mut()
            .ok_or("输出已停止")?
            .write_all(&f)
            .map_err(|e| e.to_string())?;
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
        self.last_raw = *f;
        self.at = Instant::now();
        Ok(())
    }
    pub(super) fn send(&mut self, report: &[u8; 64]) -> Res<()> {
        if self.raw_source {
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
        ACTIVE.store(false, SeqCst);
        if self.raw_source {
            *SOURCE_HID_ID.lock().unwrap_or_else(|e| e.into_inner()) = None;
            let _ = self.write_raw(&neutral_ds4());
        } else {
            let _ = self.write([0; 12]);
        }
        drop(self.pipe.take());
        for _ in 0..250 {
            if let Ok(Some(status)) = self.child.try_wait() {
                let error = exit_error(status.code(), wait_detach(&self.before));
                *RELEASE_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = error;
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        let error = exit_error(None, wait_detach(&self.before));
        *RELEASE_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = error;
    }
}
// The USB/IP child can exit while Windows is still retiring the pad.
// Keep the USB reader guard through that interval. Always bound recovery.
pub(super) fn wait_detach(before: &[(u32, u16)]) -> bool {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        if virtual_counts() == Some([0; 3])
            && !states()
                .iter()
                .any(|x| !before.iter().any(|prev| prev.0 == x.0))
        {
            return true;
        }
        if Instant::now() >= until {
            return false;
        }
        thread::sleep(Duration::from_millis(20));
    }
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
    push_rumble(120, 80);
    scrub_runtime(true);
    assert!(cached_source_hid_id().is_none());
    assert!(!source_bridge());
    assert!(!started());
    assert!(source_hid_id().is_none());
    assert!(EXPECTED_CLOAK_ID.lock().unwrap_or_else(|e| e.into_inner()).is_none());
    assert_eq!(reports(), 0);
    assert_eq!(take_rumble(), None);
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

//! Studio owns the GIH DS4 reader. Start mapped output only after real input arrives.
pub(super) mod feedback;
#[cfg(test)]
mod relay_replay;
#[path = "raw_guard.rs"]
pub(super) mod raw_guard;
use super::{
    Guid, GyroReports, RawSample, Sample, Sony, checked_paths, native_hid::NativeReader,
    usb_transport::Reader,
};
use std::{
    sync::{Arc, Mutex, Weak},
    thread::JoinHandle,
    time::Instant,
};
#[cfg(test)]
const PREFIX: &str = r"USB\VID_054C&PID_09CC\";
const INTERFACE: Guid = Guid {
    a: 0x3a054f76,
    b: 0x7285,
    c: 0x4cf3,
    d: [0xa3, 0x63, 0x32, 0x0d, 0x32, 0xec, 0xba, 0x18],
};
pub(super) fn instance(path: &str) -> Option<String> {
    let (id, _) = path.strip_prefix(r"\\?\")?.split_once("#{")?;
    let id = id.replace('#', "\\").to_ascii_uppercase();
    let rest = id.strip_prefix(r"USB\VID_")?;
    let (vid, rest) = rest.split_once("&PID_")?;
    let (pid_part, serial) = rest.split_once('\\')?;
    let (pid, mi_ok) = match pid_part.split_once("&MI_") {
        Some((p, mi)) => (p, mi.len() == 2 && mi.bytes().all(|b| b.is_ascii_hexdigit())),
        None => (pid_part, true),
    };
    if vid.len() != 4
        || pid.len() != 4
        || !mi_ok
        || !vid.bytes().all(|b| b.is_ascii_hexdigit())
        || !pid.bytes().all(|b| b.is_ascii_hexdigit())
        || serial.is_empty()
        || serial.contains(['\\', '/', '\0'])
    {
        return None;
    }
    Some(id)
}
fn verified(path: &str) -> bool {
    let Some(id) = instance(path) else {
        return false;
    };
    let mut node = 0;
    let mut buffer = [0u16; 1024];
    let mut size = std::mem::size_of_val(&buffer) as u32;
    unsafe {
        if super::CM_Locate_DevNodeW(&mut node, super::wide(&id).as_ptr(), 0) != 0
            || super::CM_Get_DevNode_Registry_PropertyW(
                node,
                5,
                std::ptr::null_mut(),
                buffer.as_mut_ptr(),
                &mut size,
                0,
            ) != 0
            || !super::unwide(&buffer).eq_ignore_ascii_case("WinUSB")
        {
            return false;
        }
        let mut parents = vec![id];
        for _ in 0..12 {
            let mut parent = 0;
            if super::CM_Get_Parent(&mut parent, node, 0) != 0
                || super::CM_Get_Device_IDW(parent, buffer.as_mut_ptr(), buffer.len() as u32, 0)
                    != 0
            {
                return false;
            }
            let name = super::unwide(&buffer).to_ascii_uppercase();
            if name.starts_with("PCI\\") || name.starts_with("ACPI\\") {
                return parents
                    .last()
                    .is_some_and(|v| v.starts_with(r"USB\ROOT_HUB"))
                    && {
                        parents.push(name);
                        super::physical(&parents)
                    };
            }
            if !name.starts_with("USB\\") {
                return false;
            }
            parents.push(name);
            node = parent;
        }
    }
    false
}

enum State {
    Off,
    Message(String),
    Reading(Weak<Mutex<super::PreviewWindow>>),
}
static STATUS: Mutex<State> = Mutex::new(State::Off);
fn set(s: State) {
    *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = s
}
fn fresh(s: &Sample) -> Option<RawSample> {
    s.lock().ok()?.latest()
}
// Emergency pause disconnects the Steam-facing controller without changing drivers.
static INPUT_STOPPED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn input_stopped() -> bool {
    INPUT_STOPPED.load(std::sync::atomic::Ordering::Acquire)
}

pub(crate) fn stop_input(stop: bool) {
    INPUT_STOPPED.store(stop, std::sync::atomic::Ordering::Release);
    if stop { invalidate_output(); }
    super::nudge_scan();
}

pub(super) fn single_verified_interface() -> bool {
    checked_paths(INTERFACE, std::ptr::null())
        .is_some_and(|paths| matches!(paths.as_slice(), [path] if verified(path)))
}

pub(crate) fn attached() -> bool {
    checked_paths(INTERFACE, std::ptr::null()).is_none_or(|paths| !paths.is_empty())
}
pub(crate) fn live() -> bool {
    matches!(&*STATUS.lock().unwrap_or_else(|e|e.into_inner()),State::Reading(s) if s.upgrade().as_ref().and_then(fresh).is_some())
}
fn single_output(counts: Option<[usize; 3]>, slots: usize) -> bool {
    counts == Some([1, 0, 0]) && slots == 1
}

static OUTPUT_READY_CACHE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static PHYSICAL_CONNECTED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static PHYSICAL_KIND: std::sync::atomic::AtomicU8 =
    std::sync::atomic::AtomicU8::new(0);

// A real cable reconnect can occur while the neutral relay stays present.
static SOURCE_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn mark_connected() {
    SOURCE_EPOCH.fetch_add(1,std::sync::atomic::Ordering::Release);
    PHYSICAL_CONNECTED.store(true,std::sync::atomic::Ordering::Release);
}
pub(crate) fn source_epoch() -> u64 {
    if PHYSICAL_CONNECTED.load(std::sync::atomic::Ordering::Acquire) {
        SOURCE_EPOCH.load(std::sync::atomic::Ordering::Acquire)
    } else {0}
}

pub(crate) fn physical_kind() -> u8 {
    PHYSICAL_KIND.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn physical_label() -> Option<&'static str> {
    match physical_kind() {
        1 => Some("DualShock 4"),
        2 => Some("Switch Pro"),
        3 => Some("Xbox 360"),
        4 => Some("Xbox One"),
        5 => Some("USB 手柄"),
        6 => Some("DualSense"),
        7 => Some("DualSense Edge"),
        8 => Some("Switch 2 Pro"),
        9 => Some("Xbox (XInput)"),
        _ => None,
    }
}

pub fn physical_connected() -> bool {
    PHYSICAL_CONNECTED.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn clear_state() {
    set(State::Off);
    OUTPUT_READY_CACHE.store(false, std::sync::atomic::Ordering::SeqCst);
    PHYSICAL_CONNECTED.store(false, std::sync::atomic::Ordering::SeqCst);
    PHYSICAL_KIND.store(0, std::sync::atomic::Ordering::SeqCst);
}

pub(super) fn invalidate_output() {
    OUTPUT_READY_CACHE.store(false, std::sync::atomic::Ordering::SeqCst);
}

pub(super) fn refresh_output_ready() {
    let ready = output_ready_live();
    OUTPUT_READY_CACHE.store(ready, std::sync::atomic::Ordering::SeqCst);
}

/// Non-blocking cached readiness for UI threads (<0.001ms).
pub(crate) fn output_ready() -> bool {
    #[cfg(test)]
    {
        return output_ready_live();
    }
    #[cfg(not(test))]
    {
        super::mapped::started() && !super::mapped::pending() && !super::switcher::restoring()
            && OUTPUT_READY_CACHE.load(std::sync::atomic::Ordering::SeqCst)
    }
}

// The helper being alive is insufficient: wait for Windows to publish its pad.
pub(crate) fn output_ready_live() -> bool {
    if super::mapped::source_bridge() {
        return live()
            && !super::switcher::restoring()
            && super::mapped::started()
            && super::mapped::source_hid_id().is_some();
    }
    live()
        && !super::switcher::restoring()
        && super::mapped::started()
        && super::mapped::reports() > 0
        && (if super::mapped::model() == 1 {
            super::mapped::virtual_counts() == Some([0, 1, 0]) && super::mapped::states().is_empty()
        } else if super::mapped::model() == 2 {
            super::mapped::virtual_counts() == Some([0, 0, 1]) && super::mapped::states().is_empty()
        } else {
            single_output(
                super::mapped::virtual_counts(),
                super::mapped::states().len(),
            )
        })
        && raw_guard::verify().is_ok()
}

#[test]
fn readiness_requires_one_xbox_and_no_extra_outputs() {
    assert!(single_output(Some([1, 0, 0]), 1));
    for counts in [
        None,
        Some([0; 3]),
        Some([1, 1, 0]),
        Some([1, 0, 1]),
        Some([2, 0, 0]),
    ] {
        assert!(!single_output(counts, 1));
    }
    assert!(!single_output(Some([1, 0, 0]), 0));
    assert!(!single_output(Some([1, 0, 0]), 2));
}

pub(crate) fn status() -> Option<String> {
    let hidhide_only = super::switcher::is_hidhide_only();
    match &*STATUS.lock().unwrap_or_else(|e| e.into_inner()) {
        State::Off => None,
        State::Message(s) => Some(s.clone()),
        State::Reading(s) => Some(if super::mapped::source_bridge() && !physical_connected() {
            if hidhide_only {
                "HIDHIDE 预备屏蔽已就绪 · 中转手柄与虚拟输出手柄已在线，插入或蓝牙连接手柄即刻自动隐藏并接管".into()
            } else {
                "预备屏蔽已就绪 · 中转手柄与虚拟输出手柄已在线，插入实体手柄即刻自动接管屏蔽".into()
            }
        } else if s.upgrade().as_ref().and_then(fresh).is_some() {
            if hidhide_only {
                if let Some(hw) = physical_label() {
                    format!("HIDHIDE · Studio 白名单直读中（{hw} · 免换驱动）· Steam 已隔离真实手柄")
                } else {
                    "HIDHIDE · Studio 白名单直读中（免换驱动）· Steam 已隔离真实手柄".into()
                }
            } else if let Some(hw) = physical_label() {
                format!("WinUSB · Studio 独占直读中（{hw}）· 读写与只读重开均被拒绝")
            } else {
                "WinUSB · Studio 直读中 · 读写与只读重开均被拒绝".into()
            }
        } else if hidhide_only {
            "HIDHIDE · 等待有效手柄报告".into()
        } else {
            "WinUSB · 等待有效报告".into()
        }),
    }
}
#[derive(Default)]
pub(super) struct Direct {
    retry: Option<Instant>,
    retiring: Option<JoinHandle<Result<(), String>>>,
    worker: Option<(String, Sample, JoinHandle<Result<(), String>>)>,
}
impl Direct {
    // A mapped session must not silently reconnect after a failed read.
    // The caller owns driver restoration, including errors before READY.
    pub(super) fn scan_session(&mut self, other: Option<bool>) -> Result<(), String> {
        if self
            .worker
            .as_ref()
            .is_some_and(|(_, _, t)| t.is_finished())
        {
            let (_, _, worker) = self.worker.take().unwrap();
            worker.join().map_err(|_| "WinUSB 读取线程异常退出")??;
            return Err("WinUSB 会话提前结束".into());
        }
        let running = self.worker.is_some();
        self.scan(other);
        if running && self.worker.is_none() {
            return Err("WinUSB 设备状态改变，已终止本次映射".into());
        }
        Ok(())
    }
    pub(super) fn scan(&mut self, other: Option<bool>) {
        if input_stopped() { return; }
        const NATIVE: &str = "hidhide-only";
        if super::switcher::is_hidhide_only()
            && (super::mapped::source_bridge() || super::switcher::taking())
            && !super::switcher::restoring()
        {
            if let Some((old, _, thread)) = &self.worker
                && old == NATIVE
                && !thread.is_finished()
            {
                return;
            }
            if let Some((_, sample, worker)) = self.worker.take() {
                drop(sample);
                self.retiring = Some(worker);
            }
            if self.retiring.as_ref().is_some_and(|t| !t.is_finished()) {
                set(State::Message("正在释放旧的手柄读取句柄".into()));
                return;
            }
            if let Some(t) = self.retiring.take() {
                let _ = t.join();
            }
            let sample = Sample::default();
            let weak = Arc::downgrade(&sample);
            set(State::Reading(weak.clone()));
            let thread = std::thread::spawn(move || {
                let result = consume_hidhide(&weak);
                let mut status = STATUS.lock().unwrap_or_else(|e| e.into_inner());
                if matches!(&*status, State::Reading(active) if active.ptr_eq(&weak)) {
                    *status = match result.clone() {
                        Err(e)
                            if super::switcher::is_hidhide_only()
                                && !super::switcher::restoring()
                                && super::mapped::source_bridge() =>
                        {
                            State::Message(format!("HIDHIDE · {e}"))
                        }
                        _ => State::Off,
                    };
                }
                result
            });
            self.worker = Some((NATIVE.into(), sample, thread));
            return;
        }
        let result = checked_paths(INTERFACE, std::ptr::null());
        let paths = result.as_deref().unwrap_or_default();
        let candidate = match paths {
            _ if super::switcher::restoring() => {
                Err(State::Message("正在恢复 HID，已暂停直读".into()))
            }
            _ if result.is_none() || other.is_none() => {
                Err(State::Message("无法确认设备清单，已暂停直读".into()))
            }
            [] => Err(State::Off),
            [p] if other == Some(false) && verified(p) => Ok(p.clone()),
            [_] if other == Some(true) => {
                Err(State::Message("发现其他实体手柄，暂停 WinUSB 直读".into()))
            }
            [_] => Err(State::Message("WinUSB 设备身份或 USB 拓扑不匹配".into())),
            _ => Err(State::Message("发现多个 WinUSB 接口，未选择设备".into())),
        };
        if let Some((old, _, thread)) = &self.worker
            && old != NATIVE
            && !thread.is_finished()
        {
            if (super::mapped::source_bridge() || super::switcher::taking())
                && !super::switcher::restoring()
            {
                // Keep consume() alive across unplug/replug and cross-controller
                // hot-swaps (Xbox <-> PS <-> Switch); consume() owns reattaching
                // to any valid WinUSB interface while keeping Virtual A alive.
                return;
            }
            if candidate.as_ref().is_ok_and(|p| p == old) {
                return;
            }
        }
        if self
            .worker
            .as_ref()
            .is_some_and(|(_, _, t)| t.is_finished())
            && (candidate.is_ok() || super::mapped::source_bridge() || super::switcher::taking())
            && !super::switcher::restoring()
        {
            if self
                .retry
                .get_or_insert_with(Instant::now)
                .elapsed()
                .as_millis()
                < 1200
            {
                return;
            }
        }
        // Only gate retries of the exclusive output. A source bridge may coexist
        // with the Steam output and must not be blocked by its presence.
        if self.retry.is_some() && candidate.is_ok() && super::switcher::taking()
            && !super::mapped::source_bridge() && !super::switcher::restoring()
            && let Err(reason) = super::mapped::require_idle()
        {
            self.retry = Some(Instant::now());
            set(State::Message(reason));
            return;
        }
        self.retry = None;
        if let Some((_, sample, worker)) = self.worker.take() {
            drop(sample);
            self.retiring = Some(worker);
        }
        if self.retiring.as_ref().is_some_and(|t| !t.is_finished()) {
            set(State::Message("正在释放旧的 WinUSB 设备句柄".into()));
            return;
        }
        if let Some(t) = self.retiring.take() {
            let _ = t.join();
        }
        let path = match candidate {
            Ok(p) => Some(p),
            Err(_)
                if (super::mapped::source_bridge() || super::switcher::taking())
                    && !super::switcher::restoring()
                    && (super::mapped::source_bridge() || paths.is_empty()) =>
            {
                match paths { [p] if verified(p) => Some(p.clone()), _ => None }
            }
            Err(s) => {
                set(s);
                return;
            }
        };
        let sample = Sample::default();
        let weak = Arc::downgrade(&sample);
        let target = path.clone();
        set(State::Reading(weak.clone()));
        let thread = std::thread::spawn(move || {
            let result = consume(target.as_deref(), &weak);
            if let Err(ref e) = result {
                if !cfg!(test) {
                    crate::runtime_log::append(&crate::root().join("winusb-errors.log"), e);
                }
            }
            let mut status = STATUS.lock().unwrap_or_else(|e| e.into_inner());
            if matches!(&*status,State::Reading(active) if active.ptr_eq(&weak)) {
                *status = match result.clone() {
                    Err(e)
                        if !super::switcher::restoring()
                            && (super::switcher::taking() || attached()) =>
                    {
                        State::Message(format!("WinUSB · {e}"))
                    }
                    _ => State::Off,
                };
            }
            result
        });
        self.worker = Some((path.unwrap_or_default(), sample, thread));
    }
    pub(super) fn state(&self) -> Option<RawSample> {
        self.read(None)
    }
    pub(super) fn read(&self,events: Option<&mut Vec<RawSample>>) -> Option<RawSample> {
        let (_, s, t) = self.worker.as_ref()?;
        if t.is_finished() {
            return None;
        }
        let epoch=source_epoch();
        let mut events=events;
        let current=s.lock().ok()?.read(events.as_deref_mut());
        if let Some(out)=events {out.retain(|s|s.source_epoch==epoch);}
        current.filter(|s|s.source_epoch==epoch)
    }
}
fn decode(
    frame: &[u8; 64],
    prior: &crate::stick::State,
    gyro: &mut GyroReports,
) -> Option<RawSample> {
    let ((buttons, sticks), touch) = Sony::Ps4.read(frame, prior)?;
    Some(RawSample {
        source_epoch:source_epoch(),
        preview_buttons:0,
        model: Sony::Ps4,
        buttons,
        sticks,
        touch,
        gyro: gyro.observe(frame, Instant::now()),
    })
}
fn after_first_report<T: Send>(
    mut read: impl FnMut() -> Result<[u8; 64], String>,
    live: impl Fn() -> bool,
    launch: impl FnOnce() -> Result<T, String> + Send,
) -> Result<([u8; 64], T), String> {
    let mut latest =
        read().map_err(|e| format!("未收到首份 DS4 报告，请唤醒手柄或接回原端口 · {e}"))?;
    if latest[0] != 1 || !live() {
        return Err("首帧无效或采集已取消".into());
    }
    std::thread::scope(|scope| {
        let worker = scope.spawn(launch);
        while !worker.is_finished() {
            if !live() {
                return Err("启动输出期间已取消采集".into());
            }
            latest = read()?;
        }
        let launched = worker.join().map_err(|_| "映射启动线程异常")??;
        if !live() {
            return Err("输出启动时采集已取消".into());
        }
        Ok((latest, launched))
    })
}
fn is_virtual_source_a(pad_id: &str) -> bool {
    let up = pad_id.to_ascii_uppercase();
    super::mapped::source_hid_id()
        .as_deref()
        .is_some_and(|src| src.eq_ignore_ascii_case(pad_id))
        || up.contains("GIHSRCDS4")
        || up.contains("C1EA054CD4A1")
        || up.contains("A1D44C05EAC1")
}
mod paddles;
struct PhysicalGuard;
impl Drop for PhysicalGuard {
    fn drop(&mut self) {
        crate::motion_ms::end_sensor_session();
        PHYSICAL_CONNECTED.store(false, std::sync::atomic::Ordering::Relaxed);
        PHYSICAL_KIND.store(0, std::sync::atomic::Ordering::Relaxed);
        OUTPUT_READY_CACHE.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

fn consume(
    initial_path: Option<&str>,
    sink: &Weak<Mutex<super::PreviewWindow>>,
) -> Result<(), String> {
    let _reader_guard = super::switcher::reader_lock()?;
    let _phys_guard = PhysicalGuard;
    let mut paddles = paddles::Feed::default();
    let live = || !input_stopped() && sink.strong_count() > 0 && !super::switcher::restoring()
        && !super::switcher::is_hidhide_only();
    if !live() { return Ok(()) }
    let mut neutral = [0u8; 64];
    neutral[0] = 1;
    neutral[1..5].fill(128);
    neutral[5] = 8;
    neutral[35] = 0x80;
    neutral[39] = 0x80;

    let mut prior = [false; crate::stick::COUNT];
    let mut gyro = GyroReports::default();
    let (mut reader, mut output) = if super::mapped::source_bridge() {
        super::mapped::retry_reader_release()?;
        if !live() { return Ok(()) }
        // Use the actual reader before publishing the relay. Empty standby
        // keeps the previous identity alive with neutral heartbeats.
        let attached_r = initial_path
            .filter(|p| verified(p))
            .and_then(|p| Reader::open(p).ok());
        if !live() { return Ok(()) }
        let mut out = super::mapped::source_output(attached_r.as_ref().map(Reader::relay_kind))?;
        if !live() { return Ok(()) }
        if let Some(ref r) = attached_r {
            PHYSICAL_KIND.store(r.kind_code(), std::sync::atomic::Ordering::Relaxed);
            mark_connected();
        } else {
            PHYSICAL_KIND.store(0, std::sync::atomic::Ordering::Relaxed);
            PHYSICAL_CONNECTED.store(false, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(ref mut stream) = out {
            paddles.release();
            stream.send(&neutral)?;
        }
        if let Some(frame) = decode(&neutral, &prior, &mut gyro)
            && let Some(s) = sink.upgrade()
        {
            prior = frame.buttons;
            s.lock().map_err(|_| "预览已终止")?.publish(Instant::now(),frame);
        }
        refresh_output_ready();
        (attached_r, out)
    } else if let Some(path) = initial_path {
        let mut r = Reader::open(path)?;
        PHYSICAL_KIND.store(r.kind_code(), std::sync::atomic::Ordering::Relaxed);
        let id = instance(path).ok_or("设备路径无效")?;
        let current =
            checked_paths(INTERFACE, super::wide(&id).as_ptr()).ok_or("无法核对设备接口")?;
        if !verified(path)
            || current.len() != 1
            || !current[0].eq_ignore_ascii_case(path)
            || !super::checked_pads()
                .is_some_and(|v| v.iter().all(|(pad_id, _)| is_virtual_source_a(pad_id)))
        {
            return Err("设备清单变化，已停止读取".into());
        }
        // No virtual pad if a sleeping or disconnected device only enumerates.
        // Keep consuming the USB queue while Windows enumerates the output;
        // stale input from before READY must not reach the game.
        let (first, mut out) = after_first_report(
            || r.read(),
            live,
            || {
                raw_guard::verify()?;
                super::mapped::output()
            },
        )?;
        raw_guard::verify()?;
        mark_connected();
        if let Some(mut frame) = decode(&first, &prior, &mut gyro)
            && let Some(s) = sink.upgrade()
        {
            if let Some(ref mut stream) = out {
                stream.send(&first)?;
            }
            frame.preview_buttons=r.native_buttons();
            prior = frame.buttons;
            s.lock().map_err(|_| "预览已终止")?.publish(Instant::now(),frame);
        }
        (Some(r), out)
    } else {
        raw_guard::verify()?;
        let mut out = super::mapped::output()?;
        PHYSICAL_CONNECTED.store(false, std::sync::atomic::Ordering::Relaxed);
        if let Some(ref mut stream) = out {
            paddles.release();
            stream.send(&neutral)?;
        }
        if let Some(frame) = decode(&neutral, &prior, &mut gyro)
            && let Some(s) = sink.upgrade()
        {
            prior = frame.buttons;
            s.lock().map_err(|_| "预览已终止")?.publish(Instant::now(),frame);
        }
        (None, out)
    };
    let mut verified = Instant::now();
    let mut ms_ref = crate::motion_ms::mouse::Reference::default();
    while live() && (output.is_none() || super::switcher::taking()) {
        if reader.is_none() {
            let mut last_hb = Instant::now();
            let reattached = loop {
                if !live() || !super::switcher::taking() {
                    break None;
                }
                if last_hb.elapsed().as_millis() >= 250 {
                    if let Some(ref mut stream) = output {
                        paddles.release();
                        stream.send(&neutral)?;
                    }
                    if let Some(frame) = decode(&neutral, &prior, &mut gyro)
                        && let Some(s) = sink.upgrade()
                    {
                        s.lock().map_err(|_| "预览已终止")?.publish(Instant::now(),frame);
                    }
                    last_hb = Instant::now();
                }
                if let Some(paths) = checked_paths(INTERFACE, std::ptr::null_mut())
                    && let [path] = paths.as_slice()
                    && self::verified(path)
                    && let Ok(new_r) = Reader::open(path)
                    && live() && super::switcher::taking()
                {
                    PHYSICAL_KIND.store(new_r.kind_code(), std::sync::atomic::Ordering::Relaxed);
                    break Some(new_r);
                }
                std::thread::sleep(std::time::Duration::from_millis(40));
            };
            match reattached {
                Some(new_r) => {
                    super::mapped::follow_reader(&mut output, new_r.relay_kind())?;
                    if !live() { break; }
                    reader = Some(new_r);
                    if !cfg!(test) {
                        crate::runtime_log::append(&crate::root().join("Data/output-switch.log"),
                            "GIH WinUSB reader reattached");
                    }
                    mark_connected();
                    refresh_output_ready();
                    prior = [false; crate::stick::COUNT];
                    gyro = GyroReports::default();
                    ms_ref = Default::default();
                    verified = Instant::now();
                    continue;
                }
                None => break,
            }
        }
        if super::mapped::pending()
            && let Some(ref mut r) = reader
            && let Some(old) = output.take()
        {
            let (_, replaced) = after_first_report(
                || r.read(),
                live,
                move || super::mapped::replace_output(old),
            )?;
            output = replaced;
            raw_guard::verify()?;
            continue;
        }
        let Some(active) = reader.as_mut() else { continue };
        let pkt = match active.read_packet() {
            Ok(p) => p,
            Err(error) if output.is_some() && super::mapped::source_bridge() => {
                if !cfg!(test) && live() {
                    crate::runtime_log::append(&crate::root().join("Data/output-switch.log"),
                        &format!("GIH WinUSB reader interrupted: {error}"));
                }
                // Physical pad unplugged/re-enumerating while GIH shielding is active:
                // drop stale WinUSB handle, keep Virtual A + Steam + Virtual B alive
                // with neutral heartbeats, and seamlessly reattach in <40ms on replug.
                ms_ref = Default::default();
                PHYSICAL_CONNECTED.store(false, std::sync::atomic::Ordering::Relaxed);
                PHYSICAL_KIND.store(0, std::sync::atomic::Ordering::Relaxed);
                if let Some(ref mut stream) = output {
                    paddles.release();
                    stream.send(&neutral)?;
                }
                if let Some(frame) = decode(&neutral, &prior, &mut gyro)
                    && let Some(s) = sink.upgrade()
                {
                    prior = frame.buttons;
                    s.lock().map_err(|_| "预览已终止")?.publish(Instant::now(),frame);
                }
                // Clear held inputs before waiting for the old writer to drain.
                reader = None;
                continue;
            }
            Err(e) => return Err(e),
        };
        // A blocking read can finish after the owner starts restoring HID.
        if !live() || (output.is_some() && !super::switcher::taking()) { break; }
        let mut frame = decode(&pkt.frame, &prior, &mut gyro).ok_or("DS4 报告无效")?;
        crate::detection::input(pkt.frame[8],pkt.frame[9]);
        ms_ref.observe(&pkt.frame,pkt.ns1_subframes.as_ref(),pkt.dt_sec,pkt.has_imu,pkt.native_buttons);
        frame.preview_buttons=pkt.native_buttons;
        let scope = super::motion::observation();
        let Some(s) = sink.upgrade() else { break };
        if let Some(ref mut stream) = output {
            if !super::mapped::source_bridge() && verified.elapsed().as_millis() >= 100 {
                raw_guard::verify()?;
                verified = Instant::now();
            }
            let relay_bytes = pkt.frame;
            stream.send_physical(&relay_bytes, pkt.native_buttons)?;
            if let Some(at) = scope {
                super::motion::observe(at, &pkt, Some(&relay_bytes));
            }
            paddles.submit(pkt.native_buttons);
        } else if let Some(at) = scope {
            super::motion::observe(at, &pkt, None);
        }
        prior = frame.buttons;
        s.lock().map_err(|_| "预览已终止")?.publish(Instant::now(),frame);
    }
    Ok(())
}

fn consume_hidhide(sink: &Weak<Mutex<super::PreviewWindow>>) -> Result<(), String> {
    let _reader_guard = super::switcher::reader_lock()?;
    let _phys_guard = PhysicalGuard;
    let mut paddles = paddles::Feed::default();
    let live = || !input_stopped() && sink.strong_count() > 0 && !super::switcher::restoring()
        && super::switcher::is_hidhide_only() && super::switcher::taking();
    if !live() { return Ok(()) }
    let mut neutral = [0u8; 64];
    neutral[0] = 1;
    neutral[1..5].fill(128);
    neutral[5] = 8;
    neutral[35] = 0x80;
    neutral[39] = 0x80;

    let mut prior = [false; crate::stick::COUNT];
    let mut gyro = GyroReports::default();
    if !live() { return Ok(()) }
    let mut reader = NativeReader::open_any();
    if !live() { return Ok(()) }
    let mut output = super::mapped::source_output(reader.as_ref().map(NativeReader::relay_kind))?;
    if !live() { return Ok(()) }
    if let Some(ref r) = reader {
        PHYSICAL_KIND.store(r.kind_code(), std::sync::atomic::Ordering::Relaxed);
        mark_connected();
    } else {
        PHYSICAL_KIND.store(0, std::sync::atomic::Ordering::Relaxed);
        PHYSICAL_CONNECTED.store(false, std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(ref mut stream) = output {
        paddles.release();
        stream.send(&neutral)?;
    }
    if let Some(frame) = decode(&neutral, &prior, &mut gyro)
        && let Some(s) = sink.upgrade()
    {
        prior = frame.buttons;
        s.lock().map_err(|_| "预览已终止")?.publish(Instant::now(),frame);
    }
    refresh_output_ready();

    let mut ms_ref = crate::motion_ms::mouse::Reference::default();
    while live() {
        if reader.is_none() {
            let mut last_hb = Instant::now();
            let reattached = loop {
                if !live() {
                    break None;
                }
                if last_hb.elapsed().as_millis() >= 250 {
                    if let Some(ref mut stream) = output {
                        paddles.release();
                        stream.send(&neutral)?;
                    }
                    if let Some(frame) = decode(&neutral, &prior, &mut gyro)
                        && let Some(s) = sink.upgrade()
                    {
                        s.lock().map_err(|_| "预览已终止")?.publish(Instant::now(),frame);
                    }
                    last_hb = Instant::now();
                }
                if let Some(new_r) = NativeReader::open_any() && live() {
                    PHYSICAL_KIND.store(new_r.kind_code(), std::sync::atomic::Ordering::Relaxed);
                    break Some(new_r);
                }
                std::thread::sleep(std::time::Duration::from_millis(60));
            };
            match reattached {
                Some(new_r) => {
                    super::mapped::follow_reader(&mut output, new_r.relay_kind())?;
                    if !live() { break; }
                    reader = Some(new_r);
                    mark_connected();
                    refresh_output_ready();
                    prior = [false; crate::stick::COUNT];
                    gyro = GyroReports::default();
                    ms_ref = Default::default();
                    continue;
                }
                None => break,
            }
        }

        let Some(active) = reader.as_mut() else { continue };

        let pkt = match active.read_packet() {
            Ok(p) => p,
            Err(_) => {
                ms_ref = Default::default();
                PHYSICAL_CONNECTED.store(false, std::sync::atomic::Ordering::Relaxed);
                PHYSICAL_KIND.store(0, std::sync::atomic::Ordering::Relaxed);
                if let Some(ref mut stream) = output {
                    paddles.release();
                    stream.send(&neutral)?;
                }
                if let Some(frame) = decode(&neutral, &prior, &mut gyro)
                    && let Some(s) = sink.upgrade()
                {
                    prior = frame.buttons;
                    s.lock().map_err(|_| "预览已终止")?.publish(Instant::now(),frame);
                }
                // Clear held inputs before waiting for the old writer to drain.
                reader = None;
                continue;
            }
        };

        if !live() { break; }
        let mut frame = decode(&pkt.frame, &prior, &mut gyro).ok_or("DS4 报告无效")?;
        crate::detection::input(pkt.frame[8],pkt.frame[9]);
        ms_ref.observe(&pkt.frame,pkt.ns1_subframes.as_ref(),pkt.dt_sec,pkt.has_imu,pkt.native_buttons);
        frame.preview_buttons=pkt.native_buttons;
        let scope = super::motion::observation();
        let Some(s) = sink.upgrade() else { break };
        if let Some(ref mut stream) = output {
            let relay_bytes = pkt.frame;
            stream.send_physical(&relay_bytes, pkt.native_buttons)?;
            if let Some(at) = scope {
                super::motion::observe(at, &pkt, Some(&relay_bytes));
            }
            paddles.submit(pkt.native_buttons);
        } else if let Some(at) = scope {
            super::motion::observe(at, &pkt, None);
        }
        prior = frame.buttons;
        s.lock().map_err(|_| "预览已终止")?.publish(Instant::now(),frame);
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clear_state_resets_stale_status_and_physical_flags() {
        set(State::Message("HIDHIDE · 已停止".into()));
        OUTPUT_READY_CACHE.store(true, std::sync::atomic::Ordering::SeqCst);
        PHYSICAL_CONNECTED.store(true, std::sync::atomic::Ordering::SeqCst);
        PHYSICAL_KIND.store(1, std::sync::atomic::Ordering::SeqCst);
        assert!(status().is_some());
        clear_state();
        assert!(status().is_none());
        assert!(!physical_connected());
        assert!(physical_label().is_none());
        assert!(!OUTPUT_READY_CACHE.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn no_output_for_missing_or_invalid_input() {
        for sample in [Err("timeout".to_string()), Ok([0; 64])] {
            let result = after_first_report(
                || sample.clone(),
                || true,
                || -> Result<(), String> { panic!("no input") },
            );
            assert!(result.is_err());
        }
        let mut report = [0; 64];
        report[0] = 1;
        assert!(after_first_report(|| Ok(report), || false, || Ok(1)).is_err());
        assert_eq!(
            after_first_report(|| Ok(report), || true, || Ok(7)).unwrap(),
            (report, 7)
        );
    }
    #[test]
    fn cancellation_during_launch_never_releases_an_old_report() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let active = AtomicBool::new(true);
        let mut report = [0; 64];
        report[0] = 1;
        report[5] = 0x28;
        let result = after_first_report(
            || Ok(report),
            || active.load(Ordering::Acquire),
            || {
                active.store(false, Ordering::Release);
                Ok(7)
            },
        );
        assert!(result.is_err());
    }

    #[test]
    fn session_preserves_first_failure_without_retry() {
        let thread = std::thread::spawn(|| Err("first frame timeout".to_owned()));
        while !thread.is_finished() {
            std::thread::yield_now();
        }
        let mut direct = Direct::default();
        direct.worker = Some(("fake".into(), Sample::default(), thread));
        assert_eq!(
            direct.scan_session(Some(false)).unwrap_err(),
            "first frame timeout"
        );
        assert!(direct.worker.is_none() && direct.retry.is_none());
    }
    #[test]
    fn exact_usb_only() {
        assert_eq!(
            instance(r"\\?\usb#vid_054c&pid_09cc#A#{abc}").unwrap(),
            format!("{PREFIX}A")
        );
        for p in [
            r"\\?\hid#vid_054c&pid_09cc#A#{abc}",
            r"\\?\usb#vid_054c&pid_09cc0#A#{abc}",
            r"\\?\usb#vid_054c&pid_09cc##{abc}",
        ] {
            assert!(instance(p).is_none())
        }
    }
    #[test]
    fn replay_and_clear() {
        let mut b = [0u8; 64];
        b[0] = 1;
        b[1..5].copy_from_slice(&[0, 255, 255, 0]);
        b[5] = 8;
        b[6] = 0xc0;
        let mut gyro = GyroReports::default();
        let a = decode(&b, &[false; crate::stick::COUNT], &mut gyro).unwrap();
        assert_eq!(a.sticks, [-32768, 32512, 32512, -32768]);
        assert!(a.buttons[7] && a.buttons[8]);
        b[1..5].fill(128);
        b[6] = 0;
        let neutral = decode(&b, &a.buttons, &mut gyro).unwrap();
        assert!(!neutral.buttons.iter().any(|v| *v));
        b[0] = 2;
        assert!(decode(&b, &a.buttons, &mut gyro).is_none());
        let s = Sample::default();
        s.lock().unwrap().publish(Instant::now()-std::time::Duration::from_secs(1),a);
        assert!(fresh(&s).is_none())
    }
}

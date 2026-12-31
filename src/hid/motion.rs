//! Optional motion monitor. It never creates a relay, changes a controller's
//! report mode, or feeds samples into mapping, calibration or rumble.
mod sensors;
use super::{
    Origin, Sony, mapped, reader_task::ReaderTask, switcher, usb_transport::PhysicalPacket, winusb,
};
pub(crate) use sensors::{Axes, Packet};
use std::{
    fs::OpenOptions,
    io::Read,
    os::windows::fs::OpenOptionsExt,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Source {
    #[default]
    Physical,
    Relay,
    Output,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Route {
    Bridge { epoch: u64, model: i32, after: bool },
    Native(u64),
    Virtual(i32),
    Wait(Notice),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Notice {
    #[default]
    Searching,
    NoPad,
    Unsupported,
    NoRelay,
    NoOutput,
    Ambiguous,
    Unavailable,
    Quiet,
    Live,
}

fn route(source: Source, virtual_model: i32) -> Route {
    if source == Source::Output {
        return match virtual_model {
            2..=6 => Route::Virtual(virtual_model),
            1 => Route::Wait(Notice::Unsupported),
            _ => Route::Wait(Notice::NoOutput),
        };
    }
    if switcher::restoring() {
        return Route::Wait(Notice::Searching);
    }
    let after = source == Source::Relay;
    if after && !mapped::source_bridge() {
        return Route::Wait(Notice::NoRelay);
    }
    let epoch = winusb::source_epoch();
    if epoch != 0 {
        let model = match winusb::physical_kind() {
            1 => 2,
            2 => 6,
            6 => 4,
            7 => 5,
            8 => 3,
            _ => return Route::Wait(Notice::Unsupported),
        };
        return Route::Bridge {
            epoch,
            model,
            after,
        };
    }
    if after || mapped::source_bridge() || switcher::taking() {
        Route::Wait(Notice::NoPad)
    } else {
        Route::Native(crate::physical::revision())
    }
}

// The bridge only checks one relaxed flag while idle. In an active session
// neither a slow UI nor a full queue can hold up the device forwarding loop.
const CAPACITY: usize = 2048;
const PREVIEW_KEY: &str = "studio:motion";
struct Sender {
    tx: SyncSender<Event>,
    lost: Arc<AtomicU64>,
}
impl Sender {
    fn send(&self, event: Event) {
        if self.tx.try_send(event).is_err() {
            self.lost.fetch_add(1, Ordering::Relaxed);
        }
    }
}

enum Event {
    Device(i32, usize),
    State(Notice),
    Data(Packet),
}

struct Tap {
    epoch: u64,
    after: bool,
    since: Instant,
    sender: Sender,
}
static ARMED: AtomicBool = AtomicBool::new(false);
static TAP: Mutex<Option<Tap>> = Mutex::new(None);

#[inline]
pub(super) fn observation() -> Option<Instant> {
    ARMED.load(Ordering::Relaxed).then(Instant::now)
}
pub(super) fn observe(at: Instant, pkt: &PhysicalPacket, relay: Option<&[u8; 64]>) {
    if !pkt.has_imu {
        return;
    }
    let Ok(locked) = TAP.try_lock() else {
        return;
    };
    let Some(t) = locked.as_ref() else {
        return;
    };
    if at < t.since || t.epoch != winusb::source_epoch() {
        return;
    }
    let selected = if t.after {
        let Some(b) = relay else {
            return;
        };
        Some(b)
    } else {
        None
    };
    if let Some(p) = Packet::bridge(at, pkt, selected) {
        t.sender.send(Event::Data(p));
    }
}

struct Link {
    reader: Option<ReaderTask>,
    sink: Receiver<Event>,
    lost: Arc<AtomicU64>,
    since: Instant,
}
impl Link {
    fn open(route: Route, device: usize) -> Option<Self> {
        let (tx, sink) = mpsc::sync_channel(CAPACITY);
        let lost = Arc::new(AtomicU64::new(0));
        let sender = Sender {
            tx,
            lost: lost.clone(),
        };
        let since = Instant::now();
        let reader = match route {
            Route::Bridge { epoch, after, .. } => {
                let mut slot = TAP.lock().unwrap_or_else(|e| e.into_inner());
                if slot.is_some() {
                    return None;
                }
                *slot = Some(Tap {
                    epoch,
                    after,
                    since,
                    sender,
                });
                ARMED.store(true, Ordering::Release);
                None
            }
            Route::Native(_) | Route::Virtual(_) => {
                // Screenshot fixtures must never enumerate or open a real HID,
                // even when they invoke Start before installing the fake trace.
                if std::env::args_os().any(|arg| arg == "--smoke") {
                    return None;
                }
                Some(ReaderTask::start_preview(PREVIEW_KEY, move |stop| {
                    if let Err(status) = read_device(route, device, &sender, stop) {
                        sender.send(Event::State(status));
                    }
                })?)
            }
            Route::Wait(_) => return None,
        };
        Some(Self {
            reader,
            sink,
            lost,
            since,
        })
    }
}
impl Drop for Link {
    fn drop(&mut self) {
        if self.reader.is_none() {
            let mut slot = TAP.lock().unwrap_or_else(|e| e.into_inner());
            if slot
                .as_ref()
                .is_some_and(|t| Arc::ptr_eq(&self.lost, &t.sender.lost))
            {
                ARMED.store(false, Ordering::Release);
                *slot = None;
            }
        }
    }
}

fn model(id: &str) -> Option<i32> {
    match super::product(id)? {
        (0x054c, 0x05c4 | 0x09cc) => Some(2),
        (0x054c, 0x0ce6) => Some(4),
        (0x054c, 0x0df2) => Some(5),
        (0x057e, 0x2009) => Some(6),
        (0x057e, 0x2069) => Some(3),
        _ => None,
    }
}

fn virtual_candidate(
    id: &str,
    parents: &[String],
    bus: bool,
    want: i32,
    source: Option<&str>,
) -> bool {
    model(id) == Some(want)
        && !source.is_some_and(|src| src.eq_ignore_ascii_case(id))
        && !["C1EA054CD4A1", "A1D44C05EAC1", "GIHSRCDS4"]
            .iter()
            .any(|tag| id.contains(tag) || parents.iter().any(|s| s.contains(tag)))
        && matches!(super::origin(id, parents, bus), Origin::UsbIp(1 | 2))
}

fn read_device(
    route: Route,
    device: usize,
    sender: &Sender,
    stop: &AtomicBool,
) -> Result<(), Notice> {
    let mut choices = Vec::new();
    let native = matches!(route, Route::Native(_));
    if native {
        let list = super::cached_pads_opt().ok_or(Notice::Searching)?;
        let mut no_device = true;
        for (id, path) in list
            .into_iter()
            .filter(|(id, _)| crate::physical::allows(id))
        {
            no_device = false;
            if let Some(m) = model(&id) {
                choices.push((id, path, m));
            }
        }
        for (id, path) in super::gordon::online().filter(|(id, _)| crate::physical::allows(id)) {
            choices.push((id, path, 7));
        }
        if choices.is_empty() {
            return Err(if no_device {
                Notice::NoPad
            } else {
                Notice::Unsupported
            });
        }
        choices.sort_by(|a, b| a.0.cmp(&b.0));
    } else if let Route::Virtual(want) = route {
        let source = mapped::source_hid_id();
        for path in super::checked_interfaces(std::ptr::null()).ok_or(Notice::Unavailable)? {
            if stop.load(Ordering::Acquire) {
                return Ok(());
            }
            let Some(id) = super::interface_id(&path) else {
                continue;
            };
            if model(&id) != Some(want) {
                continue;
            }
            if let Some((parents, bus)) = super::ancestry(&id)
                && virtual_candidate(&id, &parents, bus, want, source.as_deref())
            {
                choices.push((id, path, want));
            }
        }
        if choices.is_empty() {
            return Err(Notice::NoOutput);
        }
        if choices.len() != 1 {
            return Err(Notice::Ambiguous);
        }
    }
    if choices.is_empty() || stop.load(Ordering::Acquire) {
        return Ok(());
    }
    let (id, path, m) = &choices[device % choices.len()];
    let is_live = || {
        !stop.load(Ordering::Acquire)
            && (!native
                || (route == Route::Native(crate::physical::revision())
                    && !mapped::source_bridge()
                    && !switcher::taking()
                    && !switcher::restoring()))
    };
    if !is_live() {
        return Ok(());
    }
    // Offer the other physical devices even if the first handle is busy.
    sender.send(Event::Device(*m, choices.len()));
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(3)
        .open(path)
        .map_err(|_| Notice::Unavailable)?;
    let mut decoder = sensors::Decoder::default();
    if let Some(sony) = Sony::model(id) {
        if !native {
            if !super::output::matches_studio_output(&file, sony) {
                return Err(Notice::Unavailable);
            }
        } else if super::inspect(id).is_some_and(|p| {
            p.iter().any(|s| s.starts_with("USB\\VID_")) && !p.iter().any(|s| s.starts_with("BTH"))
        }) {
            // Only query factory calibration for wired devices. On Bluetooth
            // requesting a feature can switch the controller into enhanced mode.
            decoder.calibration = super::output::read_motion_calibration(&file, sony);
        }
    }
    if !is_live() {
        return Ok(());
    }
    let mut buf = [0u8; 512];
    while is_live() {
        let n = file.read(&mut buf).map_err(|_| Notice::Unavailable)?;
        let at = Instant::now();
        if n == 0 {
            return Err(Notice::Unavailable);
        }
        if !is_live() {
            break;
        }
        // A wireless channel remains open after its controller turns off.
        if *m == 7
            && (buf[..n].starts_with(&[0, 1, 0, 3, 1, 1]) || buf[..n].starts_with(&[1, 0, 3, 1, 1]))
        {
            return Err(Notice::NoPad);
        }
        if let Some(packet) = decoder.decode(*m, &buf[..n], at) {
            sender.send(Event::Data(packet));
        }
    }
    Ok(())
}

/// Owned by the open view only. A new route always gets a new queue. A late
/// read after disconnection can never be delivered to the new controller.
#[derive(Default)]
pub(crate) struct Capture {
    route: Option<Route>,
    link: Option<Link>,
    retry: Option<Instant>,
    device: usize,
    pub devices: usize,
    pub model: i32,
    pub notice: Notice,
    pub lost: u64,
    pub generation: u64,
    last: Option<Instant>,
}
impl Capture {
    pub fn next_device(&mut self) {
        *self = Self {
            device: (self.device + 1) % self.devices.max(1),
            generation: self.generation,
            ..Default::default()
        };
    }
    pub fn index(&self) -> usize {
        self.device % self.devices.max(1)
    }
    /// Subscribe immediately when a bridge is already streaming.
    pub fn subscribe_bridge(&mut self, source: Source) -> bool {
        let target = route(source, 0);
        if matches!(target, Route::Bridge { .. }) {
            self.prepare(target, Instant::now());
            return true;
        }
        false
    }

    /// Schedule a dedicated reader for the final selection.
    pub fn prime(&mut self, source: Source, output: i32) {
        self.prepare(route(source, output), Instant::now());
    }

    fn prepare(&mut self, target: Route, now: Instant) {
        if self.route != Some(target) {
            self.link = None;
            self.route = Some(target);
            self.generation = self.generation.wrapping_add(1);
            self.notice = Notice::Searching;
            self.model = 0;
            self.devices = 0;
            self.lost = 0;
            self.retry = None;
            self.last = None;
        }
        if let Route::Wait(status) = target {
            self.notice = status;
            return;
        }
        if self.link.is_none() {
            if self.retry.is_some_and(|when| now < when) {
                return;
            }
            self.link = Link::open(target, self.device);
            if self.link.is_none() {
                self.retry = Some(now + Duration::from_secs(1));
                self.notice = Notice::Unavailable;
                return;
            }
            if let Route::Bridge { model, after, .. } = target {
                self.model = if after { 2 } else { model };
            }
        }
    }

    pub fn poll(
        &mut self,
        source: Source,
        output: i32,
        now: Instant,
        mut consume: impl FnMut(u64, Packet),
    ) {
        self.prepare(route(source, output), now);
        let Some(link) = self.link.as_ref() else {
            return;
        };
        for event in link.sink.try_iter().take(CAPACITY) {
            match event {
                Event::Device(m, n) => {
                    self.model = m;
                    self.devices = n;
                    self.notice = Notice::Searching;
                }
                Event::State(s) => self.notice = s,
                Event::Data(p) => {
                    self.last = Some(p.at);
                    self.notice = Notice::Live;
                    consume(self.generation, p);
                }
            }
        }
        self.lost = link.lost.load(Ordering::Relaxed);
        if link.reader.as_ref().is_some_and(ReaderTask::is_finished) {
            // The worker can finish just after drain. Always retry with a
            // new queue, discarding the dead device's samples and offset.
            self.link = None;
            self.last = None;
            if self.notice == Notice::Live {
                self.notice = Notice::NoPad;
            }
            if self.notice != Notice::Unavailable {
                self.model = 0;
                self.devices = 0;
            }
            self.generation = self.generation.wrapping_add(1);
            self.retry = Some(now + Duration::from_secs(1));
        } else if now.saturating_duration_since(self.last.unwrap_or(link.since))
            > Duration::from_millis(700)
        {
            self.notice = Notice::Quiet;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::usb_transport::PhysicalPacket;
    use super::*;
    #[test]
    #[ignore = "requires one powered first-generation Steam Controller with gyro enabled in Steam"]
    fn live_gordon_motion() {
        let paths = super::super::checked_interfaces(std::ptr::null()).unwrap();
        super::super::gordon::scan(&paths);
        std::thread::sleep(Duration::from_secs(3));
        let mut candidates = super::super::gordon::online();
        let (_, path) = candidates.next().expect("No powered Gordon channel");
        assert!(
            candidates.next().is_none(),
            "Select a single Gordon controller"
        );
        let (tx, rx) = mpsc::sync_channel(512);
        let _task = ReaderTask::start("test:gordon-live", move |stop| {
            let mut file = OpenOptions::new()
                .read(true)
                .share_mode(3)
                .open(path)
                .unwrap();
            let mut decoder = sensors::Decoder::default();
            let mut buf = [0; 128];
            while !stop.load(Ordering::Acquire) {
                let Ok(n @ 1..) = file.read(&mut buf) else {
                    break;
                };
                let p = decoder.decode(7, &buf[..n], Instant::now());
                if tx.send(p).is_err() {
                    break;
                }
            }
        })
        .expect("start live six-axis capture");
        println!("Gordon six-axis capture started for 15 s");
        let start = Instant::now();
        let (mut reports, mut samples) = (0u32, 0u32);
        let (mut gyro, mut accel) = (0.0_f32, 0.0_f32);
        let mut moving = 0;
        while start.elapsed() < Duration::from_secs(15) {
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(packet) => {
                    reports += 1;
                    if let Some(p) = packet {
                        let sample = p.points[0];
                        samples += 1;
                        let speed = sample.gyro.length();
                        if speed >= 5.0 {
                            moving += 1;
                        }
                        gyro = gyro.max(speed);
                        accel = accel.max(sample.accel.length());
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        println!(
            "Gordon reports={reports} imu_samples={samples} max_gyro_dps={gyro:.3} max_accel_g={accel:.3} moving_samples={moving}"
        );
        assert!(
            samples > 1 && accel > 0.1 && gyro > 0.,
            "missing live six-axis reports"
        );
    }
    #[test]
    fn only_the_requested_virtual_model_can_be_a_sensor_source() {
        let id = r"HID\VID_054C&PID_09CC\OUTPUT";
        let relay = r"HID\VID_054C&PID_09CC\GIHSRCDS4";
        let usb = vec![r"ROOT\USBIP_WIN2\UDE".to_owned()];
        assert!(virtual_candidate(id, &usb, true, 2, None));
        assert!(!virtual_candidate(id, &usb, true, 2, Some(id)));
        assert!(!virtual_candidate(relay, &usb, true, 2, None));
        assert!(!virtual_candidate(id, &usb, false, 2, None));
        assert!(!virtual_candidate(id, &usb, true, 4, None));
        assert!(!virtual_candidate(
            id,
            &[r"USB\VID_054C&PID_09CC\C1EA054CD4A1".into()],
            true,
            2,
            None
        ));
        assert_eq!(route(Source::Output, 1), Route::Wait(Notice::Unsupported));
        assert_eq!(route(Source::Output, 0), Route::Wait(Notice::NoOutput));
        for (id, n) in [
            (r"HID\VID_054C&PID_0CE6\b", 4),
            (r"HID\VID_054C&PID_0DF2\b", 5),
            (r"HID\VID_057E&PID_2009\b", 6),
            (r"HID\VID_057E&PID_2069\b", 3),
        ] {
            assert!(virtual_candidate(id, &usb, true, n, None));
        }
    }
    #[test]
    fn a_retiring_preview_arms_the_next_source_without_a_second_read() {
        let (began, started) = std::sync::mpsc::channel();
        let (release, hold) = std::sync::mpsc::channel();
        let worker = ReaderTask::start(PREVIEW_KEY, move |_| {
            began.send(()).unwrap();
            // Stand in for the interval after cancellation and before exit.
            let _ = hold.recv_timeout(Duration::from_secs(5));
        })
        .unwrap();
        started.recv_timeout(Duration::from_secs(3)).unwrap();
        drop(worker);
        let mut cap = Capture::default();
        let now = Instant::now();
        for i in 0..3 {
            cap.prepare(Route::Virtual(2), now + Duration::from_millis(i * 33));
            assert_eq!(cap.notice, Notice::Searching);
            let reader = cap.link.as_ref().unwrap().reader.as_ref().unwrap();
            assert!(!reader.is_finished() && cap.retry.is_none());
            assert_eq!(cap.generation, 1);
        }
        // Cancel the pending selection before the stand-in is released.
        // It must never enumerate an actual gamepad during this test.
        drop(cap);
        release.send(()).unwrap();
        let until = Instant::now() + Duration::from_secs(3);
        while ReaderTask::retiring(PREVIEW_KEY) {
            assert!(Instant::now() < until);
            std::thread::yield_now();
        }
        super::super::reader_task::reap();
    }

    #[test]
    fn bridge_is_disarmed_on_drop_and_never_blocks_on_a_full_preview() {
        assert!(observation().is_none());
        let route = Route::Bridge {
            epoch: winusb::source_epoch(),
            model: 2,
            after: true,
        };
        let mut raw = PhysicalPacket {
            frame: [0; 64],
            native_buttons: 0,
            ns1_subframes: None,
            dt_sec: Some(0.001),
            has_imu: true,
        };
        raw.frame[13..15].copy_from_slice(&160i16.to_le_bytes());
        raw.frame[21..23].copy_from_slice(&8192i16.to_le_bytes());
        let mut post = raw.frame;
        post[13..15].copy_from_slice(&480i16.to_le_bytes());
        let before = Instant::now() - Duration::from_secs(1);
        // A report sent after subscription but before the first display tick
        // must survive that tick. Test the same helper used on a click.
        let mut eager = Capture::default();
        eager.prepare(route, Instant::now());
        observe(observation().unwrap(), &raw, Some(&post));
        eager.prepare(route, Instant::now());
        let Event::Data(sample) = eager.link.as_ref().unwrap().sink.try_recv().unwrap() else {
            panic!("lost first report before first redraw")
        };
        assert_eq!(sample.points[0].gyro.x, 30.);
        drop(eager);
        assert!(observation().is_none());
        let link = Link::open(route, 0).unwrap();
        let at = observation().unwrap();
        assert!(Link::open(route, 0).is_none());
        observe(before, &raw, Some(&post));
        observe(at, &raw, None);
        raw.has_imu = false;
        observe(at, &raw, Some(&post));
        raw.has_imu = true;
        assert!(link.sink.try_recv().is_err());
        let guard = TAP.lock().unwrap();
        observe(at, &raw, Some(&post));
        drop(guard);
        assert!(link.sink.try_recv().is_err());
        for _ in 0..CAPACITY + 19 {
            observe(at, &raw, Some(&post));
        }
        let Event::Data(p) = link.sink.try_recv().unwrap() else {
            panic!("missing relay frame")
        };
        assert_eq!(p.points[0].gyro.x, 30.);
        assert_eq!(link.lost.load(Ordering::Relaxed), 19);
        drop(link);
        assert!(observation().is_none());
        assert!(TAP.lock().unwrap().is_none());
        for i in 0..128 {
            let route = Route::Bridge {
                epoch: winusb::source_epoch(),
                model: 2,
                after: i % 2 == 1,
            };
            let next = Link::open(route, 0).unwrap();
            let at = observation().unwrap();
            assert!(next.sink.try_recv().is_err());
            observe(at, &raw, Some(&post));
            let Event::Data(p) = next.sink.try_recv().unwrap() else {
                panic!("missing IMU frame")
            };
            assert_eq!(p.points[0].gyro.x, if i % 2 == 1 { 30. } else { 10. });
            drop(next);
            assert!(observation().is_none());
        }
    }
}

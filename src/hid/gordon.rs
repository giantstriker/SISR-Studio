//! Steam Controller (Gordon). Steam owns configuration and haptics.
//! Recover stalled raw motion only on the active channel. Never pass a receiver or its keyboard/mouse to
//! the ordinary gamepad inventory, HidHide or the WinUSB driver switcher.
use super::{Touch, reader_task::ReaderTask};
use crate::stick;
use std::{
    io::Read,
    os::windows::fs::OpenOptionsExt,
    sync::{Arc, Mutex, atomic::Ordering},
    time::{Duration, Instant},
};

pub(crate) const NAME: &str = "Steam Controller (一代)";
pub(crate) const TYPE: &str = "controller_steamcontroller_gordon";

#[derive(Default, Clone, Copy)]
pub(crate) struct State {
    pub keys: stick::State,
    pub axes: stick::Axes,
    pub extra: u32,
    pub touch: Touch,
    pub clicks: [bool; 2],
    pub gyro: bool,
}

fn channel(id: &str) -> bool {
    let hw = id.split('\\').nth(1).unwrap_or("");
    let mi = hw.split('&').find_map(|s| s.strip_prefix("MI_"));
    matches!(
        (super::product(id), mi),
        (Some((0x28de, 0x1142)), Some("01" | "02" | "03" | "04"))
            | (Some((0x28de, 0x1102)), Some("02"))
    ) && !hw.contains("&COL")
}

#[derive(Default)]
struct Decoder {
    prev: State,
    left: (i16, i16),
}
impl Decoder {
    fn read(&mut self, report: &[u8]) -> Option<State> {
        // Windows prepends the zero report ID to the 64-byte Valve packet.
        let r = match report {
            [0, rest @ ..] if rest.len() == 64 => rest,
            raw if raw.len() == 64 => raw,
            _ => return None,
        };
        if r[..4] != [1, 0, 1, 60] {
            return None;
        }
        let (a, b, c) = (r[8], r[9], r[10]);
        let mut s = State {
            gyro: super::usb_transport::has_motion(&r[28..40]),
            ..State::default()
        };
        s.keys[..17].copy_from_slice(&[
            a & 128 != 0,
            a & 32 != 0,
            a & 64 != 0,
            a & 16 != 0,
            b & 16 != 0,
            b & 32 != 0,
            b & 64 != 0,
            c & 64 != 0,
            false,
            a & 8 != 0,
            a & 4 != 0,
            b & 1 != 0,
            b & 8 != 0,
            b & 4 != 0,
            b & 2 != 0,
            a & 2 != 0 || r[11] > 30,
            a & 1 != 0 || r[12] > 30,
        ]);
        s.extra = (u32::from(b & 128 != 0) << 5) | (u32::from(c & 1 != 0) << 6);
        s.clicks = [c & 2 != 0, c & 4 != 0];
        s.touch.click = s.clicks.iter().any(|v| *v);
        let axis = |i: usize| i16::from_le_bytes([r[i], r[i + 1]]);
        let xy = (axis(16), axis(18));
        // Left trackpad and stick alternate on the same two axes.
        let both = c & 128 != 0;
        if c & 8 != 0 {
            self.left = xy;
            if both {
                s.axes = self.prev.axes;
            }
        } else {
            s.axes = [xy.0, xy.1.saturating_neg(), 0, 0];
            if !both {
                self.left = (0, 0);
            }
        }
        let norm = |v: i16| (v as f32 + 32768.) / 65536.;
        if c & 8 != 0 || both || s.clicks[0] {
            s.touch.add(norm(self.left.0) * 0.5, 1. - norm(self.left.1));
        }
        if c & 16 != 0 || s.clicks[1] {
            s.touch.add(0.5 + norm(axis(20)) * 0.5, 1. - norm(axis(22)));
        }
        stick::preview(s.axes, &self.prev.keys, &mut s.keys);
        self.prev = s;
        Some(s)
    }
}

#[derive(Default)]
struct Feed {
    seen: Option<Instant>,
    latest: Option<(Instant, State)>,
    taps: State,
}
impl Feed {
    fn packet(&mut self, decoder: &mut Decoder, report: &[u8], now: Instant) {
        if let Some(s) = decoder.read(report) {
            self.push(now, s);
            return;
        }
        // An idle wireless pad sends a battery heartbeat about once a
        // second. Empty receiver channels also send *offline* notifications.
        let raw = match report {
            [0, rest @ ..] if rest.len() == 64 => rest,
            raw if raw.len() == 64 => raw,
            _ => return,
        };
        match raw {
            [1, 0, 4, 11, ..] | [1, 0, 3, 1, 2, ..] => self.seen = Some(now),
            [1, 0, 3, 1, 1, ..] => {
                *self = Self::default();
                *decoder = Decoder::default();
            }
            _ => {}
        }
    }
    fn push(&mut self, now: Instant, s: State) {
        self.seen = Some(now);
        if self
            .latest
            .is_none_or(|(at, _)| now.duration_since(at) > Duration::from_millis(500))
        {
            self.taps = State::default();
        }
        for (k, v) in self.taps.keys.iter_mut().zip(s.keys) {
            *k |= v;
        }
        self.taps.extra |= s.extra;
        for (k, v) in self.taps.clicks.iter_mut().zip(s.clicks) {
            *k |= v;
        }
        self.latest = Some((now, s));
    }
    fn read(&mut self, consume: bool) -> Option<State> {
        if self.seen?.elapsed() > Duration::from_secs(3) {
            return None;
        }
        let Some((_, mut s)) = self
            .latest
            .filter(|(at, _)| at.elapsed() <= Duration::from_millis(500))
        else {
            return Some(State::default());
        };
        if consume {
            let taps = std::mem::take(&mut self.taps);
            for (k, v) in s.keys.iter_mut().zip(taps.keys) {
                *k |= v;
            }
            s.extra |= taps.extra;
            for (k, v) in s.clicks.iter_mut().zip(taps.clicks) {
                *k |= v;
            }
            s.touch.click = s.clicks.iter().any(|v| *v);
        }
        Some(s)
    }
}
static MOTION_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn set_motion_active(enabled: bool) {
    MOTION_ACTIVE.store(enabled, Ordering::Release);
}

#[derive(Default)]
struct StalledMotion {
    last: Option<([u8; 12], u32, Instant)>,
    same: u16,
    attempted: Option<Instant>,
}

impl StalledMotion {
    fn due(&mut self, report: &[u8], now: Instant) -> bool {
        // Windows adds report ID zero. Do not interpret link or battery packets as samples.
        let [0, 1, 0, 1, 60, ..] = report else {
            return false;
        };
        if report.len() != 65 || report[12] < 16 {
            self.last = None;
            self.same = 0;
            return false;
        }
        let seq = u32::from_le_bytes(report[5..9].try_into().unwrap());
        let axes = report[29..41].try_into().unwrap();
        let prior = self.last.replace((axes, seq, now));
        if prior.is_some_and(|(a, n, t)| {
            n != seq && a == axes && now.duration_since(t) < Duration::from_millis(80)
        }) {
            self.same = self.same.saturating_add(1);
        } else {
            self.same = 0;
        }
        if self.same < 15
            || self
                .attempted
                .is_some_and(|t| now.duration_since(t) < Duration::from_secs(2))
        {
            return false;
        }
        self.same = 0;
        self.attempted = Some(now);
        true
    }
}

// Six little-endian i16 values, excluding report ID, quaternion and battery.
fn motion_words(report: &[u8]) -> Option<[u32; 3]> {
    let raw = match report {
        [0, rest @ ..] if rest.len() == 64 => rest,
        raw if raw.len() == 64 => raw,
        _ => return None,
    };
    if raw[..4] != [1,0,1,60] || !super::usb_transport::has_motion(&raw[28..40]) {
        return None;
    }
    Some(std::array::from_fn(|i| {
        let k = 28 + 4*i;
        u32::from_le_bytes(raw[k..k+4].try_into().unwrap())
    }))
}

#[test]
fn only_state_packets_supply_gordon_motion() {
    let mut p = [0u8;65];
    p[..5].copy_from_slice(&[0,1,0,1,60]);
    assert_eq!(motion_words(&p),None);
    p[29]=1; p[36]=2; p[40]=255;
    assert_eq!(motion_words(&p),Some([1,2<<24,255<<24]));
    assert_eq!(motion_words(&p),motion_words(&p[1..]));
    p[3]=4;
    assert_eq!(motion_words(&p),None);
}

fn resume_motion(path: &str, id: &str) {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "hid")]
    unsafe extern "system" {
        fn HidD_SetFeature(handle: *mut std::ffi::c_void, data: *mut u8, size: u32) -> u8;
    }
    let Ok(file) = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(3)
        .open(path)
    else {
        return;
    };
    if !MOTION_ACTIVE.load(Ordering::Acquire)
        || !crate::physical::allows(id)
        || crate::physical::busy()
    {
        return;
    }
    // Valve SET_SETTINGS_VALUES, one volatile SETTING_IMU_MODE tuple.
    // Raw accelerometer + gyroscope only. No flash write or changes to bindings.
    let mut buf = [0u8; 65];
    buf[..6].copy_from_slice(&[0, 0x87, 3, 48, 0x08 | 0x10, 0]);
    unsafe {
        HidD_SetFeature(file.as_raw_handle(), buf.as_mut_ptr(), buf.len() as u32);
    }
}

#[test]
fn only_stalled_lt_frames_request_motion_recovery() {
    let mut s = StalledMotion::default();
    let mut r = [0u8; 65];
    r[..5].copy_from_slice(&[0, 1, 0, 1, 60]);
    let t = Instant::now();
    for i in 0..320u32 {
        r[5..9].copy_from_slice(&i.to_le_bytes());
        r[12] = if i < 30 { 0 } else { 255 };
        r[29] = i.min(60) as u8;
        assert_eq!(
            s.due(&r, t + Duration::from_millis(i as u64 * 10)),
            matches!(i, 75 | 275)
        );
    }
    r[3] = 4;
    assert!(!s.due(&r, t + Duration::from_secs(9)));
}

struct Reader {
    id: String,
    path: String,
    task: ReaderTask,
    feed: Arc<Mutex<Feed>>,
}
static READERS: Mutex<Vec<Reader>> = Mutex::new(Vec::new());

pub(super) fn scan(paths: &[String]) {
    let mut readers = READERS.lock().unwrap_or_else(|e| e.into_inner());
    readers.retain(|r| !r.task.is_finished() && paths.contains(&r.path));
    for path in paths {
        if readers.iter().any(|r| r.path == *path) {
            continue;
        }
        let Some(id) = super::interface_id(path).filter(|id| channel(id)) else {
            continue;
        };
        let feed = Arc::new(Mutex::new(Feed::default()));
        let sink = feed.clone();
        let device = path.clone();
        let channel_id = id.clone();
        let Some(task) = ReaderTask::start(path, move |stop| {
            let Ok(mut file) = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(3)
                .open(&device)
            else {
                return;
            };
            let mut buf = [0u8; 128];
            let mut decoder = Decoder::default();
            let mut stalled = StalledMotion::default();
            let mut ms_ref=crate::motion_ms::mouse::Reference::default();
            while !stop.load(Ordering::Acquire) {
                let Ok(n @ 1..) = file.read(&mut buf) else {
                    break;
                };
                if MOTION_ACTIVE.load(Ordering::Acquire)
                    && crate::physical::allows(&channel_id)
                    && stalled.due(&buf[..n], Instant::now())
                {
                    resume_motion(&device, &channel_id);
                }
                if n >= 64 && buf[n-64..n-60] == [1,0,1,60]
                    && !super::mapped::source_bridge() && crate::physical::allows(&channel_id) {
                    crate::detection::input(buf[n-53],buf[n-52]);
                    if let Some(words) = motion_words(&buf[..n])
                        && crate::physical::gordon_source()
                    {
                        crate::engine::gordon_motion(words);
                        let r=&buf[n-64..n];
                        let mut raw=[0u8;64];
                        raw[1..5].fill(128);
                        if r[10]&8==0 {
                            raw[1]=r[17].wrapping_add(128);
                            raw[2]=127u8.wrapping_sub(r[19]);
                        }
                        raw[33]=u8::from(r[10]&24!=0);
                        raw[8..10].copy_from_slice(&r[11..13]);
                        raw[13..19].copy_from_slice(&r[34..40]);
                        raw[19..25].copy_from_slice(&r[28..34]);
                        ms_ref.observe(&raw,None,None,true,0);
                    }
                }
                let mut f = sink.lock().unwrap_or_else(|e| e.into_inner());
                f.packet(&mut decoder, &buf[..n], Instant::now());
            }
        }) else {
            continue;
        };
        readers.push(Reader {
            id,
            path: path.clone(),
            task,
            feed,
        });
    }
}
/// The four receiver interfaces are potential slots. Only live slots
/// belong in the chooser, including idle pads emitting heartbeats.
pub(crate) fn devices() -> Vec<(String, String)> {
    online().map(|(id, _)| (id, NAME.to_owned())).collect()
}

pub(super) fn online() -> std::vec::IntoIter<(String, String)> {
    let readers = READERS.lock().unwrap_or_else(|e| e.into_inner());
    readers
        .iter()
        .filter(|r| {
            !r.task.is_finished()
                && r.feed
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .read(false)
                    .is_some()
        })
        .map(|r| (r.id.clone(), r.path.clone()))
        .collect::<Vec<_>>()
        .into_iter()
}

pub(crate) fn snapshot(consume: bool) -> (usize, Option<State>) {
    let readers = READERS.lock().unwrap_or_else(|e| e.into_inner());
    let mut active = readers.iter().filter_map(|r| {
        if r.task.is_finished() {
            return None;
        }
        let selected = crate::physical::allows(&r.id);
        // Drain inactive preview edges too, preventing a stale press
        // when the user later selects this pad.
        let state = r
            .feed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .read(consume);
        state.filter(|_| selected)
    });
    let first = active.next();
    if first.is_none() {
        return (0, None);
    }
    let n = 1 + active.count();
    (n, if n == 1 { first } else { None })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a powered first-generation Steam Controller"]
    fn live_gordon() {
        scan(&super::super::checked_interfaces(std::ptr::null()).unwrap());
        for _ in 0..50 {
            std::thread::sleep(Duration::from_millis(40));
            if snapshot(false).1.is_some() {
                return;
            }
        }
        panic!("No unique live Gordon channel");
    }
    #[test]
    fn idle_receiver_keeps_presence_but_releases_buttons() {
        let mut f = Feed::default();
        let mut d = Decoder::default();
        let mut r = [0; 65];
        r[..6].copy_from_slice(&[0, 1, 0, 3, 1, 1]);
        f.packet(&mut d, &r, Instant::now());
        assert!(f.read(false).is_none());
        let mut pressed = State::default();
        pressed.keys[0] = true;
        f.push(Instant::now() - Duration::from_secs(1), pressed);
        r[..5].copy_from_slice(&[0, 1, 0, 4, 11]);
        f.packet(&mut d, &r, Instant::now());
        assert!(!f.read(true).unwrap().keys[0]);
        r[..6].copy_from_slice(&[0, 1, 0, 3, 1, 1]);
        f.packet(&mut d, &r, Instant::now());
        assert!(f.read(false).is_none());
    }
    #[test]
    fn only_valve_controller_interfaces() {
        for (pid, mi, ok) in [
            ("1142", "00", false),
            ("1142", "01", true),
            ("1142", "04", true),
            ("1102", "02", true),
            ("11FF", "01", false),
            ("1205", "02", false),
        ] {
            assert_eq!(channel(&format!(r"HID\VID_28DE&PID_{pid}&MI_{mi}\PAD")), ok);
        }
    }
    #[test]
    fn only_fresh_sensor_channels_are_marked_as_motion_capable() {
        let mut packet = [0; 65];
        packet[..5].copy_from_slice(&[0, 1, 0, 1, 60]);
        let mut d = Decoder::default();
        assert!(!d.read(&packet).unwrap().gyro);
        packet[34] = 64;
        assert!(d.read(&packet).unwrap().gyro);
        packet[3] = 4;
        assert!(d.read(&packet).is_none());
    }

    #[test]
    fn multiplexed_pad_never_moves_stick() {
        let mut d = Decoder::default();
        let mut r = [0; 65];
        r[..5].copy_from_slice(&[0, 1, 0, 1, 60]);
        r[9] = 0x80;
        r[10] = 0x80;
        r[11] = 1;
        r[18] = 70;
        let a = d.read(&r).unwrap();
        assert!(a.keys[0] && a.extra == 96 && a.axes[0] > 0);
        r[11] = 0x9e;
        r[18] = 200;
        let b = d.read(&r).unwrap();
        assert_eq!(b.axes, a.axes);
        assert_eq!(b.touch.halves(), [true, true]);
        assert_eq!(b.clicks, [true, true]);
        r[11] = 8;
        assert_eq!(d.read(&r).unwrap().axes, [0; 4]);
        r[3] = 4;
        assert!(d.read(&r).is_none() && d.read(&r[..13]).is_none());
    }
}

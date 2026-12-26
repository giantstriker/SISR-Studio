//! Independent, read-only monitor. Steam may expose only an XInput slot to SDL.
//! This reader is never included in physical input, gyro or action-set tracking.
use super::{Origin, Sony, ancestry, devices, interface_id, interfaces, origin};
use crate::stick;
use std::{
    ffi::c_void,
    fs::OpenOptions,
    io::Read,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    sync::{Arc, Mutex},
    thread::JoinHandle,
    time::Instant,
};

#[link(name = "hid")]
unsafe extern "system" {
    fn HidD_GetFeature(handle: *mut c_void, report: *mut u8, length: u32) -> u8;
}

fn studio_ds4(report: &[u8]) -> bool {
    // VIIPER DualShock4.featureReportSerial, 1111020BF619A500..1111020BF619A50F.
    report.len() >= 9
        && report[0] == 0x12
        && report[1] <= 0x0f
        && report[2..9] == [0xa5, 0x19, 0xf6, 0x0b, 0x02, 0x11, 0x11]
}

fn unique_path() -> Option<String> {
    let source_a = super::mapped::source_hid_id();
    let mut matches = interfaces(std::ptr::null()).into_iter().filter(|path| {
        let Some(id) = interface_id(path) else {
            return false;
        };
        if source_a
            .as_deref()
            .is_some_and(|src| src.eq_ignore_ascii_case(&id))
            || id.contains("C1EA054CD4A1")
            || id.contains("A1D44C05EAC1")
            || id.contains("GIHSRCDS4")
        {
            return false;
        }
        matches!(
            devices::product_id(&id),
            Some((0x054c, 0x09cc | 0x0ce6 | 0x0df2))
        ) && ancestry(&id)
            .is_some_and(|(parents, bus)| origin(&id, &parents, bus) == Origin::UsbIp(1))
    });
    let path = matches.next()?;
    matches.next().is_none().then_some(path)
}

static CACHED_UNIQUE_PATH: Mutex<Option<String>> = Mutex::new(None);

pub(super) fn refresh_unique_path() {
    let next = unique_path();
    *CACHED_UNIQUE_PATH.lock().unwrap_or_else(|e| e.into_inner()) = next;
}

fn cached_unique_path() -> Option<String> {
    CACHED_UNIQUE_PATH
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

type Frame = (Instant, [bool; 18], stick::Axes);
struct Reader {
    path: String,
    model_id: i32,
    sample: Arc<Mutex<Option<Frame>>>,
    worker: JoinHandle<()>,
}

impl Reader {
    fn start(path: String) -> Self {
        let sample = Arc::new(Mutex::new(None));
        let weak = Arc::downgrade(&sample);
        let device = path.clone();
        let model_id = match interface_id(&path).and_then(|id| devices::product_id(&id)) {
            Some((0x054c, 0x09cc)) => 2,
            Some((0x054c, 0x0ce6)) => 4,
            Some((0x054c, 0x0df2)) => 5,
            _ => 0,
        };
        let worker = std::thread::spawn(move || {
            let model = match model_id {
                2 => Sony::Ps4,
                4 | 5 => Sony::Ps5,
                _ => return,
            };
            let Ok(mut file) = OpenOptions::new().read(true).share_mode(3).open(device) else {
                return;
            };
            let mut feature = [0u8; 64];
            feature[0] = if model == Sony::Ps4 { 0x12 } else { 0x09 };
            if unsafe {
                HidD_GetFeature(
                    file.as_raw_handle(),
                    feature.as_mut_ptr(),
                    feature.len() as u32,
                )
            } == 0
                || !match model {
                    Sony::Ps4 => studio_ds4(&feature),
                    Sony::Ps5 => matches!(
                        &feature[..7],
                        [9, 0x00..=0x0f, 0x92, 0xcf, 0x9c, 0xfa | 0xfe, 0xa5]
                    ),
                }
            {
                return;
            }
            if let Some(sink) = weak.upgrade()
                && let Ok(mut current) = sink.lock()
            {
                *current = Some((Instant::now(), [false; 18], [0; 4]));
            }
            let mut bytes = [0u8; 128];
            while let Ok(n) = file.read(&mut bytes) {
                if n == 0 {
                    break;
                }
                let Some(sink) = weak.upgrade() else { break };
                if let Some(((keys, axes), _)) = model.read(&bytes[..n], &[false; stick::COUNT])
                    && let Ok(mut current) = sink.lock()
                {
                    *current = Some((Instant::now(), std::array::from_fn(|i| keys[i]), axes));
                }
            }
        });
        Self {
            path,
            model_id,
            sample,
            worker,
        }
    }
}

#[derive(Default)]
pub(crate) struct OutputPreview {
    reader: Option<Reader>,
    generation: u32,
    active: bool,
}

impl OutputPreview {
    pub fn poll(&mut self, active_ps: bool, rescan: bool) {
        let started = active_ps && !self.active;
        self.active = active_ps;
        if !active_ps {
            self.reader = None;
            return;
        }
        if !rescan && !started {
            return;
        }
        let Some(path) = cached_unique_path() else {
            self.reader = None;
            return;
        };
        if self
            .reader
            .as_ref()
            .is_some_and(|r| !r.worker.is_finished() && r.path == path)
        {
            return;
        }
        self.generation = self.generation.wrapping_sub(1);
        self.reader = Some(Reader::start(path));
    }

    pub fn model(&self) -> Option<i32> {
        // A matching interface without a verified, live handle is insufficient.
        self.state()?;
        Some(self.reader.as_ref()?.model_id)
    }

    pub fn state(&self) -> Option<(u32, [bool; 18], [f32; 4])> {
        let reader = self.reader.as_ref()?;
        if reader.worker.is_finished() {
            return None;
        }
        if !cached_unique_path()
            .as_deref()
            .is_some_and(|p| p.eq_ignore_ascii_case(&reader.path))
        {
            return None;
        }
        let (_stamp, keys, axes) = (*reader.sample.lock().ok()?)?;
        Some((self.generation, keys, stick::positions(axes)))
    }
}

#[test]
fn output_requires_exact_feature_serial() {
    let mut serial = [0x12, 0, 0xa5, 0x19, 0xf6, 0x0b, 0x02, 0x11, 0x11];
    for slot in 0x00..=0x0f {
        serial[1] = slot;
        assert!(studio_ds4(&serial));
    }
    for bad_slot in [0x10, 0x1f, 0xff] {
        serial[1] = bad_slot;
        assert!(!studio_ds4(&serial));
    }
    serial[1] = 0;
    assert!(!studio_ds4(&serial[..7]));
    for i in [0, 2, 3, 4, 5, 6, 7, 8] {
        serial[i] ^= 1;
        assert!(!studio_ds4(&serial));
        serial[i] ^= 1;
    }
}

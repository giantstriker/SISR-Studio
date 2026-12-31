//! Independent, read-only monitor. Steam may expose only an XInput slot to SDL.
//! This reader is never included in physical input, gyro or action-set tracking.
use super::{Origin, Sony, ancestry, checked_interfaces, devices, interface_id, origin};
use crate::stick;
use std::{
    ffi::c_void,
    fs::OpenOptions,
    io::Read,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    sync::{Arc, Mutex},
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) struct XInputTopology {
    pub usbip: usize,
    pub physical: usize,
    pub other: usize,
}
static XINPUT: Mutex<Option<(Instant, XInputTopology)>> = Mutex::new(None);

pub(crate) fn xinput_topology() -> Option<(Instant, XInputTopology)> {
    let (at, topology) = (*XINPUT.lock().ok()?)?;
    (at.elapsed() < std::time::Duration::from_secs(2)).then_some((at, topology))
}

// One enumeration per monitor tick. Physical input, anonymous XInput
// attribution and Sony readback must all describe the same device snapshot.
// Direct I/O and driver operations still independently revalidate their paths.
#[derive(Default)]
struct Inventory {
    pads: Vec<(String, String)>,
    sony: Option<String>,
    topology: Option<XInputTopology>,
}

fn classify(
    paths: Vec<String>, source: Option<&str>,
    mut locate: impl FnMut(&str) -> Option<(Vec<String>, bool)>,
) -> Inventory {
    let mut inventory=Inventory {topology:Some(XInputTopology::default()),..Default::default()};
    let mut multiple=false;
    for path in paths {
        let Some(id)=interface_id(&path) else {continue};
        let pair=devices::product_id(&id);
        let is_xinput=id.contains("&IG_") || pair==Some((0x045e,0x028e));
        let Some((parents,bus))=locate(&id) else {
            if is_xinput {inventory.topology=None;}
            continue;
        };
        let source_type=origin(&id,&parents,bus);
        if is_xinput && let Some(t)=inventory.topology.as_mut(){
            match source_type {
                Origin::UsbIp(0)=>t.usbip+=1,
                Origin::Physical=>t.physical+=1,
                _=>t.other+=1,
            }
        }
        if source_type==Origin::Physical {
            inventory.pads.push((id,path));
        }else if source_type==Origin::UsbIp(1)
            && !source.is_some_and(|s|s.eq_ignore_ascii_case(&id))
            && !["C1EA054CD4A1","A1D44C05EAC1","GIHSRCDS4"].iter().any(|tag|id.contains(tag)) {
            if inventory.sony.is_some(){multiple=true;}
            else{inventory.sony=Some(path);}
        }
    }
    if multiple {inventory.sony=None;}
    inventory
}

static CACHED_UNIQUE_PATH: Mutex<Option<String>> = Mutex::new(None);

pub(super) fn scan_inventory()->Option<Vec<(String,String)>>{
    let start=Instant::now();
    let list=checked_interfaces(std::ptr::null()).map(|paths| {
        super::gordon::scan(&paths);
        classify(paths,super::mapped::source_hid_id().as_deref(),ancestry)
    });
    *XINPUT.lock().unwrap_or_else(|e| e.into_inner()) =
        list.as_ref().and_then(|i|i.topology).map(|t|(start,t));
    let (sony,pads)=match list{
        Some(i)=>(i.sony,Some(i.pads)),
        None=>(None,None)
    };
    *CACHED_UNIQUE_PATH.lock().unwrap_or_else(|e| e.into_inner())=sony;
    pads
}

#[test]
fn one_pass_inventory_separates_physical_relay_and_virtual_collections(){
    let path=|pair:&str,serial:&str|format!(r"\\?\HID#VID_{pair}#{serial}#{{test}}");
    let real=path("054C&PID_09CC","REAL");
    let virtual_pad=path("054C&PID_09CC","OUTPUT");
    let relay=path("054C&PID_09CC","RELAY");
    let xbox=path("045E&PID_028E&IG_00","XBOX");
    let mut visits=0;
    let inv=classify(vec![real.clone(),virtual_pad.clone(),relay.clone(),xbox.clone()],
        interface_id(&relay).as_deref(),|id|{
        visits+=1;
        Some((vec![r"USB\VID_054C".into(),r"PCI\ROOT".into()],!id.ends_with("REAL")))
    });
    assert_eq!(visits,4);
    assert_eq!(inv.pads,vec![(interface_id(&real).unwrap(),real)]);
    assert_eq!(inv.sony.as_ref(),Some(&virtual_pad));
    assert_eq!(inv.topology.unwrap().usbip,1);
    let changed=classify(vec![virtual_pad,relay,xbox],None,|id|{
        (!id.ends_with("XBOX")).then_some((vec![],true))
    });
    assert!(changed.sony.is_none() && changed.topology.is_none() && changed.pads.is_empty());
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
    worker: super::reader_task::ReaderTask,
}

pub(super) fn read_motion_calibration(file: &std::fs::File, model: Sony) -> Option<super::usb_transport::SonyImuCalib> {
    let mut buf = [0u8; 41];
    let (id, len) = if model == Sony::Ps4 { (0x02, 37) } else { (0x05, 41) };
    buf[0] = id;
    // SAFETY: both the open device and the entire feature buffer live across this call.
    if unsafe { HidD_GetFeature(file.as_raw_handle(), buf.as_mut_ptr(), len) } == 0 {
        return None;
    }
    super::usb_transport::SonyImuCalib::parse_usb(&buf[..len as usize], id)
}

/// Reuse the same output identity check for the opt-in motion reader.
pub(super) fn matches_studio_output(file: &std::fs::File, model: Sony) -> bool {
    let mut feature = [0u8; 64];
    feature[0] = if model == Sony::Ps4 { 0x12 } else { 0x09 };
    // SAFETY: the open file and 64-byte receive buffer outlive this synchronous query.
    if unsafe { HidD_GetFeature(file.as_raw_handle(), feature.as_mut_ptr(), feature.len() as u32) } == 0 {
        return false;
    }
    match model {
        Sony::Ps4 => studio_ds4(&feature),
        Sony::Ps5 => matches!(&feature[..7], [9, 0x00..=0x0f, 0x92, 0xcf, 0x9c, 0xfa | 0xfe, 0xa5]),
    }
}

impl Reader {
    fn start(path: String) -> Option<Self> {
        let sample = Arc::new(Mutex::new(None));
        let weak = Arc::downgrade(&sample);
        let device = path.clone();
        let model_id = match interface_id(&path).and_then(|id| devices::product_id(&id)) {
            Some((0x054c, 0x09cc)) => 2,
            Some((0x054c, 0x0ce6)) => 4,
            Some((0x054c, 0x0df2)) => 5,
            _ => 0,
        };
        let worker = super::reader_task::ReaderTask::start(&path, move |stop| {
            let model = match model_id {
                2 => Sony::Ps4,
                4 | 5 => Sony::Ps5,
                _ => return,
            };
            let Ok(mut file) = OpenOptions::new().read(true).share_mode(3).open(device) else {
                return;
            };
            if !matches_studio_output(&file, model) {
                return;
            }
            // A feature serial proves identity only. Wait for a real input report.
            let mut bytes = [0u8; 128];
            while !stop.load(std::sync::atomic::Ordering::Acquire)
                && let Ok(n) = file.read(&mut bytes)
            {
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
        })?;
        Some(Self {
            path,
            model_id,
            sample,
            worker,
        })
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
        self.reader = Reader::start(path);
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
        let (stamp, keys, axes) = (*reader.sample.lock().ok()?)?;
        if stamp.elapsed() >= std::time::Duration::from_millis(750) {
            return None;
        }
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

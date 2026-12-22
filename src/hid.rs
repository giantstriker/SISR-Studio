//! Physical HID interfaces for raw input, plus optional GamepadHidHide v2 leases.
mod compat;
mod devices;
pub(crate) fn product(id:&str)->Option<(u16,u16)>{devices::product_id(id)}
mod output;
mod preferences;
mod session;
mod touch;
pub(crate) use output::OutputPreview;
pub use preferences::Remembered;
pub use session::{Access, Status};
pub(crate) use touch::Touch;

use std::{
    fs,
    os::windows::fs::OpenOptionsExt,
    sync::{Arc, Mutex},
    time::Instant,
};
#[repr(C)]
struct Guid {
    a: u32,
    b: u16,
    c: u16,
    d: [u8; 8],
}
#[link(name = "hid")]
unsafe extern "system" {
    fn HidD_GetHidGuid(g: *mut Guid);
}
#[link(name = "cfgmgr32")]
unsafe extern "system" {
    fn CM_Get_Device_Interface_List_SizeW(
        n: *mut u32,
        g: *const Guid,
        id: *const u16,
        f: u32,
    ) -> u32;
    fn CM_Get_Device_Interface_ListW(
        g: *const Guid,
        id: *const u16,
        buf: *mut u16,
        n: u32,
        f: u32,
    ) -> u32;
    fn CM_Locate_DevNodeW(node: *mut u32, id: *const u16, f: u32) -> u32;
    fn CM_Get_Parent(next: *mut u32, node: u32, f: u32) -> u32;
    fn CM_Get_Device_IDW(node: u32, name: *mut u16, n: u32, f: u32) -> u32;
    fn CM_Get_DevNode_Registry_PropertyW(
        node: u32,
        prop: u32,
        kind: *mut u32,
        name: *mut u16,
        n: *mut u32,
        f: u32,
    ) -> u32;
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn unwide(v: &[u16]) -> String {
    String::from_utf16_lossy(v.split(|n| *n == 0).next().unwrap_or_default())
}
fn physical(parents: &[String]) -> bool {
    let mut transport = false;
    for p in parents {
        if p.starts_with("ROOT\\")
            || p.starts_with("SWD\\")
            || ["VIGEM", "USBIP", "VIRTUAL", "VHCI", "VJOY"]
                .iter()
                .any(|&tag| p.contains(tag))
        {
            return false;
        }
        if p.starts_with("USB\\VID_") || p.starts_with("BTHENUM\\") || p.starts_with("BTHLE") {
            transport = true
        }
        if p.starts_with("PCI\\") || p.starts_with("ACPI\\") {
            return transport;
        }
    }
    false
}
fn gamepad(ids: &str) -> bool {
    let mut recognized = false;
    for item in ids.split('\0') {
        match item {
            "HID_DEVICE_UP:0001_U:0004"
            | "HID_DEVICE_UP:0001_U:0005"
            | "HID_DEVICE_SYSTEM_GAME" => recognized = true,
            "HID_DEVICE_SYSTEM_KEYBOARD" | "HID_DEVICE_SYSTEM_MOUSE" => return false,
            other if other.starts_with("HID_DEVICE_UP:") => return false,
            _ => {}
        }
    }
    recognized
}
fn inspect(id: &str) -> Option<Vec<String>> {
    let (parents, usbip) = ancestry(id)?;
    (!usbip && physical(&parents)).then_some(parents)
}

fn ancestry(id: &str) -> Option<(Vec<String>, bool)> {
    // CM reports registry lengths in bytes and device IDs in UTF-16 code units.
    unsafe {
        let mut node = 0;
        let mut b = [0u16; 4096];
        let mut len = 8192u32;
        if CM_Locate_DevNodeW(&mut node, wide(id).as_ptr(), 0) != 0
            || CM_Get_DevNode_Registry_PropertyW(
                node,
                2,
                std::ptr::null_mut(),
                b.as_mut_ptr(),
                &mut len,
                0,
            ) != 0
        {
            return None;
        }
        let ids = String::from_utf16_lossy(b.get(..len as usize / 2)?).to_ascii_uppercase();
        if !gamepad(&ids) {
            return None;
        }
        let mut parents = vec![];
        let mut usbip = false;
        for _ in 0..24 {
            let mut next = 0;
            if CM_Get_Parent(&mut next, node, 0) != 0 {
                break;
            }
            node = next;
            if CM_Get_Device_IDW(node, b.as_mut_ptr(), b.len() as u32, 0) != 0 {
                return None;
            }
            let parent = unwide(&b).to_ascii_uppercase();
            // On Windows the virtual host itself is named ROOT\USB\0000.
            // Its hardware ID (not its instance path) identifies the USB/IP bus.
            if parent.starts_with("ROOT\\USB\\") {
                len = (b.len() * 2) as u32;
                if CM_Get_DevNode_Registry_PropertyW(
                    node,
                    2,
                    std::ptr::null_mut(),
                    b.as_mut_ptr(),
                    &mut len,
                    0,
                ) == 0
                {
                    let ids = String::from_utf16_lossy(b.get(..len as usize / 2)?);
                    usbip |= ids
                        .split('\0')
                        .any(|s| s.eq_ignore_ascii_case(r"ROOT\USBIP_WIN2\UDE"));
                }
            }
            parents.push(parent);
        }
        Some((parents, usbip))
    }
}
fn interfaces(id: *const u16) -> Vec<String> {
    unsafe {
        let mut g = Guid {
            a: 0,
            b: 0,
            c: 0,
            d: [0; 8],
        };
        HidD_GetHidGuid(&mut g);
        let mut n = 0;
        if CM_Get_Device_Interface_List_SizeW(&mut n, &g, id, 0) != 0 || n > 4000000 {
            return vec![];
        }
        let mut buf = vec![0u16; n as usize];
        if CM_Get_Device_Interface_ListW(&g, id, buf.as_mut_ptr(), n, 0) != 0 {
            return vec![];
        }
        buf.split(|v| *v == 0)
            .filter(|s| !s.is_empty())
            .map(String::from_utf16_lossy)
            .collect()
    }
}
fn interface_id(path: &str) -> Option<String> {
    let (id, _) = path.strip_prefix(r"\\?\")?.split_once("#{")?;
    let id = id.replace('#', "\\").to_ascii_uppercase();
    id.starts_with("HID\\").then_some(id)
}
pub fn pads() -> Vec<(String, String)> {
    interfaces(std::ptr::null())
        .into_iter()
        .filter_map(|path| {
            let id = interface_id(&path)?;
            inspect(&id)?;
            Some((id, path))
        })
        .collect()
}

// Match the exact interface (including the collection on composite USB devices).
// Never authorize a path merely because a different physical controller is present.
pub(crate) fn wired_ds4(path:&str)->bool{
 let Some(id)=interface_id(path) else{return false};
 Sony::model(&id)==Some(Sony::Ps4) && inspect(&id).is_some_and(|ancestors| ancestors.iter().any(|a|a.starts_with(r"USB\VID_054C&PID_09CC")||a.starts_with(r"USB\VID_054C&PID_05C4")))
}
pub fn verified_source(path: &str) -> bool {
    let Some(id) = interface_id(path) else {
        return false;
    };
    let filter = wide(&id);
    interfaces(filter.as_ptr())
        .iter()
        .any(|p| p.eq_ignore_ascii_case(path))
        && inspect(&id).is_some()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    Physical,
    UsbIp(i32),
    Unknown,
}
fn origin(id: &str, parents: &[String], usbip: bool) -> Origin {
    if !usbip {
        return if physical(parents) {
            Origin::Physical
        } else {
            Origin::Unknown
        };
    }
    match devices::product_id(id) {
        Some((0x045e, 0x028e)) => Origin::UsbIp(0),
        Some((0x054c, 0x09cc | 0x0ce6 | 0x0df2)) => Origin::UsbIp(1),
        Some((0x057e, 0x2069)) => Origin::UsbIp(2),
        _ => Origin::Unknown,
    }
}

pub(crate) fn preview_origin(path: &str) -> Origin {
    let Some(id) = interface_id(path) else {
        return Origin::Unknown;
    };
    if !interfaces(wide(&id).as_ptr())
        .iter()
        .any(|p| p.eq_ignore_ascii_case(path))
    {
        return Origin::Unknown;
    }
    ancestry(&id).map_or(Origin::Unknown, |(parents, usbip)| {
        origin(&id, &parents, usbip)
    })
}

#[test]
fn same_model_needs_an_identified_bus_for_output() {
    let ps = r"HID\VID_054C&PID_09CC\ABC";
    let real = [r"USB\VID_054C&PID_09CC\A".into(), r"PCI\VEN_8086".into()];
    let root = [r"USB\VID_054C&PID_09CC\B".into(), r"ROOT\USB\0000".into()];
    assert_eq!(origin(ps, &real, false), Origin::Physical);
    assert_eq!(origin(ps, &root, false), Origin::Unknown);
    assert_eq!(origin(ps, &root, true), Origin::UsbIp(1));
    assert_eq!(
        origin(r"HID\VID_054C&PID_09CC0\B", &root, true),
        Origin::Unknown
    );
    assert_eq!(
        origin(r"HID\VID_057E&PID_2069\B", &root, true),
        Origin::UsbIp(2)
    );
    assert_eq!(
        origin(r"HID\VID_045E&PID_028E&IG_00\B", &root, true),
        Origin::UsbIp(0)
    );
}

#[test]
fn reject_keyboard_mouse_and_unknown_sources() {
    let pad = "HID_DEVICE_UP:0001_U:0005";
    for extra in [
        "HID_DEVICE_SYSTEM_KEYBOARD",
        "HID_DEVICE_SYSTEM_MOUSE",
        "HID_DEVICE_UP:0001_U:0006",
        "HID_DEVICE_UP:0001_U:0002",
    ] {
        assert!(!gamepad(&format!("{pad}\0{extra}")));
        assert!(!gamepad(&format!("{extra}\0{pad}")));
    }
    assert!(gamepad("HID_DEVICE_UP:0001_U:0004"));
    assert!(!gamepad(""));
    assert!(physical(&["BTHENUM\\DEV_01".into(), "PCI\\A".into()]));
    for bus in [
        "SWD\\USB",
        "ROOT\\VIGEMBUS",
        "USB\\VIRTUAL",
        "USBIP\\DEV",
        "USB\\VHCI",
        "USB\\VJOY",
    ] {
        assert!(!physical(&[
            "USB\\VID_01".into(),
            bus.into(),
            "PCI\\A".into()
        ]));
    }
    for path in [
        "",
        "XInput",
        "PS4 Controller",
        r"\\?\HID#MADEUP#ABC#{bad}",
        r"\\?\ROOT#HID#ABC#{bad}",
    ] {
        assert!(!verified_source(path));
    }
    assert_eq!(
        interface_id(r"\\?\hid#vid_1234&col02#a#{guid}").as_deref(),
        Some(r"HID\VID_1234&COL02\A")
    );
}

pub fn report() -> String {
    let status = Status::capture(&mut Access::default());
    let driver = match status.current {
        Ok(()) => "控制口可用".to_string(),
        Err(e) => format!("只读 · {e}"),
    };
    format!(
        "{} · {driver} · 已连接实体手柄 {} 个",
        if status.compat {
            "HidHide 兼容模式"
        } else {
            "Gamepad HidHide v2"
        },
        status.devices.len()
    )
}

type PadSample = (crate::stick::State, crate::stick::Axes);
#[cfg(test)]
fn decode(b: &[u8]) -> Option<crate::stick::State> {
    decode_sample(b, &[false; crate::stick::COUNT]).map(|(buttons, _)| buttons)
}
fn decode_sample(b: &[u8], old: &crate::stick::State) -> Option<PadSample> {
    let k = match b.first()? {
        1 => 5,
        0x11 => 7,
        _ => return None,
    };
    Some(decode_controls(b.get(k - 4..k)?, b.get(k..k + 3)?, old))
}
fn decode_controls(sticks: &[u8], r: &[u8], old: &crate::stick::State) -> PadSample {
    let mut bits = [false; crate::stick::COUNT];
    for (n, idx) in [2, 0, 1, 3, 9, 10, 15, 16, 4, 6, 7, 8, 5, 17]
        .into_iter()
        .enumerate()
    {
        bits[idx] = if n < 4 {
            r[0] & (16 << n) != 0
        } else if n < 12 {
            r[1] & (1 << (n - 4)) != 0
        } else {
            r[2] & (1 << (n - 12)) != 0
        }
    }
    let hat = (r[0] & 15) as usize;
    let dirs = [11, 14, 12, 13];
    if hat < 8 {
        bits[dirs[hat / 2]] = true;
        if hat % 2 == 1 {
            bits[dirs[(hat / 2 + 1) % 4]] = true
        }
    }
    let axes = crate::stick::from_bytes(sticks);
    crate::stick::preview(axes, old, &mut bits);
    (bits, axes)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sony {
    Ps4,
    Ps5,
}
impl Sony {
    fn model(id: &str) -> Option<Self> {
        match devices::product_id(id) {
            Some((0x054c, 0x09cc | 0x05c4)) => Some(Self::Ps4),
            Some((0x054c, 0x0ce6 | 0x0df2)) => Some(Self::Ps5),
            _ => None,
        }
    }

    fn read(self, bytes: &[u8], old: &crate::stick::State) -> Option<(PadSample, Option<Touch>)> {
        // SDL distinguishes a basic Bluetooth packet (sometimes padded out
        // to 78 bytes) from a full USB or enhanced Bluetooth report. Basic
        // reports still contain the mechanical click, but no touch points.
        let start = match (self, bytes.first()?, bytes.len()) {
            (_, 1, 10 | 78) => return Some((decode_sample(bytes, old)?, None)),
            (Self::Ps4, 1, 64 | 128) if bytes[31] & 4 == 0 => 1,
            (Self::Ps5, 1, 64 | 128) => 1,
            (Self::Ps4, 0x11, 78..) if bytes[1] & 0x80 != 0 && valid_bt(bytes) => 3,
            (Self::Ps5, 0x31, 78..) if valid_bt(bytes) => 2,
            _ => return None,
        };
        let body = &bytes[start..];
        let (buttons, contacts) = match self {
            Self::Ps4 => (4, 34),
            Self::Ps5 => (7, 32),
        };
        let mut sample = decode_controls(&body[..4], &body[buttons..buttons + 3], old);
        // DualSense trigger axes precede the buttons. DualShock 4 sends
        // them after the buttons. Preserve both digital and analog presses.
        let triggers = if self == Self::Ps5 { 4 } else { 7 };
        sample.0[15] |= body[triggers] >= 32;
        sample.0[16] |= body[triggers + 1] >= 32;
        let records = body[contacts..contacts + 8].try_into().ok()?;
        let touch = Touch::decode(records, self == Self::Ps5, sample.0[17]);
        Some((sample, Some(touch)))
    }
}

fn valid_bt(bytes: &[u8]) -> bool {
    bytes.len() >= 78 && bytes[74..78] == ds4_input_crc(&bytes[..74]).to_le_bytes()
}

// SDL_hidapi_ps4.c: a Bluetooth state report includes the HIDP header in
// the checksum, but the header is not part of the bytes delivered by HID.
fn ds4_input_crc(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in std::iter::once(0xa1).chain(bytes.iter().copied()) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

fn ds4_sensor_frame(bytes: &[u8]) -> Option<(u16, [u8; 6])> {
    // PS4StatePacket_t starts at byte 1 for USB or byte 3 for enhanced BT.
    // A 10-byte basic report has buttons, but no sensor data. USB receivers
    // can keep sending full-size reports after the controller disconnects.
    let body = match (bytes.first()?, bytes.len()) {
        (1, 64 | 128) if bytes[31] & 4 == 0 => &bytes[1..],
        (0x11, 78..) if bytes[1] & 0x80 != 0 && valid_bt(bytes) => &bytes[3..],
        _ => return None,
    };
    let accel = &body[18..24];
    if accel == [0; 6] || accel == [0xff; 6] {
        return None;
    }
    let stamp = u16::from_le_bytes([body[9], body[10]]);
    Some((stamp, body[12..18].try_into().ok()?))
}

#[derive(Default)]
struct GyroReports {
    last: Option<(Instant, u16, [u8; 6])>,
    confirmed: bool,
}

impl GyroReports {
    fn observe(&mut self, bytes: &[u8], now: Instant) -> bool {
        let Some((stamp, axes)) = ds4_sensor_frame(bytes) else {
            *self = Self::default();
            return false;
        };
        // Require two fresh reports with distinct sensor ticks AND changing
        // gyro samples. A zero-filled gyro next to a working accelerometer is
        // insufficient. Once proven, a stationary pad can legitimately read 0.
        if let Some((when, prior, old)) = self.last {
            if now.duration_since(when).as_millis() >= 500 {
                self.confirmed = false;
            } else if stamp == prior {
                return self.confirmed;
            } else {
                self.confirmed |= axes != old;
            }
        }
        self.last = Some((now, stamp, axes));
        self.confirmed
    }
}

#[derive(Clone, Copy)]
pub(crate) struct RawSample {
    pub model: Sony,
    pub buttons: crate::stick::State,
    pub sticks: crate::stick::Axes,
    pub gyro: bool,
    pub touch: Option<Touch>,
}
impl RawSample {
    fn merge(&mut self, other: Self) {
        self.gyro |= other.gyro;
        crate::stick::strongest(&mut self.sticks, other.sticks);
        for (current, button) in self.buttons.iter_mut().zip(other.buttons) {
            *current |= button;
        }
        if let Some(touch) = other.touch {
            self.touch.get_or_insert_default().consider(touch);
        }
    }
}
type Sample = Arc<Mutex<Option<(Instant, RawSample)>>>;
#[derive(Default)]
pub struct Preview {
    readers: Vec<(String, Sample, std::thread::JoinHandle<()>)>,
}
impl Preview {
    pub fn scan(&mut self) {
        self.readers.retain(|(_, _, t)| !t.is_finished());
        for (id, path) in pads() {
            let Some(model) = Sony::model(&id) else {
                continue;
            };
            if self.readers.iter().any(|r| r.0 == id) {
                continue;
            }
            let sample = Sample::default();
            let sink = Arc::downgrade(&sample);
            let t = std::thread::spawn(move || {
                use std::io::Read;
                let Ok(mut file) = fs::OpenOptions::new().read(true).share_mode(3).open(path)
                else {
                    return;
                };
                let mut b = [0u8; 256];
                let mut prior = [false; crate::stick::COUNT];
                let mut reports = GyroReports::default();
                while let Ok(n) = file.read(&mut b) {
                    if n == 0 {
                        break;
                    }
                    let Some(state) = sink.upgrade() else { break };
                    if let Some(((buttons, sticks), touch)) = model.read(&b[..n], &prior) {
                        prior = buttons;
                        let now = Instant::now();
                        let gyro = model == Sony::Ps4 && reports.observe(&b[..n], now);
                        if let Ok(mut s) = state.lock() {
                            *s = Some((
                                now,
                                RawSample {
                                    model,
                                    buttons,
                                    sticks,
                                    gyro,
                                    touch,
                                },
                            ));
                        }
                    }
                }
            });
            self.readers.push((id, sample, t))
        }
    }
    pub fn state(&self) -> Option<RawSample> {
        let mut result: Option<RawSample> = None;
        for (_, s, reader) in &self.readers {
            // A disconnected reader must not leave the previous position on screen
            // until the next scan or the stale-sample timeout.
            if reader.is_finished() {
                continue;
            }
            if let Ok(guard) = s.lock()
                && let Some((t, sample)) = *guard
                && t.elapsed().as_millis() < 500
            {
                if let Some(prev) = &mut result {
                    prev.merge(sample);
                } else {
                    result = Some(sample);
                }
            }
        }
        result
    }
}
#[test]
fn gyro_model_requires_hardware_fields() {
    assert_eq!(
        Sony::model(r"HID\VID_054C&PID_05C4&MI_00\ABC"),
        Some(Sony::Ps4)
    );
    assert_eq!(
        Sony::model(r"HID\{UUID}_VID&0002054C_PID&09CC\ABC"),
        Some(Sony::Ps4)
    );
    assert_eq!(
        Sony::model(r"HID\VID_054C&PID_0CE6&MI_03\ABC"),
        Some(Sony::Ps5)
    );
    assert_eq!(
        Sony::model(r"HID\{UUID}_VID&0002054C_PID&0DF2\ABC"),
        Some(Sony::Ps5)
    );
    assert_eq!(Sony::model(r"HID\VID_0010&PID_05C4\054C"), None);
    assert_eq!(Sony::model(r"HID\VID_054C&PID_09CC0\ABC"), None);
}

#[test]
fn sony_touch_usb_and_bluetooth_decode_the_same_control_and_finger_positions() {
    for (model, id, start, buttons, points, y) in [
        (Sony::Ps4, 1, 1usize, 4, 34, 460u16),
        (Sony::Ps4, 0x11, 3, 4, 34, 460),
        (Sony::Ps5, 1, 1, 7, 32, 535),
        (Sony::Ps5, 0x31, 2, 7, 32, 535),
    ] {
        let old = [false; crate::stick::COUNT];
        let mut report = vec![0u8; if id == 1 { 64 } else { 78 }];
        report[0] = id;
        if id == 0x11 {
            report[1] = 0x80;
        }
        report[start..start + 4].fill(128);
        report[start + buttons] = 0x28;
        let pos = start + points;
        report[pos..pos + 8].copy_from_slice(&[
            0x80,
            0,
            0,
            0,
            2,
            0xc0,
            (y as u8) << 4 | 3,
            (y >> 4) as u8,
        ]);
        for click in [false, true] {
            report[start + buttons + 2] = if click { 2 } else { 0 };
            if id != 1 {
                let crc = ds4_input_crc(&report[..74]);
                report[74..78].copy_from_slice(&crc.to_le_bytes());
            }
            let ((keys, sticks), touch) = model.read(&report, &old).unwrap();
            assert!(keys[0]);
            assert_eq!(keys[17], click);
            assert_eq!(sticks, [0; 4]);
            let touch = touch.unwrap();
            assert_eq!(touch.fingers, [Some((0.5, 0.5)), None]);
            assert_eq!(touch.halves(), [false, true]);
            assert_eq!(touch.click, click);
        }
        assert!(model.read(&report[..9], &old).is_none());
        if id != 1 {
            report[pos + 4] ^= 0x80;
            assert!(model.read(&report, &old).is_none());
        }
    }
}

#[test]
fn basic_reports_have_a_click_only_and_disconnected_receivers_have_no_sample() {
    let mut report = [0u8; 78];
    report[0] = 1;
    report[7] = 2;
    let old = [false; crate::stick::COUNT];
    for model in [Sony::Ps4, Sony::Ps5] {
        for len in [10, 78] {
            let ((keys, _), touch) = model.read(&report[..len], &old).unwrap();
            assert!(keys[17]);
            assert!(touch.is_none());
        }
    }
    report[31] = 4;
    assert!(Sony::Ps4.read(&report[..64], &old).is_none());
}

#[test]
fn ds4_gyro_requires_live_motion_reports() {
    let mut reports = GyroReports::default();
    let now = Instant::now();
    let mut b = [0u8; 64];
    b[0] = 1;
    assert!(!reports.observe(&b[..10], now));
    assert!(!reports.observe(&b, now));
    b[20] = 32; // accelerometer alone
    assert!(!reports.observe(&b, now));
    b[10] = 17;
    assert!(!reports.observe(&b, now));
    b[13] = 3;
    assert!(!reports.observe(&b, now)); // duplicate sensor tick
    b[10] = 18;
    assert!(reports.observe(&b, now));
    b[13] = 0;
    b[10] = 19;
    assert!(reports.observe(&b, now));
    assert!(!reports.observe(&b, now + std::time::Duration::from_millis(501)));
    b[31] = 4; // disconnected receiver
    assert!(ds4_sensor_frame(&b).is_none());
}

#[test]
fn ds4_gyro_rejects_invalid_bluetooth_reports() {
    let mut b = [0u8; 78];
    b[0] = 0x11;
    b[1] = 0x80;
    b[12..14].copy_from_slice(&123u16.to_le_bytes());
    b[15] = 4;
    b[22] = 32;
    // Independent CRC-32 fixture for 0xA1 followed by this report's 74 bytes.
    b[74..].copy_from_slice(&0xc4a0_d5b0u32.to_le_bytes());
    assert_eq!(ds4_sensor_frame(&b), Some((123, [4, 0, 0, 0, 0, 0])));
    assert!(ds4_sensor_frame(&b[..77]).is_none());
    b[15] ^= 1;
    assert!(ds4_sensor_frame(&b).is_none());
}
#[test]
fn physical_only() {
    assert!(gamepad("HID_DEVICE_UP:0001_U:0005"));
    assert!(!gamepad(
        "HID_DEVICE_UP:0001_U:0006\0HID_DEVICE_SYSTEM_GAME"
    ));
    assert!(!physical(&["USB\\VID_01".into(), "ROOT\\USBIP".into()]));
    assert!(physical(&["USB\\VID_01".into(), "PCI\\DEV_0".into()]))
}
#[test]
fn raw_buttons() {
    let a = decode(&[1, 0, 0, 0, 0, 0x21, 1, 0]).unwrap();
    assert!(a[0] && a[9] && a[11] && a[14] && !a[3]);
    assert!(decode(&[0x11, 0, 0, 0, 0, 0, 0, 8, 0, 2]).unwrap()[17]);
    assert!(decode(&[1, 0]).is_none())
}

#[test]
fn ds4_sticks_and_clicks() {
    for offset in [1usize, 3] {
        let mut bytes = [0u8; 78];
        bytes[0] = if offset == 1 { 1 } else { 0x11 };
        bytes[offset..offset + 4].copy_from_slice(&[0, 255, 255, 0]);
        bytes[offset + 4] = 8;
        bytes[offset + 5] = 0xc0;
        let (first, axes) = decode_sample(&bytes, &[false; crate::stick::COUNT]).unwrap();
        assert_eq!(axes, [-32768, 32512, 32512, -32768]);
        assert!(first[7] && first[8] && first[19] && first[20] && first[22] && first[25]);
        assert_eq!(first.iter().filter(|x| **x).count(), 6);
        bytes[offset..offset + 4].fill(128);
        bytes[offset + 5] = 0;
        let (center, axes) = decode_sample(&bytes, &first).unwrap();
        assert!(!center.iter().any(|v| *v));
        assert_eq!(axes, [0; 4]);
    }
}

pub fn ps5_path(path:&str)->bool{
 matches!(interface_id(path).and_then(|id|product(&id)),Some((0x054c,0x0ce6|0x0df2)))
}

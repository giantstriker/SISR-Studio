//! Single-owner DS4 interrupt transport. The caller verifies the physical
//! device ancestry and selects its WinUSB interface before opening it.
use super::winusb::feedback::{Feedback, Output, Timing};
mod xbox;
use std::{
    sync::Arc,
    cell::UnsafeCell,
    ffi::c_void,
    fs::{File, OpenOptions},
    io,
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    },
    ptr::null_mut,
};
use windows_sys::Win32::System::IO::OVERLAPPED;

const DEPTH: usize = 8;
const SIZE: usize = 64;
const ERROR_IO_PENDING: i32 = 997;
const RAW_IO: u32 = 7;
const PIPE_TRANSFER_TIMEOUT: u32 = 3;
const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Pipe {
    kind: i32,
    id: u8,
    packet: u16,
    interval: u8,
}

#[repr(C, packed)]
struct Setup {
    kind: u8,
    request: u8,
    value: u16,
    index: u16,
    length: u16,
}

#[link(name = "winusb", kind = "raw-dylib")]
unsafe extern "system" {
    fn WinUsb_Initialize(file: RawHandle, usb: *mut RawHandle) -> i32;
    fn WinUsb_Free(usb: RawHandle) -> i32;
    fn WinUsb_GetDescriptor(
        usb: RawHandle,
        kind: u8,
        index: u8,
        lang: u16,
        buf: *mut u8,
        size: u32,
        actual: *mut u32,
    ) -> i32;
    fn WinUsb_QueryInterfaceSettings(usb: RawHandle, alt: u8, buf: *mut u8) -> i32;
    fn WinUsb_QueryPipe(usb: RawHandle, alt: u8, index: u8, pipe: *mut Pipe) -> i32;
    fn WinUsb_SetPipePolicy(
        usb: RawHandle,
        pipe: u8,
        policy: u32,
        size: u32,
        value: *mut c_void,
    ) -> i32;
    fn WinUsb_ControlTransfer(
        usb: RawHandle,
        setup: Setup,
        buf: *mut u8,
        size: u32,
        actual: *mut u32,
        request: *mut OVERLAPPED,
    ) -> i32;
    fn WinUsb_ReadPipe(
        usb: RawHandle,
        pipe: u8,
        buf: *mut u8,
        size: u32,
        actual: *mut u32,
        request: *mut OVERLAPPED,
    ) -> i32;
    fn WinUsb_WritePipe(
        usb: RawHandle,
        pipe: u8,
        buf: *const u8,
        size: u32,
        actual: *mut u32,
        request: *mut OVERLAPPED,
    ) -> i32;
    fn WinUsb_AbortPipe(usb: RawHandle, pipe: u8) -> i32;
    fn WinUsb_GetOverlappedResult(
        usb: RawHandle,
        request: *mut OVERLAPPED,
        actual: *mut u32,
        wait: i32,
    ) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateEventW(attr: *mut c_void, manual: i32, initial: i32, name: *const u16) -> RawHandle;
    fn ResetEvent(event: RawHandle) -> i32;
    fn WaitForSingleObject(event: RawHandle, millis: u32) -> u32;
    fn CancelIoEx(file: RawHandle, request: *mut OVERLAPPED) -> i32;
}

fn check(ok: i32, op: &str) -> Result<(), String> {
    if ok == 0 {
        return Err(format!("WinUSB {op}: {}", io::Error::last_os_error()));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DeviceKind {
    Ds4,
    DualSense,
    DualSenseEdge,
    SwitchPro,
    Switch2Pro,
    Xbox360,
    XboxOne,
    AutoXbox,
    GenericHid,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct HidField {
    bit_offset: usize,
    bit_size: u8,
    logical_min: i32,
    logical_max: i32,
}

#[derive(Clone, Debug, Default)]
struct HidLayout {
    report_id: Option<u8>,
    lx: Option<HidField>,
    ly: Option<HidField>,
    rx: Option<HidField>,
    ry: Option<HidField>,
    z: Option<HidField>,
    rz: Option<HidField>,
    hat: Option<HidField>,
    buttons: Vec<(u16, usize)>,
}

impl HidLayout {
    fn parse(desc: &[u8]) -> Option<Self> {
        let mut layout = Self::default();
        let mut i = 0usize;
        let mut usage_page = 0u16;
        let mut logical_min = 0i32;
        let mut logical_max = 0i32;
        let mut report_size = 0u32;
        let mut report_count = 0u32;
        let mut report_id: Option<u8> = None;
        let mut usages: Vec<u16> = Vec::new();
        let mut usage_min: Option<u16> = None;
        let mut usage_max: Option<u16> = None;
        let mut bit_pos = 0usize;
        let mut active_report_id: Option<u8> = None;

        while i < desc.len() {
            let b = desc[i];
            i += 1;
            if b == 0xFE {
                if i + 2 > desc.len() {
                    break;
                }
                let len = desc[i] as usize;
                i = (i + 2 + len).min(desc.len());
                continue;
            }
            let size = match b & 0x03 {
                0 => 0,
                1 => 1,
                2 => 2,
                _ => 4,
            };
            if i + size > desc.len() {
                break;
            }
            let mut uval = 0u32;
            for k in 0..size {
                uval |= u32::from(desc[i + k]) << (k * 8);
            }
            let sval = match size {
                1 => (uval as i8) as i32,
                2 => (uval as i16) as i32,
                4 => uval as i32,
                _ => 0,
            };
            i += size;

            let kind = (b >> 2) & 0x03;
            let tag = (b >> 4) & 0x0F;
            match (kind, tag) {
                // Global items
                (1, 0) => usage_page = uval as u16,
                (1, 1) => logical_min = sval,
                (1, 2) => logical_max = if logical_min < 0 { sval } else { uval as i32 },
                (1, 7) => report_size = uval,
                (1, 8) => {
                    let rid = uval as u8;
                    if active_report_id.is_none() {
                        active_report_id = Some(rid);
                        layout.report_id = Some(rid);
                        bit_pos = 8;
                    }
                    report_id = Some(rid);
                }
                (1, 9) => report_count = uval,
                // Local items
                (2, 0) => usages.push(uval as u16),
                (2, 1) => usage_min = Some(uval as u16),
                (2, 2) => usage_max = Some(uval as u16),
                // Main: Input (0x80)
                (0, 8) => {
                    let is_const = (uval & 0x01) != 0;
                    let same_report = report_id == active_report_id;
                    if same_report {
                        for idx in 0..report_count as usize {
                            if !is_const && report_size > 0 && report_size <= 32 {
                                let usage = if let Some(&u) = usages.get(idx) {
                                    Some(u)
                                } else if let (Some(umin), Some(umax)) = (usage_min, usage_max) {
                                    let u = umin.saturating_add(idx as u16);
                                    (u <= umax).then_some(u)
                                } else {
                                    usages.last().copied()
                                };
                                let field = HidField {
                                    bit_offset: bit_pos,
                                    bit_size: report_size as u8,
                                    logical_min,
                                    logical_max,
                                };
                                if usage_page == 0x01 {
                                    match usage {
                                        Some(0x30) if layout.lx.is_none() => layout.lx = Some(field),
                                        Some(0x31) if layout.ly.is_none() => layout.ly = Some(field),
                                        Some(0x32) if layout.z.is_none() => layout.z = Some(field),
                                        Some(0x33) if layout.rx.is_none() => layout.rx = Some(field),
                                        Some(0x34) if layout.ry.is_none() => layout.ry = Some(field),
                                        Some(0x35) if layout.rz.is_none() => layout.rz = Some(field),
                                        Some(0x39) if layout.hat.is_none() => layout.hat = Some(field),
                                        _ => {}
                                    }
                                } else if usage_page == 0x09 && report_size == 1 {
                                    if let Some(u) = usage && u >= 1 && u <= 16 {
                                        layout.buttons.push((u, bit_pos));
                                    }
                                }
                            }
                            bit_pos += report_size as usize;
                        }
                    }
                    usages.clear();
                    usage_min = None;
                    usage_max = None;
                }
                // Other Main items clear local state
                (0, _) => {
                    usages.clear();
                    usage_min = None;
                    usage_max = None;
                }
                _ => {}
            }
        }

        if layout.lx.is_some() || layout.ly.is_some() || !layout.buttons.is_empty() {
            Some(layout)
        } else {
            None
        }
    }
}

fn read_bits(data: &[u8], bit_offset: usize, bit_size: u8, signed: bool) -> i32 {
    if bit_size == 0 || bit_size > 32 {
        return 0;
    }
    let mut val = 0u32;
    for b in 0..bit_size as usize {
        let pos = bit_offset + b;
        let byte_idx = pos / 8;
        if byte_idx >= data.len() {
            break;
        }
        if (data[byte_idx] >> (pos % 8)) & 1 != 0 {
            val |= 1u32 << b;
        }
    }
    if signed && bit_size < 32 && (val & (1u32 << (bit_size - 1))) != 0 {
        val |= !0u32 << bit_size;
    }
    val as i32
}

fn field_to_u8(data: &[u8], f: HidField) -> u8 {
    let raw = read_bits(data, f.bit_offset, f.bit_size, f.logical_min < 0);
    let span = i64::from(f.logical_max) - i64::from(f.logical_min);
    if span <= 0 {
        return 128;
    }
    let norm = ((i64::from(raw) - i64::from(f.logical_min)) * 255 + span / 2) / span;
    norm.clamp(0, 255) as u8
}

fn translate_generic_hid(raw: &[u8], layout: &HidLayout) -> [u8; SIZE] {
    let mut out = [0u8; SIZE];
    out[0] = 1;
    out[1] = layout.lx.map_or(128, |f| field_to_u8(raw, f));
    out[2] = layout.ly.map_or(128, |f| field_to_u8(raw, f));
    let (rx_field, ry_field) = match (layout.rx, layout.ry) {
        (Some(rx), Some(ry)) => (Some(rx), Some(ry)),
        _ => (layout.z.or(layout.rx), layout.rz.or(layout.ry)),
    };
    out[3] = rx_field.map_or(128, |f| field_to_u8(raw, f));
    out[4] = ry_field.map_or(128, |f| field_to_u8(raw, f));

    let hat = layout
        .hat
        .map(|f| {
            let v = read_bits(raw, f.bit_offset, f.bit_size, f.logical_min < 0) - f.logical_min;
            if (0..=7).contains(&v) { v as u8 } else { 8 }
        })
        .unwrap_or(8);

    let mut face = hat;
    let mut sh = 0u8;
    let mut sys = 0u8;
    for &(btn, bit_pos) in &layout.buttons {
        if read_bits(raw, bit_pos, 1, false) == 0 {
            continue;
        }
        match btn {
            1 => face |= 0x10, // Square
            2 => face |= 0x20, // Cross
            3 => face |= 0x40, // Circle
            4 => face |= 0x80, // Triangle
            5 => sh |= 0x01,   // L1
            6 => sh |= 0x02,   // R1
            7 => { sh |= 0x04; out[8] = 255; } // L2
            8 => { sh |= 0x08; out[9] = 255; } // R2
            9 => sh |= 0x10,   // Share
            10 => sh |= 0x20,  // Options
            11 => sh |= 0x40,  // L3
            12 => sh |= 0x80,  // R3
            13 => sys |= 0x01, // PS
            14 => sys |= 0x02, // Touchpad
            _ => {}
        }
    }
    out[5] = face;
    out[6] = sh;
    out[7] = sys;
    out[35] = 0x80;
    out[39] = 0x80;
    out
}

fn translate_generic_hid_fallback(raw: &[u8]) -> [u8; SIZE] {
    let mut out = [0u8; SIZE];
    out[0] = 1;
    out[1] = raw.first().copied().unwrap_or(128);
    out[2] = raw.get(1).copied().unwrap_or(128);
    out[3] = raw.get(2).copied().unwrap_or(128);
    out[4] = raw.get(3).copied().unwrap_or(128);
    let b4 = raw.get(4).copied().unwrap_or(8);
    let hat = b4 & 0x0F;
    out[5] = (if hat <= 7 { hat } else { 8 }) | (b4 & 0xF0);
    out[6] = raw.get(5).copied().unwrap_or(0);
    out[7] = raw.get(6).copied().unwrap_or(0) & 0x03;
    out[8] = if out[6] & 0x04 != 0 { 255 } else { 0 };
    out[9] = if out[6] & 0x08 != 0 { 255 } else { 0 };
    out[35] = 0x80;
    out[39] = 0x80;
    out
}

fn detect_kind(device: [u8; 18]) -> Option<DeviceKind> {
    if device[0] != 18 || device[1] != 1 {
        return None;
    }
    let vid = u16::from_le_bytes([device[8], device[9]]);
    let pid = u16::from_le_bytes([device[10], device[11]]);
    match (vid, pid) {
        (0x054C, 0x09CC | 0x05C4) => Some(DeviceKind::Ds4),
        (0x054C, 0x0CE6) => Some(DeviceKind::DualSense),
        (0x054C, 0x0DF2) => Some(DeviceKind::DualSenseEdge),
        (0x057E, 0x2009) => Some(DeviceKind::SwitchPro),
        (0x057E, 0x2069) => Some(DeviceKind::Switch2Pro),
        (0x045E, 0x028E) => Some(DeviceKind::Xbox360),
        (0x045E, 0x02D1 | 0x02DD | 0x02E3 | 0x02EA | 0x0B00 | 0x0B12) => Some(DeviceKind::XboxOne),
        _ => Some(DeviceKind::AutoXbox),
    }
}

// Third-party Xbox controllers can share a VID/PID across firmware modes.
// Keep the existing adaptive input parser and select only the output format.
fn motor_kind(kind: DeviceKind, interface: &[u8; 9]) -> DeviceKind {
    match (kind, &interface[5..8]) {
        (DeviceKind::AutoXbox, [0xff, 0x47, 0xd0]) => DeviceKind::XboxOne,
        (DeviceKind::AutoXbox, [0xff, 0x5d, 0x01]) => DeviceKind::Xbox360,
        _ => kind,
    }
}

fn xbox_one_rumble(large: u8, small: u8) -> [u8; 13] {
    // Xbox One grip motors use 0..100, not the 0..255 of an Xbox 360.
    let grip = |v: u8| (u16::from(v) * 100).div_ceil(255) as u8;
    [9, 0, 0, 9, 0, 0x0f, large / 3, small / 3, grip(large), grip(small), 0xff, 0, 0]
}

#[test]
fn auto_xbox_rumble_uses_the_interface_protocol_and_keeps_motor_bounds() {
    let mut iface = [0; 9];
    iface[5..8].copy_from_slice(&[0xff, 0x47, 0xd0]);
    assert_eq!(motor_kind(DeviceKind::AutoXbox, &iface), DeviceKind::XboxOne);
    assert_eq!(motor_kind(DeviceKind::DualSense, &iface), DeviceKind::DualSense);
    iface[5..8].copy_from_slice(&[0xff, 0x5d, 1]);
    assert_eq!(motor_kind(DeviceKind::AutoXbox, &iface), DeviceKind::Xbox360);
    assert_eq!(&xbox_one_rumble(255, 1)[6..10], &[85, 0, 100, 1]);
    assert_eq!(&xbox_one_rumble(0, 0)[6..10], &[0; 4]);
}

fn valid(device: [u8; 18], config: [u8; 9], iface: [u8; 9]) -> bool {
    let vid = u16::from_le_bytes([device[8], device[9]]);
    let pid = u16::from_le_bytes([device[10], device[11]]);
    device[0] == 18
        && device[1] == 1
        && vid == 0x054C
        && matches!(pid, 0x09CC | 0x05C4)
        && device[17] >= 1
        && matches!(config, [9, 2, _, _, n, _, _, _, _] if n >= 1)
        && matches!(iface, [9, 4, _, 0, 1 | 2, 3, 0, 0, _])
}

fn select_pipes(pipes: &[Pipe]) -> (Option<u8>, Option<u8>) {
    let mut input = None;
    let mut output = None;
    for p in pipes {
        if p.kind != 3 {
            continue;
        }
        if p.id & 0x80 != 0 && input.is_none() {
            input = Some(p.id);
        } else if p.id & 0x80 == 0 && output.is_none() {
            output = Some(p.id);
        }
    }
    (input, output)
}

fn dpad_hat(up: bool, down: bool, left: bool, right: bool) -> u8 {
    match (up, down, left, right) {
        (true, false, false, false) => 0,
        (true, false, false, true) => 1,
        (false, false, false, true) => 2,
        (false, true, false, true) => 3,
        (false, true, false, false) => 4,
        (false, true, true, false) => 5,
        (false, false, true, false) => 6,
        (true, false, true, false) => 7,
        _ => 8,
    }
}

fn axis_i16_to_u8(v: i16, invert: bool) -> u8 {
    let scaled = if invert {
        (-(i32::from(v) + 1) >> 8) + 128
    } else {
        (i32::from(v) >> 8) + 128
    };
    scaled.clamp(0, 255) as u8
}

fn scale_ds5_touch(src: &[u8]) -> [u8; 4] {
    if src.len() < 4 || src[0] & 0x80 != 0 {
        return [0x80, 0, 0, 0];
    }
    let x = (u16::from(src[1]) | (u16::from(src[2] & 0x0F) << 8)).min(1919);
    let y5 = u16::from(src[2] >> 4) | (u16::from(src[3]) << 4);
    let y4 = ((u32::from(y5) * 920 + 535) / 1070).min(941) as u16;
    [
        src[0] & 0x7F,
        (x & 0xFF) as u8,
        ((x >> 8) & 0x0F) as u8 | (((y4 & 0x0F) as u8) << 4),
        (y4 >> 4) as u8,
    ]
}

// Every PhysicalPacket entering motion processing uses a common DS4-compatible
// scale, including the three individual Switch samples used by the MS filter.
pub(super) const DS4_COUNTS_PER_DPS: f32 = 16.0;
pub(super) const DS5_NS2_COUNTS_PER_DPS: f32 = 16.384;
pub(super) const NS1_COUNTS_PER_DPS: f32 = 13371.0 / 936.0;

#[inline]
fn ds4_gyro(raw: i32, source_counts: f32) -> i16 {
    // Cast after rounding. The cast saturates instead of wrapping on a
    // full-scale Switch sample, including a negated i16::MIN.
    (raw as f32 * (DS4_COUNTS_PER_DPS / source_counts)).round() as i16
}

#[inline]
pub(super) fn has_motion(bytes: &[u8]) -> bool {
    // A free-falling controller can rotate with all accelerometer axes zero.
    bytes.iter().any(|&v| v != 0) && bytes.iter().any(|&v| v != 0xff)
}

pub(super) fn normalize_sony_imu(
    frame: &mut [u8; SIZE],
    calibration: Option<&SonyImuCalib>,
    dualsense: bool,
) -> bool {
    if !has_motion(&frame[13..25]) {
        frame[13..25].fill(0);
        return false;
    }
    if let Some(cal) = calibration {
        cal.apply(frame);
    } else if dualsense {
        for axis in frame[13..19].chunks_exact_mut(2) {
            let raw = i16::from_le_bytes([axis[0], axis[1]]);
            let value = ds4_gyro(i32::from(raw), DS5_NS2_COUNTS_PER_DPS);
            axis.copy_from_slice(&value.to_le_bytes());
        }
    }
    true
}

#[derive(Clone, Copy, Debug)]
pub(super) struct SonyImuCalib {
    bias: [i16; 6],
    scale: [f32; 6],
}

impl SonyImuCalib {
    pub(super) fn parse_usb(data: &[u8], expected_id: u8) -> Option<Self> {
        if data.len() < 35 || data[0] != expected_id {
            return None;
        }
        let load = |off: usize| i16::from_le_bytes([data[off], data[off + 1]]);
        let g_bias = [load(1), load(3), load(5)];
        let g_plus = [load(7), load(11), load(15)];
        let g_minus = [load(9), load(13), load(17)];
        let speed_plus = i32::from(load(19));
        let speed_minus = i32::from(load(21));
        let speed_sum = speed_plus + speed_minus;
        if speed_sum <= 0 {
            return None;
        }
        let mut bias = [0i16; 6];
        let mut scale = [1.0f32; 6];
        // Normalize calibrated Sony gyro to 16.0 LSB/(deg/s) to match VIIPER Virtual DS4 Feature 0x02.
        let num = speed_sum as f32 * DS4_COUNTS_PER_DPS;
        for i in 0..3 {
            let b = i32::from(g_bias[i]);
            let den = (i32::from(g_plus[i]) - b).abs() + (i32::from(g_minus[i]) - b).abs();
            if den <= 0 {
                return None;
            }
            bias[i] = g_bias[i];
            scale[i] = num / den as f32;
        }
        // Normalize calibrated Sony accel to 8192.0 LSB/g (2g span = 16384 LSB).
        let a_plus = [load(23), load(27), load(31)];
        let a_minus = [load(25), load(29), load(33)];
        for i in 0..3 {
            let range_2g = i32::from(a_plus[i]) - i32::from(a_minus[i]);
            if range_2g <= 0 {
                return None;
            }
            let b = i32::from(a_plus[i]) - range_2g / 2;
            bias[3 + i] = b.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
            scale[3 + i] = 16384.0 / range_2g as f32;
        }
        for i in 0..6 {
            if i32::from(bias[i]).abs() > 1024 || (1.0 - scale[i]).abs() > 0.5 || !scale[i].is_finite() {
                return None;
            }
        }
        // DS4 input reports are already centered. The feature report's three
        // gyro references belong in the sensitivity calculation above, not
        // in a second subtraction from every sample. Validate them first.
        // Leave the separate DualSense format and accelerometer centers intact.
        if expected_id == 0x02 {
            bias[..3].fill(0);
        }
        Some(Self { bias, scale })
    }

    pub(super) fn apply(&self, ds4: &mut [u8; SIZE]) {
        for i in 0..6 {
            let off = 13 + i * 2;
            let raw = i16::from_le_bytes([ds4[off], ds4[off + 1]]);
            let cal = ((f32::from(raw) - f32::from(self.bias[i])) * self.scale[i])
                .round() as i16;
            ds4[off..off + 2].copy_from_slice(&cal.to_le_bytes());
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct PhysicalPacket {
    pub frame: [u8; SIZE],
    pub native_buttons: u32,
    pub ns1_subframes: Option<[[i16; 6]; 3]>,
    pub dt_sec: Option<f32>,
    pub has_imu: bool,
}

// Distinguish a real controller report from a heartbeat used solely to keep
// the existing virtual pad attached. An idle controller may still be held.
pub(super) struct ReportWatch {
    native_buttons:u32,
    instance: Option<Vec<u16>>,
    last_report: Option<std::time::Instant>,
    last_check: std::time::Instant,
}

impl ReportWatch {
    pub(super) fn new(id: Option<&str>) -> Self {
        Self {
            native_buttons:0,
            instance: id.map(super::wide),
            last_report: None,
            last_check: std::time::Instant::now(),
        }
    }

    fn has_report(&self) -> bool {
        self.last_report.is_some()
    }

    pub(super) fn finish(
        &mut self,
        packet: Option<PhysicalPacket>,
        last: &[u8; SIZE],
    ) -> Result<PhysicalPacket, String> {
        self.finish_at(packet, last, std::time::Instant::now(), |id| {
            // A slow/stationary device is not a disconnect. Confirm disappearance
            // of the original instance before releasing held buttons.
            const CR_NO_SUCH_DEVNODE: u32 = 0x0d;
            let mut node = 0;
            unsafe { super::CM_Locate_DevNodeW(&mut node, id.as_ptr(), 0) == CR_NO_SUCH_DEVNODE }
        })
    }

    fn finish_at(
        &mut self,
        packet: Option<PhysicalPacket>,
        last: &[u8; SIZE],
        now: std::time::Instant,
        missing: impl FnOnce(&[u16]) -> bool,
    ) -> Result<PhysicalPacket, String> {
        if let Some(report) = packet {
            self.last_report = Some(now);
            self.native_buttons = report.native_buttons;
            self.last_check = now;
            return Ok(report);
        }
        if now.saturating_duration_since(self.last_check) >= std::time::Duration::from_millis(500) {
            self.last_check = now;
            if self.instance.as_deref().is_some_and(missing) {
                return Err("原实体手柄已断开，正在重新检测".into());
            }
        }
        let mut frame = *last;
        // A heartbeat must not integrate the previous angular velocity again,
        // either in MotionStudio or downstream in Steam's virtual DS4.
        frame[13..19].fill(0);
        Ok(PhysicalPacket {
            frame,
            native_buttons: self.native_buttons,
            ns1_subframes: None,
            dt_sec: None,
            has_imu: false,
        })
    }
}

pub(super) fn translate_dualsense(
    raw: &[u8; SIZE],
    calibration: Option<&SonyImuCalib>,
) -> [u8; SIZE] {
    let mut out = [0u8; SIZE];
    out[0] = 1;
    out[1..5].copy_from_slice(&raw[1..5]);
    let l2 = raw[5];
    let r2 = raw[6];
    let hat = raw[8] & 0x0F;
    out[5] = (if hat <= 7 { hat } else { 8 }) | (raw[8] & 0xF0);
    let mut sh = raw[9];
    if l2 >= 30 {
        sh |= 0x04;
    }
    if r2 >= 30 {
        sh |= 0x08;
    }
    out[6] = sh;
    out[7] = raw[10] & 0x03;
    out[8] = l2;
    out[9] = r2;

    let ts32 = u32::from_le_bytes([raw[28], raw[29], raw[30], raw[31]]);
    let ts16 = (ts32 >> 4) as u16;
    out[10..12].copy_from_slice(&ts16.to_le_bytes());
    out[12] = 0x09;
    out[13..19].copy_from_slice(&raw[16..22]);
    out[19..25].copy_from_slice(&raw[22..28]);
    normalize_sony_imu(&mut out, calibration, true);
    out[30] = 0x1B;
    out[33] = 0x01;
    // ID zero at (0, 0) is valid. Only an all-zero pair denotes padding.
    if raw[33..41] == [0; 8] {
        out[35] = 0x80;
        out[39] = 0x80;
    } else {
        out[35..39].copy_from_slice(&scale_ds5_touch(&raw[33..37]));
        out[39..43].copy_from_slice(&scale_ds5_touch(&raw[37..41]));
    }
    super::relay_wire::touch(&mut out, raw);
    out
}

fn unpack_switch_sticks12(out: &mut [u8; SIZE], s: &[u8]) {
    let lx12 = (u16::from(s[0]) | (u16::from(s[1] & 0x0F) << 8)) as i32;
    let ly12 = ((u16::from(s[1]) >> 4) | (u16::from(s[2]) << 4)) as i32;
    let rx12 = (u16::from(s[3]) | (u16::from(s[4] & 0x0F) << 8)) as i32;
    let ry12 = ((u16::from(s[4]) >> 4) | (u16::from(s[5]) << 4)) as i32;
    let map12 = |v: i32, inv: bool| -> u8 {
        let d = (v - 2048) * 127 / 1450;
        let v8 = if inv { 128 - d } else { 128 + d };
        v8.clamp(0, 255) as u8
    };
    out[1] = map12(lx12, false);
    out[2] = map12(ly12, true);
    out[3] = map12(rx12, false);
    out[4] = map12(ry12, true);
    super::relay_wire::sticks(out, [lx12, ly12, rx12, ry12]);
}

pub(super) fn translate_switch2_pro(raw: &[u8; SIZE], len: u32) -> Option<[u8; SIZE]> {
    let mut out = [0u8; SIZE];
    out[0] = 1;
    out[35] = 0x80;
    out[39] = 0x80;
    match raw[0] {
        // ReportIDPro (0x09): default power-on USB HID report before bulk init
        0x09 if len >= 12 => {
            unpack_switch_sticks12(&mut out, &raw[6..12]);
            let b0 = raw[3]; // B=0x01, A=0x02, Y=0x04, X=0x08, R=0x10, ZR=0x20, Plus=0x40, RStick=0x80
            let b1 = raw[4]; // Down=0x01, Right=0x02, Left=0x04, Up=0x08, L=0x10, ZL=0x20, Minus=0x40, LStick=0x80
            let b2 = raw[5]; // Home=0x01, Capture=0x02, GR=0x04, GL=0x08, C=0x10
            let mut face = dpad_hat(b1 & 0x08 != 0, b1 & 0x01 != 0, b1 & 0x04 != 0, b1 & 0x02 != 0);
            if b0 & 0x04 != 0 { face |= 0x10; } // Y -> Square
            if b0 & 0x01 != 0 { face |= 0x20; } // B -> Cross
            if b0 & 0x02 != 0 { face |= 0x40; } // A -> Circle
            if b0 & 0x08 != 0 { face |= 0x80; } // X -> Triangle
            out[5] = face;

            let mut sh = 0u8;
            if b1 & 0x10 != 0 { sh |= 0x01; } // L -> L1
            if b0 & 0x10 != 0 { sh |= 0x02; } // R -> R1
            if b1 & 0x20 != 0 { sh |= 0x04; out[8] = 255; } // ZL -> L2
            if b0 & 0x20 != 0 { sh |= 0x08; out[9] = 255; } // ZR -> R2
            if b1 & 0x40 != 0 { sh |= 0x10; } // Minus -> Share
            if b0 & 0x40 != 0 { sh |= 0x20; } // Plus -> Options
            if b1 & 0x80 != 0 { sh |= 0x40; } // L3
            if b0 & 0x80 != 0 { sh |= 0x80; } // R3
            out[6] = sh;

            let mut sys = 0u8;
            if b2 & 0x01 != 0 { sys |= 0x01; } // Home -> PS
            if b2 & (0x02 | 0x10) != 0 { sys |= 0x02; } // Capture / C -> Touchpad click
            out[7] = sys;
            Some(out)
        }
        // ReportIDCommon (0x05): full USB report with optional 6-axis IMU
        0x05 if len >= 17 => {
            unpack_switch_sticks12(&mut out, &raw[11..17]);
            let b0 = raw[5]; // Y=0x01, X=0x02, B=0x04, A=0x08, R=0x40, ZR=0x80
            let b1 = raw[6]; // Minus=0x01, Plus=0x02, RStick=0x04, LStick=0x08, Home=0x10, Capture=0x20, C=0x40
            let b2 = raw[7]; // Down=0x01, Up=0x02, Right=0x04, Left=0x08, L=0x40, ZL=0x80
            let mut face = dpad_hat(b2 & 0x02 != 0, b2 & 0x01 != 0, b2 & 0x08 != 0, b2 & 0x04 != 0);
            if b0 & 0x01 != 0 { face |= 0x10; }
            if b0 & 0x04 != 0 { face |= 0x20; }
            if b0 & 0x08 != 0 { face |= 0x40; }
            if b0 & 0x02 != 0 { face |= 0x80; }
            out[5] = face;

            let mut sh = 0u8;
            if b2 & 0x40 != 0 { sh |= 0x01; }
            if b0 & 0x40 != 0 { sh |= 0x02; }
            if b2 & 0x80 != 0 { sh |= 0x04; out[8] = 255; }
            if b0 & 0x80 != 0 { sh |= 0x08; out[9] = 255; }
            if b1 & 0x01 != 0 { sh |= 0x10; }
            if b1 & 0x02 != 0 { sh |= 0x20; }
            if b1 & 0x08 != 0 { sh |= 0x40; }
            if b1 & 0x04 != 0 { sh |= 0x80; }
            out[6] = sh;

            let mut sys = 0u8;
            if b1 & 0x10 != 0 { sys |= 0x01; }
            if b1 & (0x20 | 0x40) != 0 { sys |= 0x02; }
            out[7] = sys;

            if len >= 0x3D && has_motion(&raw[0x31..0x3d]) {
                let ts_us = u32::from_le_bytes([raw[0x2B], raw[0x2C], raw[0x2D], raw[0x2E]]);
                let ts16 = ((u64::from(ts_us) * 3) / 16) as u16;
                out[10..12].copy_from_slice(&ts16.to_le_bytes());
                // Align Switch 2 Pro IMU axes & scale to DS4 right-handed frame (SDL_hidapi_switch2.c):
                // SDL gyro  = [+raw_gx, +raw_gz, -raw_gy], convert 16.384 to 16 counts/dps
                // SDL accel = [+raw_ax, +raw_az, -raw_ay] (±8g -> *2 to match DS4 8192 LSB/g)
                let raw_ax = i16::from_le_bytes([raw[0x31], raw[0x32]]);
                let raw_ay = i16::from_le_bytes([raw[0x33], raw[0x34]]);
                let raw_az = i16::from_le_bytes([raw[0x35], raw[0x36]]);
                let raw_gx = i16::from_le_bytes([raw[0x37], raw[0x38]]);
                let raw_gy = i16::from_le_bytes([raw[0x39], raw[0x3A]]);
                let raw_gz = i16::from_le_bytes([raw[0x3B], raw[0x3C]]);
                let ds4_gx = ds4_gyro(i32::from(raw_gx), DS5_NS2_COUNTS_PER_DPS);
                let ds4_gy = ds4_gyro(i32::from(raw_gz), DS5_NS2_COUNTS_PER_DPS);
                let ds4_gz = ds4_gyro(-i32::from(raw_gy), DS5_NS2_COUNTS_PER_DPS);
                let ds4_ax = raw_ax.saturating_mul(2);
                let ds4_ay = raw_az.saturating_mul(2);
                let ds4_az = raw_ay.saturating_neg().saturating_mul(2);
                out[13..15].copy_from_slice(&ds4_gx.to_le_bytes());
                out[15..17].copy_from_slice(&ds4_gy.to_le_bytes());
                out[17..19].copy_from_slice(&ds4_gz.to_le_bytes());
                out[19..21].copy_from_slice(&ds4_ax.to_le_bytes());
                out[21..23].copy_from_slice(&ds4_ay.to_le_bytes());
                out[23..25].copy_from_slice(&ds4_az.to_le_bytes());
            }
            Some(out)
        }
        _ => None,
    }
}

pub(super) fn encode_ns2_hd_rumble(seq: u8, large: u8, small: u8) -> [u8; 6] {
    let lo = (u32::from(large) * 29000) / 255;
    let hi = (u32::from(small) * 29000) / 255;
    [
        0x50 | (seq & 0x0F),
        0x87,
        (((hi >> 4) as u8) & 0xFC) | 0x01,
        ((hi >> 12) as u8) | 0x20,
        ((lo as u8) & 0xC0) | 0x11,
        (lo >> 8) as u8,
    ]
}

pub(super) fn translate_switch_pro_with_subframes(raw: &[u8; SIZE], stamp: u16) -> ([u8; SIZE], [[i16; 6]; 3]) {
    let mut out = [0u8; SIZE];
    out[0] = 1;
    unpack_switch_sticks12(&mut out, &raw[6..12]);

    let b3 = raw[3]; // Y=0x01, X=0x02, B=0x04, A=0x08, R=0x40, ZR=0x80
    let b4 = raw[4]; // Minus=0x01, Plus=0x02, RStick=0x04, LStick=0x08, Home=0x10, Capture=0x20
    let b5 = raw[5]; // Down=0x01, Up=0x02, Right=0x04, Left=0x08, L=0x40, ZL=0x80

    let hat = dpad_hat(b5 & 0x02 != 0, b5 & 0x01 != 0, b5 & 0x08 != 0, b5 & 0x04 != 0);
    let mut face = hat;
    if b3 & 0x01 != 0 { face |= 0x10; } // Y -> Square
    if b3 & 0x04 != 0 { face |= 0x20; } // B -> Cross
    if b3 & 0x08 != 0 { face |= 0x40; } // A -> Circle
    if b3 & 0x02 != 0 { face |= 0x80; } // X -> Triangle
    out[5] = face;

    let mut sh = 0u8;
    if b5 & 0x40 != 0 { sh |= 0x01; } // L -> L1
    if b3 & 0x40 != 0 { sh |= 0x02; } // R -> R1
    if b5 & 0x80 != 0 { sh |= 0x04; out[8] = 255; } // ZL -> L2
    if b3 & 0x80 != 0 { sh |= 0x08; out[9] = 255; } // ZR -> R2
    if b4 & 0x01 != 0 { sh |= 0x10; } // Minus -> Share
    if b4 & 0x02 != 0 { sh |= 0x20; } // Plus -> Options
    if b4 & 0x08 != 0 { sh |= 0x40; } // L3
    if b4 & 0x04 != 0 { sh |= 0x80; } // R3
    out[6] = sh;

    let mut sys = 0u8;
    if b4 & 0x10 != 0 { sys |= 0x01; } // Home -> PS
    if b4 & 0x20 != 0 { sys |= 0x02; } // Capture -> Touchpad click
    out[7] = sys;
    out[10..12].copy_from_slice(&stamp.to_le_bytes());

    // 6-axis IMU: 3 subframes at bytes 13, 25, 37 (each [ax, ay, az, gx, gy, gz] i16 LE).
    // Align to DS4 right-handed frame (SDL_hidapi_switch.c & MotionStudio HidReading):
    //   ds4_gyro  = [-ns_gy, +ns_gz, -ns_gx]
    //   ds4_accel = [-ns_ay, +ns_az, -ns_ax] * 2 (±8g -> ±4g 8192 LSB/g)
    let mut subframes = [[0i16; 6]; 3];
    let mut sums = [0i32; 6];
    if !has_motion(&raw[13..49]) {
        out[35] = 0x80;
        out[39] = 0x80;
        return (out, subframes);
    }
    for (idx, sub) in subframes.iter_mut().enumerate() {
        let base = 13 + idx * 12;
        let ax = i16::from_le_bytes([raw[base], raw[base + 1]]);
        let ay = i16::from_le_bytes([raw[base + 2], raw[base + 3]]);
        let az = i16::from_le_bytes([raw[base + 4], raw[base + 5]]);
        let gx = i16::from_le_bytes([raw[base + 6], raw[base + 7]]);
        let gy = i16::from_le_bytes([raw[base + 8], raw[base + 9]]);
        let gz = i16::from_le_bytes([raw[base + 10], raw[base + 11]]);
        let values = [
            -i32::from(gy), i32::from(gz), -i32::from(gx),
            -2 * i32::from(ay), 2 * i32::from(az), -2 * i32::from(ax),
        ];
        for (k, v) in values.into_iter().enumerate() {
            sums[k] += v;
            sub[k] = if k < 3 {
                ds4_gyro(v, NS1_COUNTS_PER_DPS)
            } else {
                v.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
            };
        }
    }
    // DS4 carries a single sample. Average before quantization or clipping,
    // so opposite peaks do not produce a false turn.
    for (k, sum) in sums.into_iter().enumerate() {
        let avg = if k < 3 {
            ds4_gyro(sum, 3.0 * NS1_COUNTS_PER_DPS)
        } else {
            (sum as f32 / 3.0).round() as i16
        };
        out[13 + k * 2..15 + k * 2].copy_from_slice(&avg.to_le_bytes());
    }
    out[35] = 0x80;
    out[39] = 0x80;
    (out, subframes)
}

fn translate_xbox360(raw: &[u8; SIZE]) -> [u8; SIZE] {
    let mut out = [0u8; SIZE];
    out[0] = 1;
    let b0 = raw[2]; // Up=0x01, Down=0x02, Left=0x04, Right=0x08, Start=0x10, Back=0x20, L3=0x40, R3=0x80
    let b1 = raw[3]; // LB=0x01, RB=0x02, Guide=0x04, A=0x10, B=0x20, X=0x40, Y=0x80
    let lt = raw[4];
    let rt = raw[5];
    let lx = i16::from_le_bytes([raw[6], raw[7]]);
    let ly = i16::from_le_bytes([raw[8], raw[9]]);
    let rx = i16::from_le_bytes([raw[10], raw[11]]);
    let ry = i16::from_le_bytes([raw[12], raw[13]]);

    out[1] = axis_i16_to_u8(lx, false);
    out[2] = axis_i16_to_u8(ly, true);
    out[3] = axis_i16_to_u8(rx, false);
    out[4] = axis_i16_to_u8(ry, true);
    super::relay_wire::xbox(&mut out, [lx, ly, rx, ry]);

    let mut face = dpad_hat(b0 & 0x01 != 0, b0 & 0x02 != 0, b0 & 0x04 != 0, b0 & 0x08 != 0);
    if b1 & 0x40 != 0 { face |= 0x10; } // X -> Square
    if b1 & 0x10 != 0 { face |= 0x20; } // A -> Cross
    if b1 & 0x20 != 0 { face |= 0x40; } // B -> Circle
    if b1 & 0x80 != 0 { face |= 0x80; } // Y -> Triangle
    out[5] = face;

    let mut sh = 0u8;
    if b1 & 0x01 != 0 { sh |= 0x01; } // LB -> L1
    if b1 & 0x02 != 0 { sh |= 0x02; } // RB -> R1
    if lt >= 30 { sh |= 0x04; }
    if rt >= 30 { sh |= 0x08; }
    if b0 & 0x20 != 0 { sh |= 0x10; } // Back -> Share
    if b0 & 0x10 != 0 { sh |= 0x20; } // Start -> Options
    if b0 & 0x40 != 0 { sh |= 0x40; } // L3
    if b0 & 0x80 != 0 { sh |= 0x80; } // R3
    out[6] = sh;
    out[7] = if b1 & 0x04 != 0 { 0x01 } else { 0 };
    out[8] = lt;
    out[9] = rt;
    out[35] = 0x80;
    out[39] = 0x80;
    out
}

fn translate_xbox_one(raw: &[u8; SIZE]) -> [u8; SIZE] {
    let mut out = [0u8; SIZE];
    out[0] = 1;
    let b0 = raw[4]; // Menu=0x04, View=0x08, A=0x10, B=0x20, X=0x40, Y=0x80
    let b1 = raw[5]; // Up=0x01, Down=0x02, Left=0x04, Right=0x08, LB=0x10, RB=0x20, L3=0x40, R3=0x80
    let lt = ((u16::from_le_bytes([raw[6], raw[7]]) & 0x03FF) >> 2) as u8;
    let rt = ((u16::from_le_bytes([raw[8], raw[9]]) & 0x03FF) >> 2) as u8;
    let lx = i16::from_le_bytes([raw[10], raw[11]]);
    let ly = i16::from_le_bytes([raw[12], raw[13]]);
    let rx = i16::from_le_bytes([raw[14], raw[15]]);
    let ry = i16::from_le_bytes([raw[16], raw[17]]);

    out[1] = axis_i16_to_u8(lx, false);
    out[2] = axis_i16_to_u8(ly, true);
    out[3] = axis_i16_to_u8(rx, false);
    out[4] = axis_i16_to_u8(ry, true);
    super::relay_wire::xbox(&mut out, [lx, ly, rx, ry]);

    let mut face = dpad_hat(b1 & 0x01 != 0, b1 & 0x02 != 0, b1 & 0x04 != 0, b1 & 0x08 != 0);
    if b0 & 0x40 != 0 { face |= 0x10; } // X -> Square
    if b0 & 0x10 != 0 { face |= 0x20; } // A -> Cross
    if b0 & 0x20 != 0 { face |= 0x40; } // B -> Circle
    if b0 & 0x80 != 0 { face |= 0x80; } // Y -> Triangle
    out[5] = face;

    let mut sh = 0u8;
    if b1 & 0x10 != 0 { sh |= 0x01; } // LB -> L1
    if b1 & 0x20 != 0 { sh |= 0x02; } // RB -> R1
    if lt >= 30 { sh |= 0x04; }
    if rt >= 30 { sh |= 0x08; }
    if b0 & 0x08 != 0 { sh |= 0x10; } // View -> Share
    if b0 & 0x04 != 0 { sh |= 0x20; } // Menu -> Options
    if b1 & 0x40 != 0 { sh |= 0x40; } // L3
    if b1 & 0x80 != 0 { sh |= 0x80; } // R3
    out[6] = sh;
    out[8] = lt;
    out[9] = rt;
    out[35] = 0x80;
    out[39] = 0x80;
    out
}

fn select(pipes: &[Pipe]) -> Option<u8> {
    let mut input = None;
    for p in pipes {
        if p.kind != 3 || p.id & 0x70 != 0 || p.id & 15 == 0 || p.interval == 0 {
            return None;
        }
        if p.id & 128 != 0 {
            if input.is_some() || usize::from(p.packet) != SIZE {
                return None;
            }
            input = Some(p.id);
        }
    }
    input
}

fn valid_report(length: u32, id: u8) -> bool {
    length == SIZE as u32 && id == 1
}

// A pending read must outlive even an unsuccessful nonblocking completion
// check. Only a terminal result permits us to release or reuse its buffers.
pub(super) fn complete_read(pending: &mut bool, ok: i32) -> io::Result<()> {
    const ERROR_IO_INCOMPLETE: i32 = 996;
    let error = (ok == 0).then(io::Error::last_os_error);
    *pending = matches!(
        error.as_ref().and_then(io::Error::raw_os_error),
        Some(ERROR_IO_INCOMPLETE | ERROR_IO_PENDING)
    );
    error.map_or(Ok(()), Err)
}

// These two buffers never move, even while the enclosing Vec grows. Never
// inspect either buffer between submission and observed completion.
struct Slot {
    event: OwnedHandle,
    request: Box<UnsafeCell<OVERLAPPED>>,
    data: Box<UnsafeCell<[u8; SIZE]>>,
    pending: bool,
}

impl Slot {
    fn new() -> Result<Self, String> {
        let event = unsafe { CreateEventW(null_mut(), 1, 0, std::ptr::null()) };
        if event.is_null() {
            return Err(io::Error::last_os_error().to_string());
        }
        Ok(Self {
            event: unsafe { OwnedHandle::from_raw_handle(event) },
            request: Box::new(UnsafeCell::new(unsafe { std::mem::zeroed() })),
            data: Box::new(UnsafeCell::new([0; SIZE])),
            pending: false,
        })
    }

    fn submit(&mut self, usb: RawHandle, endpoint: u8) -> Result<(), String> {
        debug_assert!(!self.pending);
        unsafe {
            let event = self.event.as_raw_handle();
            check(ResetEvent(event), "ResetEvent")?;
            let request = self.request.get();
            request.write(std::mem::zeroed());
            (*request).hEvent = event;
            let ok = WinUsb_ReadPipe(
                usb,
                endpoint,
                self.data.get().cast(),
                SIZE as u32,
                null_mut(),
                request,
            );
            if ok == 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() != Some(ERROR_IO_PENDING) {
                    return Err(format!("WinUSB ReadPipe: {error}"));
                }
            }
            self.pending = true;
        }
        Ok(())
    }
}

// Arc keeps the interface and the exclusive File alive until both endpoints
// have quiesced. Neither reader nor writer ever takes ownership of the raw handle.
struct Connection {
    file: File,
    usb: RawHandle,
}

// SAFETY: WinUSB supports simultaneous transfers on different pipes. Configuration
// completes before sharing. Each pipe transfer has its own OVERLAPPED and event.
// The writer is joined before aborting reads and freeing the interface.
unsafe impl Send for Connection {}
unsafe impl Sync for Connection {}

impl Drop for Connection {
    fn drop(&mut self) {
        unsafe { WinUsb_Free(self.usb) };
    }
}

struct UsbOutput {
    connection: Arc<Connection>,
    interface_number: u8,
    kind: DeviceKind,
    out_endpoint: Option<u8>,
}

pub(super) struct Reader {
    connection: Arc<Connection>,
    feedback: Feedback,
    watch: ReportWatch,
    interface: [u8; 9],
    kind: DeviceKind,
    hid_layout: Option<HidLayout>,
    imu_calib: Option<SonyImuCalib>,
    last_hw_ts: Option<u32>,
    last_wall: Option<std::time::Instant>,
    ns1_stamp: u16,
    endpoint: u8,
    out_endpoint: Option<u8>,
    slots: Vec<Slot>,
    next: usize,
    last_frame: [u8; SIZE],
    xbox: xbox::Controls,
}

// The first RW open must succeed. Probe equivalent and read-only clients.
// A refusal is evidence for this second open only, not a process ACL.
fn check_conflict<T>(attempt: io::Result<T>) -> Result<(), String> {
    match attempt {
        Err(e) if matches!(e.raw_os_error(), Some(32 | 5)) => Ok(()),
        Err(e) => Err(format!("无法确认读取限制，停止采集 · {e}")),
        Ok(_) => Err("仍可打开第二个读取句柄，已停止采集".into()),
    }
}
impl Reader {
    pub(super) fn open(path: &str) -> Result<Self, String> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OVERLAPPED)
            .open(path)
            .map_err(|e| format!("WinUSB 独占打开失败: {e}"))?;
        check_conflict(
            OpenOptions::new()
                .read(true)
                .write(true)
                .share_mode(3)
                .custom_flags(FILE_FLAG_OVERLAPPED)
                .open(path),
        )?;
        check_conflict(
            OpenOptions::new()
                .read(true)
                .share_mode(7)
                .custom_flags(FILE_FLAG_OVERLAPPED)
                .open(path),
        )?;
        let mut usb = null_mut();
        unsafe {
            check(
                WinUsb_Initialize(file.as_raw_handle(), &mut usb),
                "Initialize",
            )?;
        }
        // From this point all failure paths run Drop, even a partial queue.
        let mut neutral = [0u8; SIZE];
        neutral[0] = 1;
        neutral[1..5].fill(128);
        neutral[5] = 8;
        neutral[35] = 0x80;
        neutral[39] = 0x80;
        let mut reader = Self {
            connection: Arc::new(Connection { file, usb }),
            feedback: Feedback::default(),
            watch: ReportWatch::new(super::winusb::instance(path).as_deref()),
            kind: DeviceKind::Ds4,
            interface: [0; 9],
            hid_layout: None,
            imu_calib: None,
            last_hw_ts: None,
            last_wall: None,
            ns1_stamp: 0,
            endpoint: 0,
            out_endpoint: None,
            slots: Vec::with_capacity(DEPTH),
            next: 0,
            last_frame: neutral,
            xbox: xbox::Controls::default(),
        };
        reader.configure()?;
        for _ in 0..DEPTH {
            reader.slots.push(Slot::new()?);
            reader
                .slots
                .last_mut()
                .unwrap()
                .submit(usb, reader.endpoint)?;
        }
        reader.bind_feedback();
        Ok(reader)
    }

    fn descriptor<const N: usize>(&self, kind: u8) -> Result<[u8; N], String> {
        let mut data = [0; N];
        let mut len = 0;
        unsafe {
            check(
                WinUsb_GetDescriptor(self.connection.usb, kind, 0, 0, data.as_mut_ptr(), N as u32, &mut len),
                "GetDescriptor",
            )?;
        }
        if len as usize != N {
            return Err("WinUSB 描述符长度不匹配".into());
        }
        Ok(data)
    }

    fn output(&self) -> UsbOutput {
        UsbOutput {
            connection: Arc::clone(&self.connection),
            kind: motor_kind(self.kind, &self.interface),
            interface_number: self.interface[2],
            out_endpoint: self.out_endpoint,
        }
    }

    fn write_out(&self, data: &[u8]) -> bool {
        // Only used during device initialization, before starting capture.
        self.output().write_out(data)
    }

    fn bind_feedback(&mut self) {
        self.feedback.bind(self.output());
    }

    fn configure(&mut self) -> Result<(), String> {
        let mut iface = [0; 9];
        unsafe {
            check(
                WinUsb_QueryInterfaceSettings(self.connection.usb, 0, iface.as_mut_ptr()),
                "Interface",
            )?;
            self.interface = iface;
            let dev_desc = self.descriptor(1)?;
            self.kind = detect_kind(dev_desc).ok_or("WinUSB 设备不是受支持的实体手柄")?;
            self.xbox = xbox::Controls::new(u16::from_le_bytes([dev_desc[10], dev_desc[11]]));
            let mut pipes = vec![Pipe::default(); iface[4] as usize];
            for (i, pipe) in pipes.iter_mut().enumerate() {
                check(WinUsb_QueryPipe(self.connection.usb, 0, i as u8, pipe), "QueryPipe")?;
            }
            if self.kind == DeviceKind::Ds4 {
                if !valid(dev_desc, self.descriptor(2)?, iface) {
                    return Err("WinUSB 设备不是支持的 DS4 USB 接口".into());
                }
                self.endpoint = select(&pipes).ok_or("WinUSB 缺少唯一的 64 字节中断输入端点")?;
                let (_, out_ep) = select_pipes(&pipes);
                self.out_endpoint = out_ep;
                if let Some(ep) = self.out_endpoint {
                    let mut out_timeout = 150u32;
                    let _ = WinUsb_SetPipePolicy(
                        self.connection.usb,
                        ep,
                        PIPE_TRANSFER_TIMEOUT,
                        4,
                        (&raw mut out_timeout).cast(),
                    );
                }
                let mut timeout = 1000u32;
                check(
                    WinUsb_SetPipePolicy(
                        self.connection.usb,
                        self.endpoint,
                        PIPE_TRANSFER_TIMEOUT,
                        4,
                        (&raw mut timeout).cast(),
                    ),
                    "PIPE_TRANSFER_TIMEOUT",
                )?;
                let mut ctrl_timeout = 500u32;
                let _ = WinUsb_SetPipePolicy(
                    self.connection.usb,
                    0,
                    PIPE_TRANSFER_TIMEOUT,
                    4,
                    (&raw mut ctrl_timeout).cast(),
                );
                let mut report = [0u8; 1024];
                let setup = Setup {
                    kind: 0x81,
                    request: 6,
                    value: 0x2200,
                    index: u16::from(iface[2]),
                    length: 1024,
                };
                let mut len = 0;
                check(
                    WinUsb_ControlTransfer(
                        self.connection.usb,
                        setup,
                        report.as_mut_ptr(),
                        1024,
                        &mut len,
                        null_mut(),
                    ),
                    "GET_DESCRIPTOR",
                )?;
                if !(8..=1024).contains(&len) || report[..8] != [5, 1, 9, 5, 0xa1, 1, 0x85, 1] {
                    return Err("WinUSB 游戏手柄报告描述符不符".into());
                }
                let mut calib = [0u8; 37];
                let calib_setup = Setup {
                    kind: 0xA1,
                    request: 0x01, // HID GET_REPORT
                    value: 0x0302, // Feature report 0x02 (DS4 Calibration)
                    index: u16::from(iface[2]),
                    length: calib.len() as u16,
                };
                let mut calib_len = 0u32;
                if WinUsb_ControlTransfer(
                    self.connection.usb,
                    calib_setup,
                    calib.as_mut_ptr(),
                    calib.len() as u32,
                    &mut calib_len,
                    null_mut(),
                ) != 0
                {
                    self.imu_calib = SonyImuCalib::parse_usb(&calib[..calib_len as usize], 0x02);
                }
                let mut raw = 1u8;
                check(
                    WinUsb_SetPipePolicy(self.connection.usb, self.endpoint, RAW_IO, 1, (&raw mut raw).cast()),
                    "RAW_IO",
                )?;
                return Ok(());
            }

            let (in_ep, out_ep) = select_pipes(&pipes);
            self.endpoint = in_ep.ok_or("WinUSB 缺少中断输入端点")?;
            self.out_endpoint = out_ep;
            if matches!(
                self.kind,
                DeviceKind::DualSense | DeviceKind::DualSenseEdge | DeviceKind::Switch2Pro
            ) && iface[5] != 3
            {
                return Err("WinUSB 接口不是 HID 游戏手柄端点".into());
            }
            if matches!(
                self.kind,
                DeviceKind::SwitchPro
                    | DeviceKind::Switch2Pro
                    | DeviceKind::DualSense
                    | DeviceKind::DualSenseEdge
            ) {
                let mut in_timeout = 1000u32;
                let _ = WinUsb_SetPipePolicy(
                    self.connection.usb,
                    self.endpoint,
                    PIPE_TRANSFER_TIMEOUT,
                    4,
                    (&raw mut in_timeout).cast(),
                );
            }
            if let Some(ep) = self.out_endpoint {
                let mut out_timeout = 150u32;
                let _ = WinUsb_SetPipePolicy(
                    self.connection.usb,
                    ep,
                    PIPE_TRANSFER_TIMEOUT,
                    4,
                    (&raw mut out_timeout).cast(),
                );
            }
            match self.kind {
                DeviceKind::DualSense | DeviceKind::DualSenseEdge => {
                    let mut ctrl_timeout = 500u32;
                    let _ = WinUsb_SetPipePolicy(
                        self.connection.usb,
                        0,
                        PIPE_TRANSFER_TIMEOUT,
                        4,
                        (&raw mut ctrl_timeout).cast(),
                    );
                    let mut calib = [0u8; 41];
                    let setup = Setup {
                        kind: 0xA1,
                        request: 0x01, // HID GET_REPORT
                        value: 0x0305, // Feature report 0x05 (Calibration)
                        index: u16::from(iface[2]),
                        length: calib.len() as u16,
                    };
                    let mut len = 0u32;
                    if WinUsb_ControlTransfer(
                        self.connection.usb,
                        setup,
                        calib.as_mut_ptr(),
                        calib.len() as u32,
                        &mut len,
                        null_mut(),
                    ) != 0
                    {
                        self.imu_calib = SonyImuCalib::parse_usb(&calib[..len as usize], 0x05);
                    }
                    let mut raw = 1u8;
                    let _ = WinUsb_SetPipePolicy(
                        self.connection.usb,
                        self.endpoint,
                        RAW_IO,
                        1,
                        (&raw mut raw).cast(),
                    );
                }
                DeviceKind::SwitchPro => {
                    self.write_out(&[0x80, 0x02]);
                    self.write_out(&[0x80, 0x04]);
                    let mut imu = [0u8; 12];
                    imu[0] = 0x01;
                    imu[1] = 0x01;
                    imu[10] = 0x40;
                    imu[11] = 0x01;
                    self.write_out(&imu);
                    let mut mode = [0u8; 12];
                    mode[0] = 0x01;
                    mode[1] = 0x02;
                    mode[10] = 0x03;
                    mode[11] = 0x30;
                    self.write_out(&mode);
                    let mut vib = [0u8; 12];
                    vib[0] = 0x01;
                    vib[1] = 0x03;
                    vib[10] = 0x48;
                    vib[11] = 0x01;
                    self.write_out(&vib);
                }
                DeviceKind::Xbox360 => {
                    self.write_out(&[0x01, 0x03, 0x06]);
                }
                DeviceKind::XboxOne => {
                    self.write_out(&[0x05, 0x20, 0x00, 0x01, 0x00]);
                }
                DeviceKind::AutoXbox => {
                    if iface[5] == 0xFF && iface[6] == 0x5D && iface[7] == 0x01 {
                        self.write_out(&[0x01, 0x03, 0x06]);
                    } else if iface[5] == 0xFF && iface[6] == 0x47 && iface[7] == 0xD0 {
                        self.write_out(&[0x05, 0x20, 0x00, 0x01, 0x00]);
                    } else if iface[5] == 3 {
                        self.kind = DeviceKind::GenericHid;
                        let mut ctrl_timeout = 500u32;
                        let _ = WinUsb_SetPipePolicy(
                            self.connection.usb,
                            0,
                            PIPE_TRANSFER_TIMEOUT,
                            4,
                            (&raw mut ctrl_timeout).cast(),
                        );
                        let mut report = [0u8; 1024];
                        let setup = Setup {
                            kind: 0x81,
                            request: 6,
                            value: 0x2200,
                            index: u16::from(iface[2]),
                            length: 1024,
                        };
                        let mut len = 0;
                        if WinUsb_ControlTransfer(
                            self.connection.usb,
                            setup,
                            report.as_mut_ptr(),
                            1024,
                            &mut len,
                            null_mut(),
                        ) != 0
                            && (2..=1024).contains(&len)
                        {
                            self.hid_layout = HidLayout::parse(&report[..len as usize]);
                        }
                    } else if iface[5] != 0xFF {
                        return Err("WinUSB 接口不是受支持的游戏手柄端点".into());
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    pub(super) fn native_buttons(&self) -> u32 { self.watch.native_buttons }

    pub(super) fn read(&mut self) -> Result<[u8; SIZE], String> {
        // A quiet device may legitimately send nothing while a button is held.
        // Only a real decoded report can satisfy the FIRST-report launch gate.
        let start = std::time::Instant::now();
        loop {
            let packet = self.read_packet()?;
            if self.watch.has_report() {
                return Ok(packet.frame);
            }
            if super::switcher::restoring() || start.elapsed() >= std::time::Duration::from_millis(1500) {
                return Err("WinUSB 尚未收到首份有效输入报告".into());
            }
        }
    }

    pub(super) fn read_packet(&mut self) -> Result<PhysicalPacket, String> {
        let packet = self.receive_packet()?;
        self.watch.finish(packet, &self.last_frame)
    }

    fn receive_packet(&mut self) -> Result<Option<PhysicalPacket>, String> {
        let event_driven = matches!(
            self.kind,
            DeviceKind::Xbox360
                | DeviceKind::XboxOne
                | DeviceKind::AutoXbox
                | DeviceKind::GenericHid
                | DeviceKind::Switch2Pro
        );
        let wait_ms = if event_driven { 50 } else { 1500 };
        for _ in 0..16 {
            if super::switcher::restoring() {
                return Err("WinUSB 读取已取消".into());
            }
            let slot = &mut self.slots[self.next];
            if !slot.pending {
                return Err("WinUSB 读取队列已停止".into());
            }
            let mut len = 0;
            let data = unsafe {
                match WaitForSingleObject(slot.event.as_raw_handle(), wait_ms) {
                    0 => (),
                    258 if event_driven => {
                        return Ok(None);
                    }
                    258 => return Err("WinUSB 中断读取超时".into()),
                    _ => return Err(io::Error::last_os_error().to_string()),
                }
                let ok = WinUsb_GetOverlappedResult(self.connection.usb, slot.request.get(), &mut len, 0);
                if let Err(err) = complete_read(&mut slot.pending, ok) {
                    if event_driven && err.raw_os_error() == Some(121) {
                        slot.submit(self.connection.usb, self.endpoint)?;
                        self.next = (self.next + 1) % DEPTH;
                        return Ok(None);
                    }
                    return Err(format!("WinUSB GetOverlappedResult: {err}"));
                }
                *slot.data.get()
            };
            slot.submit(self.connection.usb, self.endpoint)?;
            self.next = (self.next + 1) % DEPTH;
            let now = std::time::Instant::now();
            let wall_dt = self
                .last_wall
                .replace(now)
                .map(|prev| now.duration_since(prev).as_secs_f32().clamp(0.0002, 0.050));

            match self.kind {
                DeviceKind::Ds4 => {
                    if !valid_report(len, data[0]) {
                        return Err("WinUSB 无效的 DS4 输入报告".into());
                    }
                    let mut out = data;
                    let has_imu = normalize_sony_imu(&mut out, self.imu_calib.as_ref(), false);
                    let ts16 = u16::from_le_bytes([data[10], data[11]]);
                    let dt_sec = self
                        .last_hw_ts
                        .map(|prev| ts16.wrapping_sub(prev as u16) as f32 * (16.0 / 3_000_000.0))
                        .filter(|&dt| (0.0001..=0.050).contains(&dt))
                        .or(wall_dt);
                    self.last_hw_ts = Some(u32::from(ts16));
                    self.last_frame = out;
                    return Ok(Some(PhysicalPacket {
                        frame: out,
                        native_buttons: 0,
                        ns1_subframes: None,
                        dt_sec,
                        has_imu,
                    }));
                }
                DeviceKind::DualSense | DeviceKind::DualSenseEdge => {
                    if len == SIZE as u32 && data[0] == 0x01 {
                        let out = translate_dualsense(&data, self.imu_calib.as_ref());
                        let ts32 = u32::from_le_bytes([data[28], data[29], data[30], data[31]]);
                        let dt_sec = self
                            .last_hw_ts
                            .map(|prev| ts32.wrapping_sub(prev) as f32 / 3_000_000.0)
                            .filter(|&dt| (0.0001..=0.050).contains(&dt))
                            .or(wall_dt);
                        self.last_hw_ts = Some(ts32);
                        self.last_frame = out;
                        return Ok(Some(PhysicalPacket {
                            frame: out,
                            native_buttons: super::preview::extra_buttons(self.kind_code(), &data[..(len as usize).min(data.len())]),
                            ns1_subframes: None,
                            dt_sec,
                            has_imu: has_motion(&data[16..28]),
                        }));
                    }
                }
                DeviceKind::SwitchPro => {
                    if len >= 49 && data[0] == 0x30 {
                        self.ns1_stamp = self.ns1_stamp.wrapping_add(938);
                        let (out, subs) = translate_switch_pro_with_subframes(&data, self.ns1_stamp);
                        self.last_frame = out;
                        return Ok(Some(PhysicalPacket {
                            frame: out,
                            native_buttons: super::preview::extra_buttons(self.kind_code(), &data[..(len as usize).min(data.len())]),
                            ns1_subframes: Some(subs),
                            dt_sec: Some(wall_dt.unwrap_or(0.005).clamp(0.001, 0.025)),
                            has_imu: has_motion(&data[13..49]),
                        }));
                    }
                }
                DeviceKind::Switch2Pro => {
                    if let Some(frame) = translate_switch2_pro(&data, len) {
                        let has_imu = data[0] == 0x05 && len >= 0x3D && has_motion(&data[0x31..0x3d]);
                        let dt_sec = if has_imu {
                            let ts_us = u32::from_le_bytes([
                                data[0x2B],
                                data[0x2C],
                                data[0x2D],
                                data[0x2E],
                            ]);
                            let dt = self
                                .last_hw_ts
                                .map(|prev| ts_us.wrapping_sub(prev) as f32 * 1e-6)
                                .filter(|&d| (0.0001..=0.050).contains(&d))
                                .or(wall_dt);
                            self.last_hw_ts = Some(ts_us);
                            dt
                        } else {
                            None
                        };
                        self.last_frame = frame;
                        return Ok(Some(PhysicalPacket {
                            frame,
                            native_buttons: super::preview::extra_buttons(self.kind_code(), &data[..(len as usize).min(data.len())]),
                            ns1_subframes: None,
                            dt_sec,
                            has_imu,
                        }));
                    }
                }
                DeviceKind::Xbox360 => {
                    if len >= 20 && data[0] == 0x00 && data[1] == 0x14 {
                        self.last_frame = translate_xbox360(&data);
                        return Ok(Some(PhysicalPacket {
                            frame: self.last_frame,
                            native_buttons: 0,
                            ns1_subframes: None,
                            dt_sec: None,
                            has_imu: false,
                        }));
                    }
                }
                DeviceKind::XboxOne => {
                    let accepted = self.xbox.update(&data[..(len as usize).min(data.len())]);
                    let state = len >= 18 && data[0] == 0x20;
                    if state {
                        self.last_frame = translate_xbox_one(&data);
                    }
                    if state || accepted {
                        self.last_frame[7] = u8::from(self.xbox.guide());
                        return Ok(Some(PhysicalPacket {
                            frame: self.last_frame,
                            native_buttons: if accepted { self.xbox.buttons() } else { 0 },
                            ns1_subframes: None,
                            dt_sec: None,
                            has_imu: false,
                        }));
                    }
                }
                DeviceKind::AutoXbox => {
                    if len >= 20 && data[0] == 0x00 && data[1] == 0x14 {
                        self.last_frame = translate_xbox360(&data);
                        return Ok(Some(PhysicalPacket {
                            frame: self.last_frame,
                            native_buttons: 0,
                            ns1_subframes: None,
                            dt_sec: None,
                            has_imu: false,
                        }));
                    }
                    if len >= 18 && data[0] == 0x20 {
                        self.last_frame = translate_xbox_one(&data);
                        return Ok(Some(PhysicalPacket {
                            frame: self.last_frame,
                            native_buttons: 0,
                            ns1_subframes: None,
                            dt_sec: None,
                            has_imu: false,
                        }));
                    }
                }
                DeviceKind::GenericHid => {
                    let slice = &data[..(len as usize).min(SIZE)];
                    if !slice.is_empty() {
                        if let Some(ref layout) = self.hid_layout {
                            if layout.report_id.is_none_or(|rid| slice[0] == rid) {
                                self.last_frame = translate_generic_hid(slice, layout);
                                return Ok(Some(PhysicalPacket {
                                    frame: self.last_frame,
                                    native_buttons: 0,
                                    ns1_subframes: None,
                                    dt_sec: None,
                                    has_imu: false,
                                }));
                            }
                        } else {
                            self.last_frame = translate_generic_hid_fallback(slice);
                            return Ok(Some(PhysicalPacket {
                                frame: self.last_frame,
                                native_buttons: 0,
                                ns1_subframes: None,
                                dt_sec: None,
                                has_imu: false,
                            }));
                        }
                    }
                }
            }
        }
        if event_driven {
            return Ok(None);
        }
        Err("WinUSB 未收到有效手柄输入报告".into())
    }

    pub(super) fn relay_kind(&self) -> u8 { if self.xbox.elite() { 10 } else { self.kind_code() } }
    pub(super) fn kind_code(&self) -> u8 {
        match self.kind {
            DeviceKind::Ds4 => 1,
            DeviceKind::SwitchPro => 2,
            DeviceKind::Xbox360 | DeviceKind::AutoXbox => 3,
            DeviceKind::XboxOne => 4,
            DeviceKind::GenericHid => 5,
            DeviceKind::DualSense => 6,
            DeviceKind::DualSenseEdge => 7,
            DeviceKind::Switch2Pro => 8,
        }
    }
}

impl UsbOutput {
    fn write_out(&self, data: &[u8]) -> bool {
        let Some(ep) = self.out_endpoint else { return false };
        self.transfer(data.len(), 150, |written, ov| unsafe {
            WinUsb_WritePipe(
                self.connection.usb,
                ep,
                data.as_ptr(),
                data.len() as u32,
                written,
                ov,
            )
        })
    }

    fn set_report(&self, value: u16, data: &mut [u8]) -> bool {
        let setup = Setup {
            kind: 0x21,
            request: 0x09,
            value,
            index: self.interface_number.into(),
            length: data.len() as u16,
        };
        self.transfer(data.len(), 500, |written, ov| unsafe {
            WinUsb_ControlTransfer(
                self.connection.usb,
                setup,
                data.as_mut_ptr(),
                data.len() as u32,
                written,
                ov,
            )
        })
    }

    fn transfer(
        &self,
        len: usize,
        timeout_ms: u32,
        submit: impl FnOnce(*mut u32, *mut OVERLAPPED) -> i32,
    ) -> bool {
        let mut written = 0u32;
        unsafe {
            let ev = CreateEventW(null_mut(), 1, 0, null_mut());
            if ev.is_null() {
                // The shared device has several concurrent reads. Its signalled
                // state cannot be used as completion evidence for this write.
                return false;
            }
            let event = OwnedHandle::from_raw_handle(ev);
            let mut ov: OVERLAPPED = std::mem::zeroed();
            ov.hEvent = event.as_raw_handle();
            let ok = submit(&mut written, &mut ov);
            let done = if ok != 0 {
                true
            } else if io::Error::last_os_error().raw_os_error() == Some(ERROR_IO_PENDING) {
                if WaitForSingleObject(event.as_raw_handle(), timeout_ms) != 0 {
                    CancelIoEx(self.connection.file.as_raw_handle(), &mut ov);
                }
                WinUsb_GetOverlappedResult(self.connection.usb, &mut ov, &mut written, 1) != 0
            } else {
                false
            };
            done && written as usize == len
        }
    }
}

impl Output for UsbOutput {
    fn timing(&self) -> Timing {
        match self.kind {
            DeviceKind::SwitchPro => Timing::Switch,
            DeviceKind::Switch2Pro => Timing::Switch2,
            _ => Timing::Latched,
        }
    }

    fn rumble(&mut self, large: u8, small: u8) -> bool {
        if self.out_endpoint.is_none()
            && !matches!(
                self.kind,
                DeviceKind::Ds4
                    | DeviceKind::DualSense
                    | DeviceKind::DualSenseEdge
                    | DeviceKind::Switch2Pro
            )
        {
            return false;
        }
        match self.kind {
            DeviceKind::Ds4 => {
                // DS4 USB output report 0x05: flags=0x01 (rumble only, preserve LED)
                let mut report = [0u8; 32];
                report[0] = 0x05;
                report[1] = 0x01;
                report[4] = small;
                report[5] = large;
                self.write_out(&report) || self.set_report(0x0205, &mut report)
            }
            DeviceKind::DualSense | DeviceKind::DualSenseEdge => {
                // DualSense USB output report 0x02 (48B: ID + 47B DS5EffectsState_t)
                let mut report = [0u8; 48];
                report[0] = 0x02;
                report[1] = 0x03; // compat rumble + disable audio haptics
                report[3] = small;
                report[4] = large;
                report[39] = 0x04; // enhanced rumble emulation on newer firmware
                self.write_out(&report) || self.set_report(0x0202, &mut report)
            }
            DeviceKind::Xbox360 | DeviceKind::AutoXbox => {
                self.write_out(&[0x00, 0x08, 0x00, large, small, 0x00, 0x00, 0x00])
            }
            DeviceKind::XboxOne => self.write_out(&xbox_one_rumble(large, small)),
            DeviceKind::SwitchPro => {
                static NS_RUMBLE_SEQ: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
                let mut report = [0u8; 10];
                report[0] = 0x10;
                report[1] = NS_RUMBLE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed) & 0x0F;
                super::motors::switch_bands(&mut report[2..10],large,small);
                self.write_out(&report)
            }
            DeviceKind::Switch2Pro => {
                static NS2_RUMBLE_SEQ: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
                let seq = NS2_RUMBLE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let side = encode_ns2_hd_rumble(seq, large, small);
                let mut report = [0u8; SIZE];
                report[0] = 0x02;
                report[1..7].copy_from_slice(&side);
                report[17..23].copy_from_slice(&side);
                if self.write_out(&report) { return true; }
                let mut payload = [0u8; 32];
                payload[..6].copy_from_slice(&side);
                payload[16..22].copy_from_slice(&side);
                self.set_report(0x0202, &mut payload)
            }
            DeviceKind::GenericHid => false,
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.feedback.close();
        unsafe {
            if self.slots.iter().any(|s| s.pending) {
                // Cancellation only requests termination. Drain *every* slot
                // before freeing the interface, buffers, events and file.
                CancelIoEx(self.connection.file.as_raw_handle(), null_mut());
                WinUsb_AbortPipe(self.connection.usb, self.endpoint);
                for slot in self.slots.iter_mut().filter(|s| s.pending) {
                    let mut len = 0;
                    WinUsb_GetOverlappedResult(self.connection.usb, slot.request.get(), &mut len, 1);
                    slot.pending = false;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn heartbeat_keeps_long_press_without_replaying_gyro_or_proving_first_input() {
        use std::time::{Duration, Instant};
        let mut watch = ReportWatch::new(Some(r"HID\TEST"));
        let now = Instant::now();
        let mut raw = [0; SIZE];
        raw[0] = 1;
        raw[5] = 0x28;
        raw[13..19].fill(77);
        raw[19..25].fill(99);
        let idle = watch.finish_at(None, &raw, now, |_| panic!("too early")).unwrap();
        assert!(!watch.has_report());
        assert!(!idle.has_imu && idle.dt_sec.is_none());
        assert_eq!(&idle.frame[13..19], &[0; 6]);
        let real = PhysicalPacket {
            frame: raw,
            native_buttons: 1<<6,
            ns1_subframes: None,
            dt_sec: Some(0.004),
            has_imu: true,
        };
        assert_eq!(watch.finish_at(Some(real), &raw, now, |_| panic!()).unwrap().frame, raw);
        assert!(watch.has_report());
        for seconds in [1, 30, 3600] {
            let replay = watch.finish_at(None, &raw, now + Duration::from_secs(seconds), |_| false).unwrap();
            assert_eq!(replay.native_buttons, 1<<6);
            assert_eq!(replay.frame[5], raw[5]);
            assert_eq!(replay.frame[19..25], raw[19..25]);
            assert_eq!(replay.frame[13..19], [0; 6]);
            assert_eq!(watch.last_report, Some(now));
        }
        let later = now + Duration::from_secs(3601);
        assert!(watch.finish_at(None, &raw, later, |_| true).is_err());
    }

    #[test]
    fn sharing_requires_specific_conflict() {
        assert!(check_conflict(Ok(())).is_err());
        assert!(check_conflict::<()>(Err(io::Error::from_raw_os_error(5))).is_ok());
        assert!(check_conflict::<()>(Err(io::Error::from_raw_os_error(2))).is_err());
        assert!(check_conflict::<()>(Err(io::Error::from_raw_os_error(32))).is_ok());
    }
    #[test]
    fn native_layout() {
        assert_eq!(size_of::<Setup>(), 8);
        assert_eq!(size_of::<Pipe>(), 12);
        assert_eq!(size_of::<OVERLAPPED>(), 32);
    }
    #[test]
    fn rejects_foreign_descriptors() {
        let d = [18, 1, 0, 2, 0, 0, 0, 64, 0x4c, 5, 0xcc, 9, 0, 1, 1, 2, 0, 1];
        let c = [9, 2, 41, 0, 1, 1, 0, 128, 1];
        let i = [9, 4, 0, 0, 2, 3, 0, 0, 0];
        assert!(valid(d, c, i));
        // Composite DS4 v2 (e.g. 4 interfaces, HID on MI_03) must be accepted.
        let mut multi = c;
        multi[4] = 4;
        let mut mi3 = i;
        mi3[2] = 3;
        assert!(valid(d, multi, mi3));
        // DS4 v1 (054C:05C4) must also be accepted.
        let mut v1 = d;
        v1[10] = 0xc4;
        v1[11] = 0x05;
        assert!(valid(v1, c, i));
        for idx in [8, 10] {
            let mut bad = d;
            bad[idx] += 1;
            assert!(!valid(bad, c, i));
        }
        let mut zero_cfg = c;
        zero_cfg[4] = 0;
        assert!(!valid(d, zero_cfg, i));
        for idx in [3, 4, 5, 6, 7] {
            let mut bad = i;
            bad[idx] += 1;
            assert!(!valid(d, c, bad));
        }
    }
    #[test]
    fn parses_and_translates_generic_hid() {
        // Minimal HID gamepad descriptor: X, Y (8-bit 0..255), Hat (4-bit 0..7), 4 buttons (1-bit)
        let desc = [
            0x05, 0x01, // Usage Page (Generic Desktop)
            0x09, 0x05, // Usage (Game Pad)
            0xA1, 0x01, // Collection (Application)
            0x09, 0x30, // Usage (X)
            0x09, 0x31, // Usage (Y)
            0x15, 0x00, // Logical Min (0)
            0x26, 0xFF, 0x00, // Logical Max (255)
            0x75, 0x08, // Report Size (8)
            0x95, 0x02, // Report Count (2)
            0x81, 0x02, // Input (Data,Var,Abs)
            0x05, 0x09, // Usage Page (Button)
            0x19, 0x01, // Usage Min (1)
            0x29, 0x04, // Usage Max (4)
            0x75, 0x01, // Report Size (1)
            0x95, 0x04, // Report Count (4)
            0x81, 0x02, // Input (Data,Var,Abs)
            0xC0, // End Collection
        ];
        let layout = HidLayout::parse(&desc).unwrap();
        let frame = translate_generic_hid(&[0, 255, 0b0101], &layout);
        assert_eq!(frame[0], 1);
        assert_eq!(frame[1], 0);
        assert_eq!(frame[2], 255);
        assert_eq!(frame[5] & 0x0F, 8);
        assert_eq!(frame[5] & 0x50, 0x50); // Square (btn 1) + Circle (btn 3)
    }
    #[test]
    fn rejects_ambiguous_pipes_and_bad_reports() {
        let p = Pipe {
            kind: 3,
            id: 0x84,
            packet: 64,
            interval: 1,
        };
        assert_eq!(select(&[p, Pipe { id: 3, ..p }]), Some(0x84));
        assert!(select(&[]).is_none());
        assert!(select(&[p, p]).is_none());
        for bad in [
            Pipe { kind: 2, ..p },
            Pipe { packet: 32, ..p },
            Pipe { id: 2, ..p },
            Pipe { id: 0x80, ..p },
            Pipe { id: 0x94, ..p },
            Pipe { interval: 0, ..p },
        ] {
            assert!(select(&[bad]).is_none());
        }
        assert!(valid_report(64, 1));
        assert!(!valid_report(63, 1));
        assert!(!valid_report(64, 2));
    }

    #[test]
    fn detects_and_translates_dualsense_and_edge() {
        let mut dev = [18u8, 1, 0, 2, 0, 0, 0, 64, 0x4c, 0x05, 0xe6, 0x0c, 0, 1, 1, 2, 0, 1];
        assert_eq!(detect_kind(dev), Some(DeviceKind::DualSense));
        dev[10..12].copy_from_slice(&0x0df2u16.to_le_bytes());
        assert_eq!(detect_kind(dev), Some(DeviceKind::DualSenseEdge));

        let mut raw = [0u8; SIZE];
        raw[0] = 0x01;
        raw[1..5].copy_from_slice(&[10, 240, 200, 30]); // LX, LY, RX, RY
        raw[5] = 180; // L2
        raw[6] = 45;  // R2
        raw[8] = 0x20 | 0x02; // Cross + Right D-pad
        raw[9] = 0x01 | 0x20; // L1 + Options
        raw[10] = 0x03; // PS + Touchpad click
        raw[16..18].copy_from_slice(&1234i16.to_le_bytes()); // Gyro X
        raw[22..24].copy_from_slice(&(-8192i16).to_le_bytes()); // Accel X
        raw[28..32].copy_from_slice(&(0x12340u32).to_le_bytes()); // Timestamp
        // Active touch1 at center (960, 535) on 1920x1070 DualSense pad
        let (tx, ty) = (960u16, 535u16);
        raw[33] = 0x01;
        raw[34] = (tx & 0xFF) as u8;
        raw[35] = ((tx >> 8) & 0x0F) as u8 | (((ty & 0x0F) as u8) << 4);
        raw[36] = (ty >> 4) as u8;
        raw[37] = 0x80; // touch2 inactive

        let ds4 = translate_dualsense(&raw, None);
        assert_eq!(ds4[0], 1);
        assert_eq!(&ds4[1..5], &[10, 240, 200, 30]);
        assert_eq!(ds4[5], 0x22);
        assert_eq!(ds4[6], 0x01 | 0x04 | 0x08 | 0x20); // L1 + L2_btn + R2_btn + Options
        assert_eq!(ds4[7], 0x03);
        assert_eq!((ds4[8], ds4[9]), (180, 45));
        assert_eq!(u16::from_le_bytes([ds4[10], ds4[11]]), 0x1234);
        assert_eq!(i16::from_le_bytes([ds4[13], ds4[14]]), 1205);
        assert_eq!(i16::from_le_bytes([ds4[19], ds4[20]]), -8192);
        assert_eq!(ds4[35] & 0x80, 0);
        let ds4_x = u16::from(ds4[36]) | (u16::from(ds4[37] & 0x0F) << 8);
        let ds4_y = u16::from(ds4[37] >> 4) | (u16::from(ds4[38]) << 4);
        assert_eq!(ds4_x, 960);
        assert_eq!(ds4_y, 460); // 535 / 1070 * 920 == 460
        assert_eq!(ds4[39] & 0x80, 0x80);
    }

    #[test]
    fn dualsense_distinguishes_padding_origin_and_released_contacts() {
        let mut raw = [0u8; SIZE];
        raw[0] = 1;
        raw[10] = 2; // The mechanical click is independent of both fingers.
        for (records, active) in [
            ([0; 8], [false, false]),
            ([0, 0, 0, 0, 0x80, 0, 0, 0], [true, false]),
            ([0x80, 0, 0, 0, 0, 0, 0, 0], [false, true]),
            ([0, 0, 0, 0, 1, 40, 24, 1], [true, true]),
            ([0x80, 0, 0, 0, 1, 40, 24, 1], [false, true]),
            ([0x80, 0, 0, 0, 0x81, 40, 24, 1], [false, false]),
        ] {
            raw[33..41].copy_from_slice(&records);
            let frame = translate_dualsense(&raw, None);
            assert_eq!([frame[35] & 128 == 0, frame[39] & 128 == 0], active);
            assert_eq!(frame[7], 2);
            if active[0] {
                assert_eq!(&frame[35..39], &[0; 4]);
            }
        }
    }

    #[test]
    fn detects_and_translates_switch2_pro_both_reports_and_rumble() {
        let dev = [18u8, 1, 0, 2, 0, 0, 0, 64, 0x7e, 0x05, 0x69, 0x20, 0, 2, 1, 2, 3, 1];
        assert_eq!(detect_kind(dev), Some(DeviceKind::Switch2Pro));

        // 1) ReportIDPro (0x09)
        let mut pro = [0u8; SIZE];
        pro[0] = 0x09;
        pro[3] = 0x02 | 0x20 | 0x40; // A + ZR + Plus
        pro[4] = 0x08 | 0x10;        // Up + L
        pro[5] = 0x01;               // Home
        // Center sticks (0x800, 0x800)
        for base in [6usize, 9] {
            pro[base] = 0x00;
            pro[base + 1] = 0x08;
            pro[base + 2] = 0x80;
        }
        let ds4_pro = translate_switch2_pro(&pro, 64).unwrap();
        assert_eq!(ds4_pro[0], 1);
        assert_eq!(&ds4_pro[1..5], &[128, 128, 128, 128]);
        assert_eq!(ds4_pro[5], 0x40); // Up (0) | Circle (0x40)
        assert_eq!(ds4_pro[6], 0x01 | 0x08 | 0x20); // L1 + R2_btn + Options
        assert_eq!(ds4_pro[7], 0x01); // PS
        assert_eq!((ds4_pro[8], ds4_pro[9]), (0, 255));

        // 2) ReportIDCommon (0x05) with IMU
        let mut common = [0u8; SIZE];
        common[0] = 0x05;
        common[5] = 0x04 | 0x40; // B + R
        common[6] = 0x01 | 0x40; // Minus + C
        common[7] = 0x01 | 0x80; // Down + ZL
        for base in [11usize, 14] {
            common[base] = 0x00;
            common[base + 1] = 0x08;
            common[base + 2] = 0x80;
        }
        common[0x2B..0x2F].copy_from_slice(&1600u32.to_le_bytes());
        common[0x31..0x33].copy_from_slice(&4096i16.to_le_bytes()); // Accel X (1g on ±8g)
        common[0x33..0x35].copy_from_slice(&(-1024i16).to_le_bytes()); // Accel Y
        common[0x35..0x37].copy_from_slice(&2048i16.to_le_bytes()); // Accel Z
        common[0x37..0x39].copy_from_slice(&(-512i16).to_le_bytes()); // Gyro X
        common[0x39..0x3B].copy_from_slice(&240i16.to_le_bytes()); // Gyro Y
        common[0x3B..0x3D].copy_from_slice(&(-160i16).to_le_bytes()); // Gyro Z
        let ds4_common = translate_switch2_pro(&common, 64).unwrap();
        assert_eq!(&ds4_common[1..5], &[128, 128, 128, 128]);
        assert_eq!(ds4_common[5], 0x04 | 0x20); // Down (4) | Cross (0x20)
        assert_eq!(ds4_common[6], 0x02 | 0x04 | 0x10); // R1 + L2_btn + Share
        assert_eq!(ds4_common[7], 0x02); // Touchpad click (C)
        assert_eq!((ds4_common[8], ds4_common[9]), (255, 0));
        assert_eq!(u16::from_le_bytes([ds4_common[10], ds4_common[11]]), 300);
        // DS4 right-handed mapping: [+gx, +gz, -gy] and [+ax*2, +az*2, -ay*2]
        assert_eq!(i16::from_le_bytes([ds4_common[13], ds4_common[14]]), -500);
        assert_eq!(i16::from_le_bytes([ds4_common[15], ds4_common[16]]), -156);
        assert_eq!(i16::from_le_bytes([ds4_common[17], ds4_common[18]]), -234);
        assert_eq!(i16::from_le_bytes([ds4_common[19], ds4_common[20]]), 8192);
        assert_eq!(i16::from_le_bytes([ds4_common[21], ds4_common[22]]), 4096);
        assert_eq!(i16::from_le_bytes([ds4_common[23], ds4_common[24]]), 2048);

        // 3) HD Rumble 2 wire encoding round-trip (matches SDL_hidapi_switch2.c)
        for (seq, strong, weak) in [(3u8, 0u8, 0u8), (7, 255, 127), (15, 64, 192)] {
            let side = encode_ns2_hd_rumble(seq, strong, weak);
            assert_eq!(side[0] >> 4, 5);
            assert_eq!(side[0] & 0x0F, seq & 0x0F);
            let low = (usize::from(side[5]) << 2) | usize::from(side[4] >> 6);
            let high = (usize::from(side[3] & 0x0F) << 6) | usize::from(side[2] >> 2);
            let got_s = (((low * 64 + 32) * 255 + 14500) / 29000).min(255) as u8;
            let got_w = (((high * 64 + 32) * 255 + 14500) / 29000).min(255) as u8;
            assert_eq!((got_s, got_w), (strong, weak));
        }
    }

    #[test]
    fn six_axis_zero_g_and_full_scale_do_not_wrap_or_disappear() {
        let mut b = [0; SIZE];
        b[17..19].copy_from_slice(&i16::MIN.to_le_bytes());
        let input = b;
        assert!(normalize_sony_imu(&mut b, None, false));
        assert_eq!(b, input);
        b[13..25].fill(0xff);
        assert!(!normalize_sony_imu(&mut b, None, false));
        assert_eq!(b[13..25], [0; 12]);

        let mut ns = [0; SIZE];
        ns[0] = 0x30;
        for (i, value) in [i16::MIN, i16::MAX, -299].into_iter().enumerate() {
            ns[21 + i * 12..23 + i * 12].copy_from_slice(&value.to_le_bytes());
        }
        let (frame, samples) = translate_switch_pro_with_subframes(&ns, 0);
        assert_eq!([samples[0][0], samples[1][0]], [i16::MAX, i16::MIN]);
        assert_eq!(i16::from_le_bytes([frame[13], frame[14]]), 112);
        assert_eq!(&frame[19..25], &[0; 6]);
    }

    #[test]
    fn ds4_factory_reference_scales_rates_without_shifting_rest() {
        // DS4 v2 USB 0x02. The former double subtraction turned (0, 0, 0)
        // into (-6, 9, 6), a steady mouse command on a zero-deadzone layout.
        let mut feature = [0; 37];
        feature[0] = 2;
        for (dst, v) in feature[1..35].chunks_exact_mut(2).zip([
            6i16, -9, -6, 8715, -8723, 8812, -8819, 9125, -9125,
            540, 540, 8102, -8102, 8313, -8312, 8140, -8140,
        ]) {
            dst.copy_from_slice(&v.to_le_bytes());
        }
        let cal = SonyImuCalib::parse_usb(&feature, 2).unwrap();
        let mut frame = [0x52; SIZE];
        frame[13..25].fill(0);
        frame[21..23].copy_from_slice(&8313i16.to_le_bytes());
        let mut expected = frame;
        expected[21..23].copy_from_slice(&8192i16.to_le_bytes());
        assert!(normalize_sony_imu(&mut frame, Some(&cal), false));
        assert_eq!(frame, expected);
        for sign in [-1i16, 1] {
            for (i, span) in [17438i16, 17631, 18250].into_iter().enumerate() {
                let start = 13 + i * 2;
                frame[start..start + 2].copy_from_slice(&(sign * span).to_le_bytes());
            }
            cal.apply(&mut frame);
            for v in frame[13..19].chunks_exact(2) {
                assert_eq!(i16::from_le_bytes([v[0], v[1]]), sign * 17280);
            }
        }
        feature[1..3].copy_from_slice(&i16::MIN.to_le_bytes());
        assert!(SonyImuCalib::parse_usb(&feature, 2).is_none());
    }

    #[test]
    fn sony_calibration_and_switch1_three_subframes_align_to_ds4_frame() {
        let mut cal_pkt = [0u8; 41];
        cal_pkt[0] = 0x05;
        let put = |buf: &mut [u8], off: usize, v: i16| buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
        // Gyro bias = +10, speed = ±540 dps, raw span = ±(540*16) around +10 -> scale = 1.0
        for (i, b) in [10i16, -20, 15].into_iter().enumerate() {
            put(&mut cal_pkt, 1 + i * 2, b);
            put(&mut cal_pkt, 7 + i * 4, b + 540 * 16);
            put(&mut cal_pkt, 9 + i * 4, b - 540 * 16);
        }
        put(&mut cal_pkt, 19, 540);
        put(&mut cal_pkt, 21, 540);
        // Accel +1g = 8202, -1g = -8182 -> bias = +10, range = 16384 -> scale = 1.0
        for i in 0..3 {
            put(&mut cal_pkt, 23 + i * 4, 8202);
            put(&mut cal_pkt, 25 + i * 4, -8182);
        }
        let cal = SonyImuCalib::parse_usb(&cal_pkt, 0x05).unwrap();
        let mut ds4 = [0u8; SIZE];
        put(&mut ds4, 13, 170); // (170 - 10) * 1.0 = 160
        put(&mut ds4, 15, -340); // (-340 - -20) * 1.0 = -320
        put(&mut ds4, 21, 8202); // (8202 - 10) * 1.0 = 8192 (1g flat)
        cal.apply(&mut ds4);
        assert_eq!(i16::from_le_bytes([ds4[13], ds4[14]]), 160);
        assert_eq!(i16::from_le_bytes([ds4[15], ds4[16]]), -320);
        assert_eq!(i16::from_le_bytes([ds4[21], ds4[22]]), 8192);

        // The fallback 16.384 scale must not be applied a second time when
        // a real factory calibration is present.
        let mut raw = [0u8; SIZE];
        put(&mut raw, 16, 170);
        put(&mut raw, 18, -340);
        put(&mut raw, 24, 8202);
        let corrected = translate_dualsense(&raw, Some(&cal));
        assert_eq!(&corrected[13..25], &ds4[13..25]);
        for fill in [0, 0xff] {
            raw[16..28].fill(fill);
            assert_eq!(&translate_dualsense(&raw, Some(&cal))[13..25], &[0; 12]);
        }

        // Out-of-bounds bias (>1024) must be rejected cleanly like SDL3
        put(&mut cal_pkt, 1, 2000);
        assert!(SonyImuCalib::parse_usb(&cal_pkt, 0x05).is_none());

        // Switch 1 Pro 0x30: 3 IMU subframes averaged & rotated to DS4 [-gy, +gz, -gx], [-ay*2, +az*2, -ax*2]
        let mut ns1 = [0u8; SIZE];
        ns1[0] = 0x30;
        for base in [6usize, 9] {
            ns1[base] = 0x00;
            ns1[base + 1] = 0x08;
            ns1[base + 2] = 0x80;
        }
        for (idx, gz_val) in [100i16, 200, 300].into_iter().enumerate() {
            let o = 13 + idx * 12;
            put(&mut ns1, o + 4, 4096); // az = +1g flat face-up
            put(&mut ns1, o + 8, -90);  // -(−90) Switch counts -> +101 DS4 counts
            put(&mut ns1, o + 10, gz_val); // mean 200 Switch counts -> 224 DS4 counts
        }
        let (ns1_ds4, subs) = translate_switch_pro_with_subframes(&ns1, 1876);
        assert_eq!(u16::from_le_bytes([ns1_ds4[10], ns1_ds4[11]]), 1876);
        assert_eq!(subs[0][1], 112);
        assert_eq!(subs[1][1], 224);
        assert_eq!(subs[2][1], 336);
        assert_eq!(i16::from_le_bytes([ns1_ds4[13], ns1_ds4[14]]), 101);
        assert_eq!(i16::from_le_bytes([ns1_ds4[15], ns1_ds4[16]]), 224);
        assert_eq!(i16::from_le_bytes([ns1_ds4[21], ns1_ds4[22]]), 8192);
    }
}

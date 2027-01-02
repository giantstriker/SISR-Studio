//! Native Windows HidUsb / Bluetooth HID physical gamepad reader for HidHide-only
//! shielding mode. `SISR Studio.exe` is whitelisted in HidHide so it can open the
//! real controller directly without replacing system drivers with WinUSB, while
//! `steam.exe` and games remain cloaked from the physical HID device.

use super::winusb::feedback::{Feedback, Output, Timing};
use super::usb_transport::{
    PhysicalPacket, ReportWatch, SonyImuCalib, encode_ns2_hd_rumble, has_motion,
    normalize_sony_imu, translate_dualsense,
    translate_switch_pro_with_subframes, translate_switch2_pro,
};
use std::{
    cell::UnsafeCell,
    sync::Arc,
    ffi::c_void,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    ptr::null_mut,
    time::Instant,
};
use windows_sys::Win32::System::IO::OVERLAPPED;

const SIZE: usize = 64;
const MAX_REPORT: usize = 128;
const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const FILE_SHARE_RW: u32 = 0x0000_0001 | 0x0000_0002;
const OPEN_EXISTING: u32 = 3;
const ERROR_IO_PENDING: i32 = 997;
const HIDP_STATUS_SUCCESS: i32 = 0x0011_0000;
const HIDP_INPUT: i32 = 0;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct HidpCaps {
    usage: u16,
    usage_page: u16,
    input_report_byte_length: u16,
    output_report_byte_length: u16,
    feature_report_byte_length: u16,
    reserved: [u16; 17],
    number_link_collection_nodes: u16,
    number_input_button_caps: u16,
    number_input_value_caps: u16,
    number_input_data_indices: u16,
    number_output_button_caps: u16,
    number_output_value_caps: u16,
    number_output_data_indices: u16,
    number_feature_button_caps: u16,
    number_feature_value_caps: u16,
    number_feature_data_indices: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct HidpValueCaps {
    usage_page: u16,
    report_id: u8,
    is_alias: u8,
    bit_field: u16,
    link_collection: u16,
    link_usage: u16,
    link_usage_page: u16,
    is_range: u8,
    is_string_range: u8,
    is_designator_range: u8,
    is_absolute: u8,
    has_null: u8,
    reserved: u8,
    bit_size: u16,
    report_count: u16,
    reserved2: [u16; 5],
    units_exp: u32,
    units: u32,
    logical_min: i32,
    logical_max: i32,
    physical_min: i32,
    physical_max: i32,
    usage_min: u16,
    usage_max: u16,
    string_min: u16,
    string_max: u16,
    designator_min: u16,
    designator_max: u16,
    data_index_min: u16,
    data_index_max: u16,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateFileW(
        name: *const u16,
        access: u32,
        share: u32,
        sec: *mut c_void,
        disp: u32,
        flags: u32,
        template: RawHandle,
    ) -> RawHandle;
    fn CreateEventW(
        sec: *mut c_void,
        manual_reset: i32,
        initial_state: i32,
        name: *const u16,
    ) -> RawHandle;
    fn ResetEvent(event: RawHandle) -> i32;
    fn ReadFile(
        file: RawHandle,
        buf: *mut u8,
        len: u32,
        read: *mut u32,
        ov: *mut OVERLAPPED,
    ) -> i32;
    fn WriteFile(
        file: RawHandle,
        buf: *const u8,
        len: u32,
        written: *mut u32,
        ov: *mut OVERLAPPED,
    ) -> i32;
    fn GetOverlappedResult(
        file: RawHandle,
        ov: *const OVERLAPPED,
        transferred: *mut u32,
        wait: i32,
    ) -> i32;
    fn CancelIoEx(file: RawHandle, ov: *mut OVERLAPPED) -> i32;
    fn WaitForSingleObject(handle: RawHandle, ms: u32) -> u32;
    fn GetLastError() -> u32;
}

#[link(name = "hid")]
unsafe extern "system" {
    fn HidD_GetFeature(file: RawHandle, buf: *mut u8, len: u32) -> u8;
    fn HidD_SetOutputReport(file: RawHandle, buf: *const c_void, len: u32) -> u8;
    fn HidD_GetPreparsedData(file: RawHandle, data: *mut *mut c_void) -> u8;
    fn HidD_FreePreparsedData(data: *mut c_void) -> u8;
    fn HidP_GetCaps(data: *mut c_void, caps: *mut HidpCaps) -> i32;
    fn HidP_GetValueCaps(
        report_type: i32,
        caps: *mut HidpValueCaps,
        len: *mut u16,
        data: *mut c_void,
    ) -> i32;
    fn HidP_GetUsages(
        report_type: i32,
        usage_page: u16,
        link_collection: u16,
        usage_list: *mut u16,
        usage_length: *mut u32,
        data: *mut c_void,
        report: *const u8,
        report_length: u32,
    ) -> i32;
    fn HidP_GetUsageValue(
        report_type: i32,
        usage_page: u16,
        link_collection: u16,
        usage: u16,
        usage_value: *mut u32,
        data: *mut c_void,
        report: *const u8,
        report_length: u32,
    ) -> i32;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NativeKind {
    Ds4,
    DualSense,
    DualSenseEdge,
    SwitchPro,
    Switch2Pro,
    Xbox,
    GenericHid,
}

#[derive(Clone, Copy, Debug)]
struct AxisRange {
    usage_page: u16,
    usage: u16,
    min: i32,
    max: i32,
}

fn bt_crc32(seed: u8, payload: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in std::iter::once(&seed).chain(payload.iter()) {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn is_virtual_relay_id(id: &str) -> bool {
    let up = id.to_ascii_uppercase();
    super::mapped::source_hid_id()
        .as_deref()
        .is_some_and(|src| src.eq_ignore_ascii_case(id))
        || up.contains("GIHSRCDS4")
        || up.contains("C1EA054CD4A1")
        || up.contains("A1D44C05EAC1")
        || up.contains("020BF619A50")
        || up.contains("A5FA9CCF920")
        || up.contains("A5FE9CCF920")
        || up.contains("E5570")
        || up.contains("E55E0")
        || up.contains("VIIPER")
}

fn classify_pad(id: &str) -> (NativeKind, bool) {
    let up = id.to_ascii_uppercase();
    let is_bt = up.contains("BTHENUM") || up.contains("BTHLE") || up.contains("{00001124-");
    let kind = match super::devices::product_id(&up) {
        Some((0x054C, 0x05C4 | 0x09CC)) => NativeKind::Ds4,
        Some((0x054C, 0x0CE6)) => NativeKind::DualSense,
        Some((0x054C, 0x0DF2)) => NativeKind::DualSenseEdge,
        Some((0x057E, 0x2009)) => NativeKind::SwitchPro,
        Some((0x057E, 0x2069)) => NativeKind::Switch2Pro,
        Some((0x045E, _)) => NativeKind::Xbox,
        _ if super::devices::xinput_collection(&up) => NativeKind::Xbox,
        _ => NativeKind::GenericHid,
    };
    (kind, is_bt)
}

// Use the same reader codes as USB transport before WinUSB replaces the HID.
// The XInput collection number is assigned by Windows and can change on restore.
pub(super) fn relay_hint(id: &str) -> Option<u8> {
    Some(match classify_pad(id).0 {
        NativeKind::Ds4 => 1,
        NativeKind::DualSense => 6,
        NativeKind::DualSenseEdge => 7,
        NativeKind::SwitchPro => 2,
        NativeKind::Switch2Pro => 8,
        NativeKind::Xbox => match super::devices::product_id(&id.to_ascii_uppercase()) {
            Some((0x045e, 0x02e3 | 0x0b00)) => 10,
            Some((0x045e, 0x02d1 | 0x02dd | 0x02ea | 0x0b12)) => 4,
            _ => 3,
        },
        NativeKind::GenericHid => return None,
    })
}

struct NativeOutput {
    product: Option<(u16, u16)>,
    handle: OwnedHandle,
    write_event: OwnedHandle,
    out_len: usize,
    kind: NativeKind,
    is_bt: bool,
    writable: bool,
}

pub(super) struct NativeReader {
    output: Arc<NativeOutput>,
    feedback: Feedback,
    watch: ReportWatch,
    read_event: OwnedHandle,
    preparsed: *mut c_void,
    axes: Vec<AxisRange>,
    in_len: usize,
    imu_calib: Option<SonyImuCalib>,
    last_frame: [u8; SIZE],
    last_hw_ts: Option<u32>,
    last_read_at: Option<Instant>,
    ns1_stamp: u16,
    ns1_nudge_count: u8,
    // The OS may still own both buffers across a heartbeat or an I/O cancellation.
    // Keep allocations stable and never create Rust references into a pending read.
    pending_ov: Box<UnsafeCell<OVERLAPPED>>,
    pending_buf: Box<UnsafeCell<[u8; MAX_REPORT]>>,
    read_pending: bool,
}

impl NativeReader {
    pub(super) fn open_any() -> Option<Self> {
        let mut pads = super::checked_pads()?;
        pads.retain(|(id, path)| {
            crate::physical::allows(id) && !is_virtual_relay_id(id) && !super::is_usbip_hid_path(path)
        });
        pads.sort_by_key(|(id, _)| matches!(classify_pad(id).0, NativeKind::GenericHid));
        pads.into_iter()
            .find_map(|(id, path)| Self::open(&id, &path).ok())
    }

    fn open(id: &str, path: &str) -> Result<Self, String> {
        let wide_path = super::wide(path);
        let mut writable = true;
        let raw_handle = unsafe {
            let h = CreateFileW(
                wide_path.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_RW,
                null_mut(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                null_mut(),
            );
            if h as isize != -1 && !h.is_null() {
                h
            } else {
                writable = false;
                CreateFileW(
                    wide_path.as_ptr(),
                    GENERIC_READ,
                    FILE_SHARE_RW,
                    null_mut(),
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED,
                    null_mut(),
                )
            }
        };
        if raw_handle as isize == -1 || raw_handle.is_null() {
            return Err("无法打开实体 HID 手柄接口".into());
        }
        let handle = unsafe { OwnedHandle::from_raw_handle(raw_handle) };
        let ev_r = unsafe { CreateEventW(null_mut(), 1, 0, null_mut()) };
        if ev_r.is_null() {
            return Err("无法创建 HID 读取事件".into());
        }
        let read_event = unsafe { OwnedHandle::from_raw_handle(ev_r) };
        let ev_w = unsafe { CreateEventW(null_mut(), 1, 0, null_mut()) };
        if ev_w.is_null() {
            return Err("无法创建 HID 写入事件".into());
        }
        let write_event = unsafe { OwnedHandle::from_raw_handle(ev_w) };

        let (kind, is_bt) = classify_pad(id);
        let mut preparsed: *mut c_void = null_mut();
        let mut caps = HidpCaps::default();
        let mut axes = Vec::new();
        unsafe {
            if HidD_GetPreparsedData(handle.as_raw_handle(), &mut preparsed) != 0
                && !preparsed.is_null()
            {
                let caps_ok = HidP_GetCaps(preparsed, &mut caps) == HIDP_STATUS_SUCCESS;
                let valid_gamepad_caps = caps_ok
                    && caps.input_report_byte_length > 0
                    && (!matches!(kind, NativeKind::GenericHid | NativeKind::Xbox)
                        || (caps.usage_page == 0x01 && matches!(caps.usage, 0x04 | 0x05)));
                if !valid_gamepad_caps {
                    let _ = HidD_FreePreparsedData(preparsed);
                    return Err("非游戏手柄输入 HID 集合".into());
                }
                if caps.number_input_value_caps > 0 {
                    let mut len = caps.number_input_value_caps;
                    let mut vcaps = vec![std::mem::zeroed::<HidpValueCaps>(); len as usize];
                    if HidP_GetValueCaps(HIDP_INPUT, vcaps.as_mut_ptr(), &mut len, preparsed)
                        == HIDP_STATUS_SUCCESS
                    {
                        for vc in vcaps.into_iter().take(len as usize) {
                            if vc.is_range == 0 {
                                axes.push(AxisRange {
                                    usage_page: vc.usage_page,
                                    usage: vc.usage_min,
                                    min: vc.logical_min,
                                    max: vc.logical_max,
                                });
                            } else {
                                for u in vc.usage_min..=vc.usage_max {
                                    axes.push(AxisRange {
                                        usage_page: vc.usage_page,
                                        usage: u,
                                        min: vc.logical_min,
                                        max: vc.logical_max,
                                    });
                                }
                            }
                        }
                    }
                }
            } else if matches!(kind, NativeKind::GenericHid | NativeKind::Xbox) {
                return Err("无法读取 HID 描述符".into());
            }
        }

        let in_len = usize::from(caps.input_report_byte_length)
            .clamp(10, MAX_REPORT);
        let out_len = usize::from(caps.output_report_byte_length).min(MAX_REPORT);

        let mut neutral = [0u8; SIZE];
        neutral[0] = 1;
        neutral[1..5].fill(128);
        neutral[5] = 8;
        neutral[35] = 0x80;
        neutral[39] = 0x80;

        let mut reader = Self {
            output: Arc::new(NativeOutput {
                product: super::product(&id.to_ascii_uppercase()),
                handle,
                write_event,
                out_len,
                kind,
                is_bt,
                writable,
            }),
            feedback: Feedback::default(),
            watch: ReportWatch::new(Some(id)),
            read_event,
            preparsed,
            axes,
            in_len,
            imu_calib: None,
            last_frame: neutral,
            last_hw_ts: None,
            last_read_at: None,
            ns1_stamp: 0,
            ns1_nudge_count: 0,
            pending_ov: Box::new(UnsafeCell::new(unsafe { std::mem::zeroed() })),
            pending_buf: Box::new(UnsafeCell::new([0u8; MAX_REPORT])),
            read_pending: false,
        };
        reader.init_device();
        // The reader may have only read access. A separate output handle is
        // preferable to reporting a successful read as evidence of writability.
        let output = if !reader.output.writable && kind != NativeKind::Xbox {
            DirectMotors::open(path, None)
        } else { None };
        reader.feedback.bind(output.unwrap_or_else(|| NativeMotors::for_reader(&reader.output, id)));
        Ok(reader)
    }

    pub(super) fn relay_kind(&self) -> u8 { if matches!(self.output.product, Some((0x045e, 0x02e3 | 0x0b00))) { 10 } else { self.kind_code() } }
    pub(super) fn kind_code(&self) -> u8 {
        match self.output.kind {
            NativeKind::Ds4 => 1,
            NativeKind::SwitchPro => 2,
            NativeKind::Xbox => match self.output.product {
                Some((0x045e, 0x028e)) => 3,
                Some((0x045e, _)) => 4,
                _ => 9, // XInput-compatible pad, generation not known.
            },
            NativeKind::GenericHid => 5,
            NativeKind::DualSense => 6,
            NativeKind::DualSenseEdge => 7,
            NativeKind::Switch2Pro => 8,
        }
    }

    fn init_device(&mut self) {
        match self.output.kind {
            NativeKind::Ds4 => {
                // Feature 0x02 both fetches factory IMU calibration and switches
                // Bluetooth DS4 from 10-byte basic 0x01 into 78-byte full 0x11 IMU mode.
                let mut calib = [0u8; 37];
                calib[0] = 0x02;
                let ok = unsafe {
                    HidD_GetFeature(
                        self.output.handle.as_raw_handle(),
                        calib.as_mut_ptr(),
                        calib.len() as u32,
                    ) != 0
                };
                if ok && !self.output.is_bt {
                    self.imu_calib = SonyImuCalib::parse_usb(&calib, 0x02);
                }
            }
            NativeKind::DualSense | NativeKind::DualSenseEdge => {
                // Feature 0x05 fetches factory IMU calibration and switches
                // Bluetooth DualSense into 78-byte full 0x31 IMU mode.
                let mut calib = [0u8; 41];
                calib[0] = 0x05;
                let ok = unsafe {
                    HidD_GetFeature(
                        self.output.handle.as_raw_handle(),
                        calib.as_mut_ptr(),
                        calib.len() as u32,
                    ) != 0
                };
                if ok {
                    self.imu_calib = SonyImuCalib::parse_usb(&calib, 0x05);
                }
            }
            NativeKind::SwitchPro => {
                self.output.send_switch1_init();
            }
            _ => {}
        }
    }

    pub(super) fn read_packet(&mut self) -> Result<PhysicalPacket, String> {
        let packet = self.receive_packet()?;
        self.watch.finish(packet, &self.last_frame)
    }

    fn receive_packet(&mut self) -> Result<Option<PhysicalPacket>, String> {
        let read_size = self.in_len.max(SIZE).min(MAX_REPORT) as u32;
        for _ in 0..8 {
            if !self.read_pending {
                unsafe {
                    let event = self.read_event.as_raw_handle();
                    if ResetEvent(event) == 0 {
                        return Err(format!("HID 读取事件重置失败 (err={})", GetLastError()));
                    }
                    let request = self.pending_ov.get();
                    request.write(std::mem::zeroed());
                    (*request).hEvent = event;
                    let mut got = 0u32;
                    let rc = ReadFile(
                        self.output.handle.as_raw_handle(),
                        self.pending_buf.get().cast(),
                        read_size,
                        &mut got,
                        request,
                    );
                    if rc != 0 {
                        if let Some(pkt) = self.decode_completed(got) {
                            return Ok(Some(pkt));
                        }
                        continue;
                    }
                    let err = GetLastError();
                    if err != ERROR_IO_PENDING as u32 {
                        return Err(format!("实体 HID 手柄已断开 (err={err})"));
                    }
                    self.read_pending = true;
                }
            }

            let wait_rc = unsafe { WaitForSingleObject(self.read_event.as_raw_handle(), 60) };
            match wait_rc {
                0 => {
                    let got = self.finish_read()?;
                    if let Some(pkt) = self.decode_completed(got) {
                        return Ok(Some(pkt));
                    }
                }
                258 => {
                    // Timeout on event-driven controllers (Xbox / Switch 2 Pro / sleeping BT):
                    // keep pending OVERLAPPED armed and emit last steady state so heartbeat continues.
                    return Ok(None);
                }
                _ => return Err("实体 HID 等待句柄异常".into()),
            }
        }
        Ok(None)
    }

    fn finish_read(&mut self) -> Result<u32, String> {
        debug_assert!(self.read_pending);
        let mut got = 0;
        let ok = unsafe {
            GetOverlappedResult(self.output.handle.as_raw_handle(), self.pending_ov.get(), &mut got, 0)
        };
        super::usb_transport::complete_read(&mut self.read_pending, ok)
            .map_err(|e| format!("实体 HID 读取结束 ({e})"))?;
        Ok(got)
    }

    fn decode_completed(&mut self, got: u32) -> Option<PhysicalPacket> {
        debug_assert!(!self.read_pending);
        if got == 0 || got as usize > MAX_REPORT {
            return None;
        }
        // Copy after completion so decoding may mutably borrow the reader, without
        // allocating a Vec for every packet.
        let report = unsafe { *self.pending_buf.get() };
        self.decode_report(&report[..got as usize])
    }

    fn decode_report(&mut self, data: &[u8]) -> Option<PhysicalPacket> {
        if data.is_empty() {
            return None;
        }
        let now = Instant::now();
        let wall_dt = self
            .last_read_at
            .map(|t| now.duration_since(t).as_secs_f32())
            .filter(|&d| (0.0002..=0.050).contains(&d));
        self.last_read_at = Some(now);

        match self.output.kind {
            NativeKind::Ds4 => {
                if data[0] == 0x01 && data.len() >= SIZE {
                    let mut frame = [0u8; SIZE];
                    frame.copy_from_slice(&data[..SIZE]);
                    let has_imu = normalize_sony_imu(&mut frame, self.imu_calib.as_ref(), false);
                    let ts = u16::from_le_bytes([frame[10], frame[11]]) as u32;
                    let dt = self
                        .last_hw_ts
                        .map(|p| ((ts.wrapping_sub(p)) & 0xFFFF) as f32 * (16.0e-6 / 3.0))
                        .filter(|&d| (0.0001..=0.050).contains(&d))
                        .or(wall_dt);
                    self.last_hw_ts = Some(ts);
                    self.last_frame = frame;
                    Some(PhysicalPacket {
                        frame,
                        native_buttons: 0,
                        ns1_subframes: None,
                        dt_sec: dt,
                        has_imu,
                    })
                } else if data[0] == 0x11 && data.len() >= 45 {
                    // Bluetooth DS4 extended report 0x11: bytes [3..65] shift to USB [1..63]
                    let mut frame = [0u8; SIZE];
                    frame[0] = 1;
                    let copy_end = data.len().min(65);
                    let dst_len = copy_end - 3;
                    frame[1..1 + dst_len].copy_from_slice(&data[3..copy_end]);
                    let has_imu = normalize_sony_imu(&mut frame, self.imu_calib.as_ref(), false);
                    let ts = u16::from_le_bytes([frame[10], frame[11]]) as u32;
                    let dt = self
                        .last_hw_ts
                        .map(|p| ((ts.wrapping_sub(p)) & 0xFFFF) as f32 * (16.0e-6 / 3.0))
                        .filter(|&d| (0.0001..=0.050).contains(&d))
                        .or(wall_dt);
                    self.last_hw_ts = Some(ts);
                    self.last_frame = frame;
                    Some(PhysicalPacket {
                        frame,
                        native_buttons: 0,
                        ns1_subframes: None,
                        dt_sec: dt,
                        has_imu,
                    })
                } else if data[0] == 0x01 && data.len() >= 10 {
                    let mut frame = [0u8; SIZE];
                    frame[0] = 1;
                    frame[1..10].copy_from_slice(&data[1..10]);
                    frame[35] = 0x80;
                    frame[39] = 0x80;
                    self.last_frame = frame;
                    Some(PhysicalPacket {
                        frame,
                        native_buttons: 0,
                        ns1_subframes: None,
                        dt_sec: None,
                        has_imu: false,
                    })
                } else {
                    None
                }
            }
            NativeKind::DualSense | NativeKind::DualSenseEdge => {
                if let Some(frame) = basic_dualsense_frame(data, self.output.is_bt) {
                    self.last_frame = frame;
                    self.last_hw_ts = None;
                    return Some(PhysicalPacket {
                        frame,
                        native_buttons: 0,
                        ns1_subframes: None,
                        dt_sec: None,
                        has_imu: false,
                    });
                }
                let raw64 = if data[0] == 0x01 && data.len() >= SIZE {
                    let mut b = [0u8; SIZE];
                    b.copy_from_slice(&data[..SIZE]);
                    Some(b)
                } else if data[0] == 0x31 && data.len() >= 65 {
                    // Bluetooth DualSense extended report 0x31: bytes [2..65] shift to USB [1..64]
                    let mut b = [0u8; SIZE];
                    b[0] = 1;
                    b[1..SIZE].copy_from_slice(&data[2..65]);
                    Some(b)
                } else {
                    None
                };
                if let Some(raw) = raw64 {
                    let ts32 = u32::from_le_bytes([raw[28], raw[29], raw[30], raw[31]]);
                    let dt = self
                        .last_hw_ts
                        .map(|p| ts32.wrapping_sub(p) as f32 * (1.0e-6 / 3.0))
                        .filter(|&d| (0.0001..=0.050).contains(&d))
                        .or(wall_dt);
                    self.last_hw_ts = Some(ts32);
                    let frame = translate_dualsense(&raw, self.imu_calib.as_ref());
                    self.last_frame = frame;
                    Some(PhysicalPacket {
                        frame,
                        native_buttons: super::preview::extra_buttons(self.kind_code(), data),
                        ns1_subframes: None,
                        dt_sec: dt,
                        has_imu: has_motion(&raw[16..28]),
                    })
                } else {
                    None
                }
            }
            NativeKind::SwitchPro => {
                if data[0] == 0x30 && data.len() >= 49 {
                    let mut raw = [0u8; SIZE];
                    let n = data.len().min(SIZE);
                    raw[..n].copy_from_slice(&data[..n]);
                    self.ns1_stamp = self.ns1_stamp.wrapping_add(2812);
                    let (frame, subframes) =
                        translate_switch_pro_with_subframes(&raw, self.ns1_stamp);
                    self.last_frame = frame;
                    Some(PhysicalPacket {
                        frame,
                        native_buttons: super::preview::extra_buttons(self.kind_code(), data),
                        ns1_subframes: Some(subframes),
                        dt_sec: Some(wall_dt.unwrap_or(0.015).clamp(0.003, 0.035)),
                        has_imu: has_motion(&raw[13..49]),
                    })
                } else if data[0] == 0x3F && data.len() >= 12 {
                    if self.ns1_nudge_count < 6 {
                        self.ns1_nudge_count += 1;
                        self.feedback.nudge(|| NativeMotors::hid(&self.output));
                    }
                    let frame = decode_switch1_simple_0x3f(data);
                    self.last_frame = frame;
                    Some(PhysicalPacket {
                        frame,
                        native_buttons: super::preview::extra_buttons(self.kind_code(), data),
                        ns1_subframes: None,
                        dt_sec: None,
                        has_imu: false,
                    })
                } else {
                    None
                }
            }
            NativeKind::Switch2Pro => {
                let mut raw = [0u8; SIZE];
                let n = data.len().min(SIZE);
                raw[..n].copy_from_slice(&data[..n]);
                let frame = translate_switch2_pro(&raw, data.len() as u32)?;
                let has_imu = data[0] == 0x05 && data.len() >= 0x3D && has_motion(&data[0x31..0x3d]);
                let dt_sec = if has_imu {
                    let ts_us = u32::from_le_bytes([
                        data[0x2B],
                        data[0x2C],
                        data[0x2D],
                        data[0x2E],
                    ]);
                    let dt = self
                        .last_hw_ts
                        .map(|p| ts_us.wrapping_sub(p) as f32 * 1e-6)
                        .filter(|&d| (0.0001..=0.050).contains(&d))
                        .or(wall_dt);
                    self.last_hw_ts = Some(ts_us);
                    dt
                } else {
                    None
                };
                self.last_frame = frame;
                Some(PhysicalPacket {
                    frame,
                    native_buttons: super::preview::extra_buttons(self.kind_code(), data),
                    ns1_subframes: None,
                    dt_sec,
                    has_imu,
                })
            }
            NativeKind::Xbox | NativeKind::GenericHid => {
                let frame = self.decode_hidp_gamepad(data)?;
                self.last_frame = frame;
                Some(PhysicalPacket {
                    frame,
                    native_buttons: 0,
                    ns1_subframes: None,
                    dt_sec: None,
                    has_imu: false,
                })
            }
        }
    }

    fn decode_hidp_gamepad(&self, report: &[u8]) -> Option<[u8; SIZE]> {
        if self.preparsed.is_null() {
            return None;
        }
        let mut out = [0u8; SIZE];
        out[0] = 1;
        out[1..5].fill(128);
        out[5] = 8;
        out[35] = 0x80;
        out[39] = 0x80;

        let mut usages = [0u16; 32];
        let mut usage_len = usages.len() as u32;
        let btn_ok = unsafe {
            HidP_GetUsages(
                HIDP_INPUT,
                0x09,
                0,
                usages.as_mut_ptr(),
                &mut usage_len,
                self.preparsed,
                report.as_ptr(),
                report.len() as u32,
            ) == HIDP_STATUS_SUCCESS
        };

        let mut face = 0u8;
        let mut sh = 0u8;
        let mut sys = 0u8;
        if btn_ok {
            for &u in usages.iter().take(usage_len as usize) {
                match u {
                    1 => face |= 0x20, // A -> Cross
                    2 => face |= 0x40, // B -> Circle
                    3 => face |= 0x10, // X -> Square
                    4 => face |= 0x80, // Y -> Triangle
                    5 => sh |= 0x01,   // LB -> L1
                    6 => sh |= 0x02,   // RB -> R1
                    7 => sh |= 0x10,   // Back/View -> Share
                    8 => sh |= 0x20,   // Start/Menu -> Options
                    9 => sh |= 0x40,   // LS -> L3
                    10 => sh |= 0x80,  // RS -> R3
                    11 => sys |= 0x01, // Guide -> PS
                    12 => sys |= 0x02, // Share/Capture -> Touchpad click
                    _ => {}
                }
            }
        }

        let read_axis = |page: u16, usage: u16| -> Option<(u32, i32, i32)> {
            let ax = self
                .axes
                .iter()
                .find(|a| a.usage_page == page && a.usage == usage)?;
            let mut val = 0u32;
            let rc = unsafe {
                HidP_GetUsageValue(
                    HIDP_INPUT,
                    page,
                    0,
                    usage,
                    &mut val,
                    self.preparsed,
                    report.as_ptr(),
                    report.len() as u32,
                )
            };
            (rc == HIDP_STATUS_SUCCESS).then_some((val, ax.min, ax.max))
        };

        let norm_u8 = |(raw, lo, hi): (u32, i32, i32)| -> u8 {
            if hi <= lo {
                return 128;
            }
            let signed = if lo < 0 {
                // Sign-extend if needed, though standard Windows XInput HID uses 0..65535
                (raw as i32).clamp(lo, hi)
            } else {
                (raw as i64).clamp(i64::from(lo), i64::from(hi)) as i32
            };
            let span = (i64::from(hi) - i64::from(lo)).max(1);
            (((i64::from(signed) - i64::from(lo)) * 255) / span).clamp(0, 255) as u8
        };

        let left = [read_axis(0x01, 0x30), read_axis(0x01, 0x31)];
        let right = [read_axis(0x01, 0x33), read_axis(0x01, 0x34)];
        let has_rx_ry = right.iter().all(Option::is_some);
        let [rx, ry] = if has_rx_ry { right } else {
            [read_axis(0x01, 0x32), read_axis(0x01, 0x35)]
        };
        let mut axes = [0i16; 4];
        for (i, value) in [left[0], left[1], rx, ry].into_iter().enumerate() {
            if let Some(v) = value {
                axes[i] = super::relay_wire::hid_axis(v, i % 2 == 1);
                out[1 + i] = norm_u8(v);
            }
        }
        super::relay_wire::xbox(&mut out, axes);
        if has_rx_ry {
            // Triggers: check UsagePage 0x02 (Brake=0xC5, Accel=0xC4), or Z (0x32) + Rz (0x35), or combined Z
            if let (Some(lt), Some(rt)) = (read_axis(0x02, 0xC5), read_axis(0x02, 0xC4)) {
                out[8] = norm_u8(lt);
                out[9] = norm_u8(rt);
            } else if let (Some(z), Some(rz)) = (read_axis(0x01, 0x32), read_axis(0x01, 0x35)) {
                out[8] = norm_u8(z);
                out[9] = norm_u8(rz);
            } else if let Some(z) = read_axis(0x01, 0x32) {
                // Combined XInput Z axis: > center = LT, < center = RT
                let z8 = i32::from(norm_u8(z));
                if z8 > 130 {
                    out[8] = ((z8 - 128) * 2).clamp(0, 255) as u8;
                } else if z8 < 126 {
                    out[9] = ((128 - z8) * 2).clamp(0, 255) as u8;
                }
            }
        }
        if out[8] >= 30 {
            sh |= 0x04;
        }
        if out[9] >= 30 {
            sh |= 0x08;
        }

        let mut hat = 8u8;
        if let Some((raw_hat, lo, hi)) = read_axis(0x01, 0x39) {
            let v = raw_hat as i32;
            if v >= lo && v <= hi {
                let idx = (v - lo) as u8;
                if idx <= 7 {
                    hat = idx;
                }
            }
        }
        out[5] = hat | face;
        out[6] = sh;
        out[7] = sys;
        Some(out)
    }
}

impl NativeOutput {
    fn send_switch1_init(&self) {
        if !self.is_bt {
            self.write_report(&[0x80, 0x02]);
            self.write_report(&[0x80, 0x04]);
        }
        let mut imu = [0u8; 12];
        imu[0] = 0x01;
        imu[1] = 0x01;
        imu[10] = 0x40;
        imu[11] = 0x01;
        self.write_report(&imu);

        let mut mode = [0u8; 12];
        mode[0] = 0x01;
        mode[1] = 0x02;
        mode[10] = 0x03;
        mode[11] = 0x30;
        self.write_report(&mode);

        let mut vib = [0u8; 12];
        vib[0] = 0x01;
        vib[1] = 0x03;
        vib[10] = 0x48;
        vib[11] = 0x01;
        self.write_report(&vib);
    }

    fn write_report(&self, payload: &[u8]) -> bool {
        if payload.is_empty() {
            return false;
        }
        let target_len = if self.out_len >= payload.len() {
            self.out_len
        } else {
            payload.len()
        };
        let mut buf = [0u8; MAX_REPORT];
        let copy_len = payload.len().min(MAX_REPORT);
        buf[..copy_len].copy_from_slice(&payload[..copy_len]);
        let send_len = target_len.min(MAX_REPORT);

        if self.writable && unsafe { ResetEvent(self.write_event.as_raw_handle()) } != 0 {
            unsafe {
                let mut ov: OVERLAPPED = std::mem::zeroed();
                ov.hEvent = self.write_event.as_raw_handle();
                let mut written = 0u32;
                let rc = WriteFile(
                    self.handle.as_raw_handle(),
                    buf.as_ptr(),
                    send_len as u32,
                    &mut written,
                    &mut ov,
                );
                if rc != 0 {
                    return written as usize == send_len;
                }
                if GetLastError() == ERROR_IO_PENDING as u32 {
                    let signalled = WaitForSingleObject(self.write_event.as_raw_handle(), 80) == 0;
                    if !signalled {
                        let _ = CancelIoEx(self.handle.as_raw_handle(), &mut ov);
                    }
                    // Cancellation can lose the race to successful completion.
                    // Drain before freeing the stack buffers or trying a fallback.
                    if GetOverlappedResult(self.handle.as_raw_handle(), &ov, &mut written, 1) != 0 {
                        return written as usize == send_len;
                    }
                    if signalled {
                        return false;
                    }
                }
            }
        }
        unsafe {
            HidD_SetOutputReport(
                self.handle.as_raw_handle(),
                buf.as_ptr().cast(),
                send_len as u32,
            ) != 0
        }
    }
}

impl Output for Arc<NativeOutput> {
    fn nudge(&mut self) {
        self.send_switch1_init();
    }

    fn rumble(&mut self, large: u8, small: u8) -> bool {
        match self.kind {
            NativeKind::Ds4 => {
                if self.is_bt {
                    let mut rpt = [0u8; 78];
                    rpt[0] = 0x11;
                    rpt[1] = 0xC0;
                    rpt[3] = 0x01; // rumble only
                    rpt[6] = small;
                    rpt[7] = large;
                    let crc = bt_crc32(0xA2, &rpt[..74]);
                    rpt[74..78].copy_from_slice(&crc.to_le_bytes());
                    self.write_report(&rpt)
                } else {
                    let mut rpt = [0u8; 32];
                    rpt[0] = 0x05;
                    rpt[1] = 0x01;
                    rpt[4] = small;
                    rpt[5] = large;
                    self.write_report(&rpt)
                }
            }
            NativeKind::DualSense | NativeKind::DualSenseEdge => {
                if self.is_bt {
                    let mut rpt = [0u8; 78];
                    rpt[0] = 0x31;
                    rpt[1] = 0x02;
                    rpt[2] = 0x03;
                    rpt[4] = small;
                    rpt[5] = large;
                    rpt[40] = 0x04;
                    let crc = bt_crc32(0xA2, &rpt[..74]);
                    rpt[74..78].copy_from_slice(&crc.to_le_bytes());
                    self.write_report(&rpt)
                } else {
                    let mut rpt = [0u8; 48];
                    rpt[0] = 0x02;
                    rpt[1] = 0x03;
                    rpt[3] = small;
                    rpt[4] = large;
                    rpt[39] = 0x04;
                    self.write_report(&rpt)
                }
            }
            NativeKind::SwitchPro => {
                static NS_SEQ: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
                let mut rpt = [0u8; 10];
                rpt[0] = 0x10;
                rpt[1] = NS_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed) & 0x0F;
                super::motors::switch_bands(&mut rpt[2..10],large,small);
                self.write_report(&rpt)
            }
            NativeKind::Switch2Pro => {
                static NS2_SEQ: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
                let seq = NS2_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let side = encode_ns2_hd_rumble(seq, large, small);
                let mut rpt = [0u8; SIZE];
                rpt[0] = 0x02;
                rpt[1..7].copy_from_slice(&side);
                rpt[17..23].copy_from_slice(&side);
                self.write_report(&rpt)
            }
            NativeKind::Xbox => self.product.is_some_and(|id| super::motors::xbox(id, large, small)),
            NativeKind::GenericHid => false,
        }
    }
}

impl Drop for NativeReader {
    fn drop(&mut self) {
        self.feedback.close();
        unsafe {
            if self.read_pending {
                let _ = CancelIoEx(self.output.handle.as_raw_handle(), self.pending_ov.get());
                let mut got = 0u32;
                let _ = GetOverlappedResult(
                    self.output.handle.as_raw_handle(),
                    self.pending_ov.get(),
                    &mut got,
                    1,
                );
                self.read_pending = false;
            }
            if !self.preparsed.is_null() {
                let _ = HidD_FreePreparsedData(self.preparsed);
                self.preparsed = null_mut();
            }
        }
    }
}

// Before enhanced mode, Windows can pad the ten-byte Bluetooth 0x01
// report to 78 bytes. Its buttons precede the triggers (SDL_hidapi_ps5.c).
fn basic_dualsense_frame(data: &[u8], bluetooth: bool) -> Option<[u8; SIZE]> {
    let basic = (10..SIZE).contains(&data.len()) || (bluetooth && data.len() == 78);
    if !basic || data[0] != 0x01 {
        return None;
    }
    let mut frame = [0u8; SIZE];
    frame[..10].copy_from_slice(&data[..10]);
    frame[7] &= 0x03;
    frame[35] = 0x80;
    frame[39] = 0x80;
    Some(frame)
}

fn decode_switch1_simple_0x3f(data: &[u8]) -> [u8; SIZE] {
    let mut out = [0u8; SIZE];
    out[0] = 1;
    out[35] = 0x80;
    out[39] = 0x80;
    let b1 = data[1]; // B=0x01, A=0x02, Y=0x04, X=0x08, L=0x10, R=0x20, ZL=0x40, ZR=0x80
    let b2 = data[2]; // Minus=0x01, Plus=0x02, LStick=0x04, RStick=0x08, Home=0x10, Capture=0x20
    let hat = if data[3] <= 7 { data[3] } else { 8 };
    let mut face = hat;
    if b1 & 0x04 != 0 {
        face |= 0x10;
    }
    if b1 & 0x01 != 0 {
        face |= 0x20;
    }
    if b1 & 0x02 != 0 {
        face |= 0x40;
    }
    if b1 & 0x08 != 0 {
        face |= 0x80;
    }
    out[5] = face;

    let mut sh = 0u8;
    if b1 & 0x10 != 0 {
        sh |= 0x01;
    }
    if b1 & 0x20 != 0 {
        sh |= 0x02;
    }
    if b1 & 0x40 != 0 {
        sh |= 0x04;
        out[8] = 255;
    }
    if b1 & 0x80 != 0 {
        sh |= 0x08;
        out[9] = 255;
    }
    if b2 & 0x01 != 0 {
        sh |= 0x10;
    }
    if b2 & 0x02 != 0 {
        sh |= 0x20;
    }
    if b2 & 0x04 != 0 {
        sh |= 0x40;
    }
    if b2 & 0x08 != 0 {
        sh |= 0x80;
    }
    out[6] = sh;

    let mut sys = 0u8;
    if b2 & 0x10 != 0 {
        sys |= 0x01;
    }
    if b2 & 0x20 != 0 {
        sys |= 0x02;
    }
    out[7] = sys;

    let u16_to_u8 = |lo: u8, hi: u8, inv: bool| -> u8 {
        let v = (u16::from(lo) | (u16::from(hi) << 8)) >> 8;
        if inv {
            255u8.saturating_sub(v as u8)
        } else {
            v as u8
        }
    };
    out[1] = u16_to_u8(data[4], data[5], false);
    out[2] = u16_to_u8(data[6], data[7], false);
    out[3] = u16_to_u8(data[8], data[9], false);
    out[4] = u16_to_u8(data[10], data[11], false);
    let axes = std::array::from_fn(|i| {
        let v = i32::from(u16::from_le_bytes([data[4 + 2*i], data[5 + 2*i]]) >> 4);
        if i % 2 == 0 { v } else { 4095-v }
    });
    super::relay_wire::sticks(&mut out, axes);
    out
}

#[cfg(test)]
mod io_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padded_bluetooth_dualsense_keeps_basic_buttons_and_triggers() {
        let mut data = [0xf4; MAX_REPORT];
        data[..10].copy_from_slice(&[1, 128, 128, 128, 128, 0x28, 0x11, 0xff, 0, 217]);
        let frame = basic_dualsense_frame(&data[..10], true).unwrap();
        assert_eq!(basic_dualsense_frame(&data[..78], true), Some(frame));
        assert_eq!(&frame[5..10], &[0x28, 0x11, 3, 0, 217]);
        assert_eq!(&frame[13..25], &[0; 12]);
        assert_eq!((frame[35], frame[39]), (0x80, 0x80));
        for n in 0..10 {
            assert!(basic_dualsense_frame(&data[..n], true).is_none());
        }
        for n in [SIZE, 78, MAX_REPORT] {
            assert!(basic_dualsense_frame(&data[..n], false).is_none());
        }
        data[0] = 0x31;
        assert!(basic_dualsense_frame(&data[..78], true).is_none());
    }

    #[test]
    fn bt_crc32_and_pad_classification_are_accurate() {
        assert_eq!(
            classify_pad(r"HID\VID_054C&PID_09CC\6&1234"),
            (NativeKind::Ds4, false)
        );
        assert_eq!(
            classify_pad(r"HID\{00001124-0000-1000-8000-00805F9B34FB}_VID&0002054C_PID&0CE6\8&ABCD"),
            (NativeKind::DualSense, true)
        );
        assert_eq!(
            classify_pad(r"HID\VID_057E&PID_2009\7&5566"),
            (NativeKind::SwitchPro, false)
        );
        assert_eq!(
            classify_pad(r"HID\VID_045E&PID_02FF&IG_00\7&9988"),
            (NativeKind::Xbox, false)
        );
        assert!(is_virtual_relay_id(r"HID\VID_054C&PID_09CC\1111C1EA054CD4A1"));
        assert!(!is_virtual_relay_id(r"HID\VID_054C&PID_09CC\6&REALPAD"));
        let crc = bt_crc32(0xA2, &[0x11, 0xC0, 0x00, 0x01]);
        assert_ne!(crc, 0);
    }
}

pub(super) fn output_size(f:&std::fs::File)->Option<usize>{
    unsafe {
        let mut p=null_mut();
        if HidD_GetPreparsedData(f.as_raw_handle(),&mut p)==0 || p.is_null(){return None;}
        let mut caps=HidpCaps::default();
        let ok=HidP_GetCaps(p,&mut caps)==HIDP_STATUS_SUCCESS;
        HidD_FreePreparsedData(p);
        (ok && caps.output_report_byte_length>0).then_some(caps.output_report_byte_length as usize)
    }
}

pub(super) fn control_output(f:&std::fs::File,report:&[u8])->bool {
    unsafe { HidD_SetOutputReport(f.as_raw_handle(),report.as_ptr().cast(),report.len() as u32)!=0 }
}


// A wired Xbox has an input HID collection but its motors use XInput.
// Never require a writable HID report descriptor for that family.
#[derive(Clone)]
enum NativeMotors {
    Xbox(super::xbox_motors::Xbox),
    Hid { device: Arc<NativeOutput>, enabled: bool, sequence: u8 },
    #[cfg(test)]
    Probe(std::sync::mpsc::Sender<(u8, u8)>),
}

fn switch_enable(seq: u8) -> [u8; 12] {
    let mut report = [0u8; 12];
    report[0] = 1;
    report[1] = seq & 15;
    super::motors::switch_bands(&mut report[2..10], 0, 0);
    report[10..].copy_from_slice(&[0x48, 1]);
    report
}

fn switch_pulse(enabled: &mut bool, seq: &mut u8, large: u8, small: u8,
                mut write: impl FnMut(&[u8]) -> bool) -> bool {
    if !*enabled && (large, small) != (0, 0) {
        // Enable vibration only. Leave the input mode, IMU and LEDs to Steam.
        if !write(&switch_enable(*seq)) { return false; }
        *enabled = true;
        *seq = (*seq + 1) & 15;
    }
    let mut report = [0u8; 10];
    report[0] = 0x10;
    report[1] = *seq;
    *seq = (*seq + 1) & 15;
    super::motors::switch_bands(&mut report[2..], large, small);
    let ok = write(&report);
    if !ok || (large, small) == (0, 0) { *enabled = false; }
    ok
}

impl NativeMotors {
    fn for_reader(device: &Arc<NativeOutput>, id: &str) -> Self {
        if device.kind == NativeKind::Xbox && let Some(xbox) = super::xbox_motors::Xbox::new(id) {
            return Self::Xbox(xbox);
        }
        Self::hid(device)
    }
    fn hid(device: &Arc<NativeOutput>) -> Self {
        Self::Hid { device: device.clone(), enabled: false, sequence: 0 }
    }
}

impl Output for NativeMotors {
    fn timing(&self) -> Timing {
        match self {
            Self::Hid { device, .. } if device.kind == NativeKind::SwitchPro => Timing::Switch,
            Self::Hid { device, .. } if device.kind == NativeKind::Switch2Pro => Timing::Switch2,
            _ => Timing::Latched,
        }
    }

    fn prepare(&mut self) {
        if let Self::Xbox(xbox) = self { xbox.prepare(); }
    }

    fn nudge(&mut self) {
        if let Self::Hid { device, enabled, .. } = self
            && device.kind == NativeKind::SwitchPro {
            device.send_switch1_init();
            *enabled = false;
        }
    }

    fn rumble(&mut self, large: u8, small: u8) -> bool {
        match self {
            #[cfg(test)]
            Self::Probe(tx) => tx.send((large, small)).is_ok(),
            Self::Xbox(xbox) => xbox.send(large, small),
            Self::Hid { device, enabled, sequence } if device.kind == NativeKind::SwitchPro =>
                switch_pulse(enabled, sequence, large, small, |data| device.write_report(data)),
            Self::Hid { device, .. } => device.rumble(large, small),
        }
    }
}

// Output only. Do not start a second input reader or change the input report
// mode on a controller shared with Steam.
#[derive(Default)]
pub(crate) struct DirectMotors {
    path: Option<String>,
    arrival: Option<u64>,
    epoch: u64,
    writer: Feedback,
    output: Option<NativeMotors>,
    last: Option<u64>,
    failed: bool,
}

// A fast unplug/replug can reuse the same interface path between scans.
// This cached PnP property is optional and is never queried on a frame tick.
fn last_arrival(id: &str) -> Option<u64> {
    use windows_sys::{Win32::Foundation::DEVPROPKEY, core::GUID};
    const LAST_ARRIVAL: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID::from_u128(0x83da6326_97a6_4088_9453_a1923f573b29),
        pid: 102,
    };
    const DEVPROP_TYPE_FILETIME: u32 = 16;
    #[link(name = "cfgmgr32")]
    unsafe extern "system" {
        fn CM_Get_DevNode_PropertyW(
            node: u32, key: *const DEVPROPKEY, kind: *mut u32,
            buffer: *mut u8, size: *mut u32, flags: u32,
        ) -> u32;
    }
    let mut node = 0;
    let mut kind = 0;
    let mut stamp = 0u64;
    let mut size = size_of_val(&stamp) as u32;
    let ok = unsafe {
        super::CM_Locate_DevNodeW(&mut node, super::wide(id).as_ptr(), 0) == 0
            && CM_Get_DevNode_PropertyW(
                node, &LAST_ARRIVAL, &mut kind, (&raw mut stamp).cast(), &mut size, 0,
            ) == 0
    };
    (ok && kind == DEVPROP_TYPE_FILETIME && size == 8 && stamp != 0).then_some(stamp)
}

fn direct_kind(id: &str, parents: &[String]) -> Option<(NativeKind, bool)> {
    if !super::physical(parents) || is_virtual_relay_id(id) {
        return None;
    }
    let (kind, bt) = classify_pad(id);
    if kind == NativeKind::GenericHid {
        return None;
    }
    if kind == NativeKind::Xbox && (bt || parents.iter().any(|p| p.starts_with("BTH"))) {
        return None; // Keep the existing SDL route for Bluetooth.
    }
    Some((kind, bt || parents.iter().any(|p| p.starts_with("BTH"))))
}

impl DirectMotors {
    pub(crate) fn scan(&mut self, inventory: &[(String, String)]) {
        let candidate = match inventory {
            [(id, path)] if !super::mapped::motor_route()
                && super::interface_id(path).is_some_and(|p| p.eq_ignore_ascii_case(id))
                && super::inspect(id).and_then(|parents| direct_kind(id, &parents)).is_some() =>
                Some((path.as_str(), last_arrival(id))),
            _ => None,
        };
        self.select(candidate);
    }

    fn select(&mut self, candidate: Option<(&str, Option<u64>)>) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT_EPOCH: AtomicU64 = AtomicU64::new(1);
        let Some((path, arrival)) = candidate else {
            *self = Self::default();
            return;
        };
        let same_path = self.path.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(path));
        let replugged = self.arrival.zip(arrival).is_some_and(|(a, b)| a != b);
        if !same_path || replugged {
            // Dropping the old writer drains it before any new command can be posted.
            *self = Self {
                path: Some(path.to_owned()),
                arrival,
                epoch: NEXT_EPOCH.fetch_add(1, Ordering::Relaxed),
                ..Default::default()
            };
        } else {
            self.arrival = arrival.or(self.arrival);
            if self.failed || self.rejected() {
                self.reset_writer();
                self.failed = false;
            }
        }
    }

    // A failed write changes the transport used to retry, not the physical
    // attachment. In particular, keep an in-flight probe and its receipts.
    pub(crate) fn session(&self) -> Option<u64> {
        self.path.as_ref().map(|_| self.epoch)
    }

    pub(crate) fn available(&self) -> bool {
        self.path.is_some() && !self.failed
    }

    fn rejected(&self) -> bool {
        self.last.is_some_and(|seq| super::mapped::written(seq) == Some(false))
    }

    fn reset_writer(&mut self) {
        self.writer.close();
        self.output = None;
        self.last = None;
    }

    fn open(path: &str, arrival: Option<u64>) -> Option<NativeMotors> {
        use std::os::windows::fs::OpenOptionsExt;
        let id = super::interface_id(path)?;
        let (kind, is_bt) = direct_kind(&id, &super::inspect(&id)?)?;
        if let Some(expected) = arrival
            && last_arrival(&id).is_some_and(|stamp| stamp != expected)
        {
            return None;
        }
        if kind == NativeKind::Xbox {
            return Some(NativeMotors::Xbox(super::xbox_motors::Xbox::new(&id)?));
        }
        let file = std::fs::OpenOptions::new().write(true).share_mode(FILE_SHARE_RW)
            .custom_flags(FILE_FLAG_OVERLAPPED).open(path).ok()?;
        let out_len = output_size(&file)?;
        if out_len > MAX_REPORT { return None; }
        let event = unsafe { CreateEventW(null_mut(), 1, 0, null_mut()) };
        if event.is_null() { return None; }
        Some(NativeMotors::Hid { device: Arc::new(NativeOutput {
            product: super::product(&id), handle: file.into(),
            write_event: unsafe { OwnedHandle::from_raw_handle(event) },
            out_len, kind, is_bt, writable: true,
        }), enabled: false, sequence: 0 })
    }

    pub(crate) fn send(&mut self, left: u8, right: u8) -> Option<u64> {
        if self.rejected() {
            self.reset_writer();
            self.failed = true;
        }
        if self.failed { return None; }
        if self.output.is_none() {
            if (left, right) == (0, 0) { return None; }
            self.output = Self::open(self.path.as_deref()?, self.arrival);
            self.failed = self.output.is_none();
        }
        let output = self.output.as_ref()?;
        let seq = super::mapped::direct_sequence();
        self.writer.post(|| output.clone(), Some((seq, left, right, Instant::now())));
        self.last = Some(seq);
        Some(seq)
    }

    pub(crate) fn stop_test(&mut self, pulse: u64) -> Option<u64> {
        if self.last != Some(pulse) { return None; }
        self.send(0, 0)
    }
}

#[test]
fn direct_session_survives_rescans_and_output_retries_but_not_replugs() {
    let mut motors = DirectMotors::default();
    assert_eq!(motors.session(), None);
    motors.select(Some(("path-a", Some(50))));
    let first = motors.session().unwrap();
    assert_ne!(first, 0);
    motors.select(Some(("PATH-A", None)));
    assert_eq!(motors.session(), Some(first));
    motors.failed = true;
    assert!(!motors.available());
    assert_eq!(motors.session(), Some(first));
    motors.select(Some(("path-a", Some(50))));
    assert!(motors.available());
    assert_eq!(motors.session(), Some(first));
    motors.select(Some(("path-a", Some(51))));
    let replugged = motors.session().unwrap();
    assert_ne!(first, replugged);
    motors.select(None);
    assert_eq!(motors.session(), None);
    motors.select(Some(("path-a", None)));
    let after_gap = motors.session().unwrap();
    assert_ne!(after_gap, replugged);
    motors.select(Some(("path-a", Some(52))));
    assert_eq!(motors.session(), Some(after_gap));
    motors.select(Some(("path-b", Some(52))));
    assert_ne!(motors.session(), Some(after_gap));
}

#[test]
fn direct_stop_is_bound_to_the_last_pulse_and_its_attachment() {
    use std::time::Duration;
    let mut motors = DirectMotors::default();
    let (tx, rx) = std::sync::mpsc::channel();
    let receive = || rx.recv_timeout(Duration::from_secs(2)).unwrap();
    motors.select(Some(("path-a", Some(1))));
    motors.output = Some(NativeMotors::Probe(tx));
    let first = motors.send(130, 0).unwrap();
    assert_eq!(receive(), (130, 0));
    let latest = motors.send(0, 102).unwrap();
    assert_eq!(receive(), (0, 102));
    assert_eq!(motors.stop_test(first), None);
    assert_eq!(motors.last, Some(latest));
    motors.select(Some(("PATH-A", Some(1))));
    let stop = motors.stop_test(latest).unwrap();
    assert_ne!(latest, stop);
    assert_eq!(receive(), (0, 0));
    assert_eq!(motors.stop_test(latest), None);
    let pulse = motors.send(130, 102).unwrap();
    assert_eq!(receive(), (130, 102));
    motors.select(Some(("path-a", Some(2))));
    assert_eq!(motors.last, None);
    assert!(motors.output.is_none());
    assert_eq!(motors.stop_test(pulse), None);
    assert_eq!(receive(), (0, 0)); // Old writer's final stop, before release.
    assert!(rx.try_recv().is_err());
}

#[test]
fn direct_motor_routes_reject_virtual_twins_and_keep_transport() {
    let usb = [r"USB\VID_054C&PID_09CC".into(), r"PCI\HOST".into()];
    let bus = [r"USB\VID_054C&PID_09CC".into(), r"ROOT\USB\0000".into()];
    let bt = [r"BTHENUM\PAD".into(), r"PCI\HOST".into()];
    for (product, kind) in [("054C&PID_09CC",NativeKind::Ds4),("054C&PID_0CE6",NativeKind::DualSense),
        ("054C&PID_0DF2",NativeKind::DualSenseEdge),("057E&PID_2009",NativeKind::SwitchPro),
        ("057E&PID_2069",NativeKind::Switch2Pro)] {
        let id = format!(r"HID\VID_{product}\REAL");
        assert_eq!(direct_kind(&id, &usb),Some((kind,false)));
        assert_eq!(direct_kind(&id, &bt),Some((kind,true)));
        assert_eq!(direct_kind(&id, &bus),None);
    }
    for id in [r"HID\VID_045E&PID_028E\REAL", r"HID\VID_045E&PID_0B12&IG_00\REAL",
               r"HID\VID_1234&PID_0123&IG_00\REAL",
               r"HID\VID_4131&PID_3519&IG_01\9&19E0622D&0&0000",
               r"HID\VID_4131&PID_3519&IG_04\REAL"] {
        assert_eq!(direct_kind(id, &usb),Some((NativeKind::Xbox,false)));
        assert_eq!(direct_kind(id, &bus),None);
        assert_eq!(direct_kind(id, &bt),None);
    }
}

#[test]
fn direct_switch_enables_once_per_burst_and_stops_without_reinitializing_input() {
    let (mut enabled,mut seq) = (false,15);
    let mut reports = Vec::new();
    for (l,r) in [(130,0),(0,102),(0,0),(130,102)] {
        assert!(switch_pulse(&mut enabled,&mut seq,l,r,|data| {
            reports.push(data.to_vec());
            true
        }));
    }
    assert_eq!(reports[0], [1,15,0,1,64,64,0,1,64,64,0x48,1]);
    assert_eq!(reports[1][..2], [16,0]);
    assert_eq!(reports[2][..2], [16,1]);
    assert_eq!(reports[3], [16,2,0,1,64,64,0,1,64,64]);
    assert_eq!(reports[4], switch_enable(3));
    assert_eq!(reports.len(),6);
}

/// Live output-only regression. No changes to the driver, Steam, whitelist or inputs.
/// Requires an explicit VID:PID and one verified physical wired Xbox interface.
#[test]
#[ignore = "Requires SISR_TEST_WIRED_XBOX=VID:PID and a connected wired gamepad"]
fn live_wired_xbox_relay_receipt() {
    use std::time::Duration;
    let target = std::env::var("SISR_TEST_WIRED_XBOX").expect("specify the physical device");
    let (vid, pid) = target.split_once(':').unwrap();
    let expected = (u16::from_str_radix(vid,16).unwrap(), u16::from_str_radix(pid,16).unwrap());
    let inventory = super::checked_pads().expect("PnP");
    let [(id, _)] = inventory.as_slice() else { panic!("expected exactly one physical controller"); };
    assert_eq!(super::product(id), Some(expected));
    assert_eq!(direct_kind(id, &super::inspect(id).unwrap()), Some((NativeKind::Xbox, false)));
    let mut feedback = Feedback::default();
    feedback.bind(NativeMotors::Xbox(super::xbox_motors::Xbox::new(id).unwrap()));
    std::thread::sleep(Duration::from_millis(400));
    // Deliberately no input poll. A successful submission is not an acknowledgement.
    let seq = super::mapped::push_rumble(130, 102);
    let start = Instant::now();
    let result = loop {
        if let Some(ok) = super::mapped::written(seq) { break Some(ok); }
        if start.elapsed() > Duration::from_millis(450) { break None; }
        std::thread::sleep(Duration::from_millis(2));
    };
    println!("physical={target} relay_ack={result:?} in {:?}",start.elapsed());
    std::thread::sleep(Duration::from_millis(380));
    let stop = super::mapped::push_rumble(0, 0);
    let end = Instant::now() + Duration::from_millis(450);
    while super::mapped::written(stop).is_none() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(2));
    }
    feedback.close();
    assert_eq!(result, Some(true));
    assert_eq!(super::mapped::written(stop), Some(true));
}

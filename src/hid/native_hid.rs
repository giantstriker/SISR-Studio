//! Native Windows HidUsb / Bluetooth HID physical gamepad reader for HidHide-only
//! shielding mode. `SISR Studio.exe` is whitelisted in HidHide so it can open the
//! real controller directly without replacing system drivers with WinUSB, while
//! `steam.exe` and games remain cloaked from the physical HID device.

use super::winusb::feedback::{Feedback, Output};
use super::usb_transport::{
    PhysicalPacket, ReportWatch, SonyImuCalib, encode_ns2_hd_rumble, translate_dualsense,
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
        _ if up.contains("IG_00") => NativeKind::Xbox,
        _ => NativeKind::GenericHid,
    };
    (kind, is_bt)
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
            !is_virtual_relay_id(id) && !super::is_usbip_hid_path(path)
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
        Ok(reader)
    }

    pub(super) fn kind_code(&self) -> u8 {
        match self.output.kind {
            NativeKind::Ds4 => 1,
            NativeKind::SwitchPro => 2,
            NativeKind::Xbox => 4,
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

    pub(super) fn poll_feedback(&mut self) {
        self.feedback.poll(|| Arc::clone(&self.output));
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
                    if let Some(ref cal) = self.imu_calib {
                        cal.apply(&mut frame);
                    }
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
                        has_imu: true,
                    })
                } else if data[0] == 0x11 && data.len() >= 45 {
                    // Bluetooth DS4 extended report 0x11: bytes [3..65] shift to USB [1..63]
                    let mut frame = [0u8; SIZE];
                    frame[0] = 1;
                    let copy_end = data.len().min(65);
                    let dst_len = copy_end - 3;
                    frame[1..1 + dst_len].copy_from_slice(&data[3..copy_end]);
                    if let Some(ref cal) = self.imu_calib {
                        cal.apply(&mut frame);
                    }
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
                        has_imu: true,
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
                    let mut frame = translate_dualsense(&raw);
                    if let Some(ref cal) = self.imu_calib {
                        cal.apply(&mut frame);
                    }
                    self.last_frame = frame;
                    Some(PhysicalPacket {
                        frame,
                        native_buttons: super::preview::extra_buttons(self.kind_code(), data),
                        ns1_subframes: None,
                        dt_sec: dt,
                        has_imu: true,
                    })
                } else if data[0] == 0x01 && data.len() >= 10 {
                    // Basic BT DualSense report before 0x31 switch
                    let mut frame = [0u8; SIZE];
                    frame[0] = 1;
                    frame[1..5].copy_from_slice(&data[1..5]);
                    frame[5] = data[5];
                    frame[6] = data[6];
                    frame[7] = data[7] & 0x03;
                    frame[8] = data[8];
                    frame[9] = data[9];
                    frame[35] = 0x80;
                    frame[39] = 0x80;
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
                        has_imu: true,
                    })
                } else if data[0] == 0x3F && data.len() >= 12 {
                    if self.ns1_nudge_count < 6 {
                        self.ns1_nudge_count += 1;
                        self.feedback.nudge(|| Arc::clone(&self.output));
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
                let has_imu = data[0] == 0x05 && data.len() >= 0x3D && frame[19..25] != [0; 6];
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

        if let Some(v) = read_axis(0x01, 0x30) {
            out[1] = norm_u8(v);
        }
        if let Some(v) = read_axis(0x01, 0x31) {
            out[2] = norm_u8(v);
        }
        // Standard Windows Xbox HID (`IG_00`): Rx=0x33, Ry=0x34, Z=0x32 (triggers or L2), Rz=0x35 (R2)
        let has_rx_ry = read_axis(0x01, 0x33).is_some() && read_axis(0x01, 0x34).is_some();
        if has_rx_ry {
            if let Some(v) = read_axis(0x01, 0x33) {
                out[3] = norm_u8(v);
            }
            if let Some(v) = read_axis(0x01, 0x34) {
                out[4] = norm_u8(v);
            }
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
        } else {
            // DirectInput layout (e.g. Z = RX, Rz = RY)
            if let Some(v) = read_axis(0x01, 0x32) {
                out[3] = norm_u8(v);
            }
            if let Some(v) = read_axis(0x01, 0x35) {
                out[4] = norm_u8(v);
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
            NativeKind::Xbox => self.product.is_some_and(|id|super::motors::xbox(id,large,small,false)),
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
    out
}

#[cfg(test)]
mod io_tests;

#[cfg(test)]
mod tests {
    use super::*;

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

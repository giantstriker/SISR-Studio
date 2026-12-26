//! Exercise Windows OVERLAPPED cancellation without a controller or a driver.
use super::*;
use std::{fs::File, io::Write};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateNamedPipeW(
        name: *const u16,
        mode: u32,
        pipe_mode: u32,
        instances: u32,
        out_size: u32,
        in_size: u32,
        timeout: u32,
        security: *const c_void,
    ) -> RawHandle;
}

fn event() -> OwnedHandle {
    let raw = unsafe { CreateEventW(null_mut(), 1, 0, std::ptr::null()) };
    assert!(!raw.is_null());
    unsafe { OwnedHandle::from_raw_handle(raw) }
}

fn reader() -> (NativeReader, File) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static SEQ: AtomicUsize = AtomicUsize::new(0);
    let name = format!(
        r"\\.\pipe\sisr-read-test-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    );
    let path: Vec<_> = name.encode_utf16().chain([0]).collect();
    let raw = unsafe {
        CreateNamedPipeW(
            path.as_ptr(),
            FILE_FLAG_OVERLAPPED | 0x80000 | 3, // first instance, duplex
            8,                                  // local clients only
            1,
            256,
            256,
            1000,
            std::ptr::null(),
        )
    };
    assert_ne!(raw as isize, -1, "{}", std::io::Error::last_os_error());
    let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
    let writer = File::options().write(true).read(true).open(name).unwrap();
    let r = NativeReader {
        output: Arc::new(NativeOutput {
            product: None,
            handle,
            write_event: event(),
            out_len: SIZE,
            kind: NativeKind::Ds4,
            is_bt: false,
            writable: false,
        }),
        feedback: Feedback::default(),
        watch: ReportWatch::new(None),
        read_event: event(),
        preparsed: null_mut(),
        axes: vec![],
        in_len: SIZE,
        imu_calib: None,
        last_frame: [0; SIZE],
        last_hw_ts: None,
        last_read_at: None,
        ns1_stamp: 0,
        ns1_nudge_count: 0,
        pending_ov: Box::new(UnsafeCell::new(unsafe { std::mem::zeroed() })),
        pending_buf: Box::new(UnsafeCell::new([0; MAX_REPORT])),
        read_pending: false,
    };
    (r, writer)
}

#[test]
fn pending_reads_survive_poll_and_drain_on_drop() {
    let (mut r, mut client) = reader();
    let mut report = [0; SIZE];
    report[0] = 1;
    report[5] = 0x28; // cross held
    r.read_packet().unwrap();
    assert!(r.read_pending);
    assert!(r.finish_read().is_err()); // ERROR_IO_INCOMPLETE is not terminal.
    assert!(r.read_pending);
    client.write_all(&report).unwrap();
    assert_eq!(r.read_packet().unwrap().frame, report);
    assert!(!r.read_pending);
    r.read_packet().unwrap();
    assert!(r.read_pending);
    drop(r); // cancellation, drain and release, even with the other end open
    assert!(client.write_all(&report).is_err());
    drop(client);
    let (mut r, client) = reader();
    r.read_packet().unwrap();
    assert!(r.read_pending);
    drop(client);
    assert!(r.read_packet().is_err());
    assert!(!r.read_pending); // broken pipe is terminal
}

#[test]
fn physical_reports_keep_wire_layout_during_pending_read() {
    use std::io::Read;
    let (mut r, mut client) = reader();
    r.read_packet().unwrap();
    assert!(r.read_pending);
    for (kind, bt, size, id, motor_offset) in [
        (NativeKind::Ds4, false, 32, 0x05, Some(4)),
        (NativeKind::Ds4, true, 78, 0x11, Some(6)),
        (NativeKind::DualSense, false, 48, 0x02, Some(3)),
        (NativeKind::DualSenseEdge, false, 48, 0x02, Some(3)),
        (NativeKind::DualSense, true, 78, 0x31, Some(4)),
        (NativeKind::DualSenseEdge, true, 78, 0x31, Some(4)),
        (NativeKind::SwitchPro, false, 10, 0x10, None),
        (NativeKind::Switch2Pro, false, 64, 0x02, None),
    ] {
        let output = Arc::get_mut(&mut r.output).unwrap();
        output.kind = kind;
        output.is_bt = bt;
        output.out_len = size;
        output.writable = true;
        assert!(r.output.rumble(177, 42));
        let mut data = vec![0u8; size];
        client.read_exact(&mut data).unwrap();
        assert_eq!(data[0], id);
        if let Some(at) = motor_offset {
            assert_eq!(&data[at..at + 2], &[42, 177]);
        } else if kind == NativeKind::Switch2Pro {
            assert_eq!(&data[1..7], &data[17..23]);
        }
        if bt {
            assert_eq!(&data[74..], &bt_crc32(0xA2, &data[..74]).to_le_bytes());
        }
        assert!(r.read_pending);
    }
}

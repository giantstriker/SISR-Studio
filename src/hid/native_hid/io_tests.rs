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

// Exercise the same async writer as HidHide, with an OVERLAPPED input read
// still outstanding. A successful enqueue alone must not satisfy this test.
#[test]
fn relay_pulses_and_stops_reach_sony_and_nintendo_handles_without_input() {
    use std::io::Read;
    use std::time::Duration;
    for (kind, size, motor) in [
        (NativeKind::Ds4, 32, Some(4)),
        (NativeKind::DualSense, 48, Some(3)),
        (NativeKind::DualSenseEdge, 48, Some(3)),
        (NativeKind::SwitchPro, 64, None),
        (NativeKind::Switch2Pro, 64, None),
    ] {
        let (mut r, mut client) = reader();
        r.read_packet().unwrap();
        assert!(r.read_pending);
        let output = Arc::get_mut(&mut r.output).unwrap();
        output.kind = kind;
        output.out_len = size;
        output.writable = true;
        // Drain the simulated device while the production refresh thread is
        // active. A delayed test thread must not fill the 256-byte pipe before
        // it requests a stop. Keep the input read pending on the server.
        let sink = std::thread::spawn(move || {
            let mut wire = Vec::new();
            client.read_to_end(&mut wire).unwrap();
            wire
        });
        let mut send = |l, rgt| {
            let seq = super::super::mapped::direct_sequence();
            r.feedback.post(
                || NativeMotors::hid(&r.output),
                Some((seq, l, rgt, Instant::now())),
            );
            let end = Instant::now() + Duration::from_secs(2);
            while super::super::mapped::written(seq).is_none() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(
                super::super::mapped::written(seq),
                Some(true),
                "{kind:?} motors=({l}, {rgt}) seq={seq}",
            );
        };
        send(130, 102);
        send(0, 0);
        assert!(r.read_pending);
        drop(r);
        let wire = sink.join().unwrap();
        assert_eq!(wire.len() % size, 0);
        assert!(wire.len() >= 2 * size);
        let first = &wire[..size];
        let stop = &wire[wire.len() - size..];
        if let Some(offset) = motor {
            assert_eq!(&first[offset..offset + 2], &[102, 130]);
            assert_eq!(&stop[offset..offset + 2], &[0, 0]);
        } else if kind == NativeKind::SwitchPro {
            assert_eq!(&first[10..12], &[0x48, 1]);
            assert!(wire.len() >= 3 * size);
            let mut expected = [0u8; 8];
            super::super::motors::switch_bands(&mut expected, 130, 102);
            assert_eq!(&wire[size + 2..size + 10], &expected);
            assert_eq!(&stop[2..10], &[0, 1, 64, 64, 0, 1, 64, 64]);
        } else {
            for (report, l, rgt) in [(first, 130, 102), (stop, 0, 0)] {
                let side = encode_ns2_hd_rumble(report[1] & 15, l, rgt);
                assert_eq!(&report[1..7], &side);
                assert_eq!(&report[17..23], &side);
            }
        }
    }
}

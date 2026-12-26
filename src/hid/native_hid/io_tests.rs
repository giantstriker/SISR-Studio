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
    let name = format!(r"\\.\pipe\sisr-read-test-{}", std::process::id());
    let path: Vec<_> = name.encode_utf16().chain([0]).collect();
    let raw = unsafe {
        CreateNamedPipeW(
            path.as_ptr(),
            FILE_FLAG_OVERLAPPED | 0x80000 | 1, // first instance, inbound
            8, // local clients only
            1,
            256,
            256,
            1000,
            std::ptr::null(),
        )
    };
    assert_ne!(raw as isize, -1, "{}", std::io::Error::last_os_error());
    let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
    let writer = File::options().write(true).open(name).unwrap();
    let r = NativeReader {
        product: None,
        handle,
        read_event: event(),
        write_event: event(),
        preparsed: null_mut(),
        axes: vec![],
        in_len: SIZE,
        out_len: SIZE,
        kind: NativeKind::Ds4,
        is_bt: false,
        writable: false,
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

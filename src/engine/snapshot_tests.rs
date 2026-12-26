use super::*;

#[test]
fn explicit_invalid_usb_model_must_not_fall_back_to_a_stale_pair() {
    use serde_json::json;
    for invalid in [
        json!(null),
        json!(4),
        json!(true),
        json!({"name":"xbox360"}),
    ] {
        let data = json!({"USBModel":invalid,"Devices":[{"viiper_device":{"type":"dualshock4"}}]});
        assert_eq!(observed_virtual(&data), 0);
    }
}

#[test]
fn shared_library_size_signal_retries_without_exposing_a_partial_snapshot() {
    let mut calls = 0;
    let mut payload = br#"{"USBModel":"dualsense","Devices":[]}"#.to_vec();
    payload.resize(96 * 1024, b' ');
    let data = read_snapshot(|buf| {
        calls += 1;
        if buf.len() < payload.len() {
            return -(payload.len() as i32);
        }
        buf[..payload.len()].copy_from_slice(&payload);
        payload.len() as i32
    })
    .unwrap();
    assert_eq!(calls, 2);
    assert_eq!(observed_virtual(&data), 4);
}

#[test]
fn snapshot_rejects_impossible_lengths_and_corrupt_json_and_does_not_spin() {
    assert_eq!(read_snapshot(|_| 0).unwrap_err(), "offline");
    for report in [i32::MIN, -1, i32::MAX, -(SNAPSHOT_MAX as i32) - 1] {
        assert_eq!(read_snapshot(|_| report).unwrap_err(), "invalid");
    }
    assert_eq!(
        read_snapshot(|buf| buf.len() as i32 + 1).unwrap_err(),
        "invalid"
    );
    assert_eq!(
        read_snapshot(|buf| {
            buf[0] = 0xff;
            1
        })
        .unwrap_err(),
        "invalid"
    );
    let mut attempts = 0;
    let result = read_snapshot(|buf| {
        attempts += 1;
        -(buf.len() as i32 + 1)
    });
    assert_eq!(result.unwrap_err(), "invalid");
    assert_eq!(attempts, 3);
}

#[test]
fn snapshots_from_parallel_callers_do_not_mix_buffers() {
    let receivers: Vec<_> = MODES
        .iter()
        .map(|model| {
            thread::spawn(move || {
                let payload = format!(r#"{{"USBModel":"{model}","Devices":[]}}"#);
                let data = read_snapshot(|buf| {
                    buf[..payload.len()].copy_from_slice(payload.as_bytes());
                    thread::yield_now();
                    payload.len() as i32
                })
                .unwrap();
                observed_virtual(&data)
            })
        })
        .collect();
    for (i, task) in receivers.into_iter().enumerate() {
        assert_eq!(task.join().unwrap(), i as i32 + 1);
    }
}

#[test]
fn empty_snapshot_or_non_object_is_never_a_confirmed_device() {
    for payload in [
        b"[]".as_slice(),
        b"false".as_slice(),
        b"null".as_slice(),
        b"1".as_slice(),
    ] {
        let result = read_snapshot(|buf| {
            buf[..payload.len()].copy_from_slice(payload);
            payload.len() as i32
        });
        assert_eq!(result.unwrap_err(), "invalid");
    }
}

#[test]
fn exact_stack_capacity_is_valid_and_resized_snapshot_can_go_offline() {
    let data = read_snapshot(|buf| {
        buf.fill(b' ');
        buf[..2].copy_from_slice(b"{}");
        buf.len() as i32
    })
    .unwrap();
    assert_eq!(data, serde_json::json!({}));
    let mut attempts = 0;
    let result = read_snapshot(|buf| {
        attempts += 1;
        if attempts == 1 {
            -(buf.len() as i32 + 1)
        } else {
            0
        }
    });
    assert_eq!(attempts, 2);
    assert_eq!(result.unwrap_err(), "offline");
}

//! Opt-in offline CSV replay. Run by itself because it switches the process-wide
//! aiming policy. It does not start the bridge, access HID or save preferences.
use super::*;
use crate::hid::usb_transport::normalize_sony_imu;
use crate::motion_ms::{Processor, set_enabled_runtime};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::{env, fs, time::Duration};

#[test]
#[ignore = "isolated DS4 capture replay, requires SISR_IMU_CSV and SISR_IMU_RELAY"]
fn ds4_report_path() {
    let source = fs::File::open(env::var_os("SISR_IMU_CSV").unwrap()).unwrap();
    let mut lines = BufReader::new(source).lines();
    assert_eq!(
        lines.next().unwrap().unwrap(),
        "t_ms,tick,gx,gy,gz,ax,ay,az"
    );
    let mut out =
        BufWriter::new(fs::File::create_new(env::var_os("SISR_IMU_RELAY").unwrap()).unwrap());
    let cal = env::var_os("SISR_IMU_CALIBRATION").map(|f| {
        SonyImuCalib::parse_usb(&fs::read(f).unwrap(), 2).expect("invalid DS4 calibration")
    });
    let mut decoder = Decoder {
        calibration: cal,
        ..Decoder::default()
    };
    let expect_default = env::var_os("SISR_IMU_EXPECT_DEFAULT").is_some();
    if let Some(layout) = env::var_os("SISR_IMU_LAYOUT") {
        let path = std::path::Path::new(&layout);
        let profile = crate::profile::Profile::parse(fs::read_to_string(path).unwrap()).unwrap();
        crate::motion_ms::sync_active_vdf(Some(path), "fixture", &profile, 0);
    }
    if expect_default {
        assert_eq!(
            crate::motion_ms::config(),
            crate::motion_ms::MsGyroConfig::default()
        );
    }
    let start = Instant::now();
    let mut processor = Processor::default();
    let mut rows = Vec::new();
    let mut timestamps = Vec::new();
    assert!(!crate::motion_ms::enabled());
    for line in lines {
        let line = line.unwrap();
        let mut cols = line.split(',');
        let at =
            start + Duration::from_secs_f64(cols.next().unwrap().parse::<f64>().unwrap() / 1000.);
        let mut frame = [0u8; 64];
        frame[0] = 1;
        frame[1..5].fill(128);
        frame[5] = 8;
        frame[35] = 0x80;
        frame[39] = 0x80;
        frame[10..12].copy_from_slice(&cols.next().unwrap().parse::<u16>().unwrap().to_le_bytes());
        for axis in frame[13..25].chunks_exact_mut(2) {
            axis.copy_from_slice(&cols.next().unwrap().parse::<i16>().unwrap().to_le_bytes());
        }
        assert!(cols.next().is_none());
        let actual = decoder.decode(2, &frame, at).unwrap();
        assert!(normalize_sony_imu(&mut frame, cal.as_ref(), false));
        let packet = PhysicalPacket {
            frame,
            native_buttons: 0,
            ns1_subframes: None,
            dt_sec: actual.dt,
            has_imu: true,
        };
        let relay = processor.process(&frame, None, actual.dt, true);
        assert_eq!(relay, frame);
        for sample in [
            Packet::bridge(at, &packet, None),
            Packet::bridge(at, &packet, Some(&relay)),
        ] {
            let p = sample.unwrap().points[0];
            assert_eq!(p.gyro, actual.points[0].gyro);
            assert_eq!(p.accel, actual.points[0].accel);
        }
        if !expect_default {
            out.write_all(&relay).unwrap();
        }
        rows.push((frame, actual.dt));
        timestamps.push(at);
    }
    out.flush().unwrap();
    assert!(!rows.is_empty());
    // Replay through MS with either a tuned profile or the restored defaults.
    set_enabled_runtime(true);
    let mut changed = 0;
    let mut roll_lost = 0;
    let mut accel_changed = 0;
    for (frame, dt) in &rows {
        let post = processor.process(frame, None, *dt, true);
        if expect_default {
            assert_eq!(&post, frame);
            out.write_all(&post).unwrap();
        }
        changed += usize::from(post[13..25] != frame[13..25]);
        roll_lost += usize::from(frame[17..19] != [0; 2] && post[17..19] == [0; 2]);
        accel_changed += usize::from(frame[19..25] != post[19..25]);
        assert_eq!(post[..13], frame[..13]);
        assert_eq!(post[25..], frame[25..]);
    }
    out.flush().unwrap();
    set_enabled_runtime(false);
    for (frame, dt) in &rows {
        assert_eq!(processor.process(frame, None, *dt, true), *frame);
    }
    for (frame, dt) in rows.iter().take(4096) {
        set_enabled_runtime(true);
        let a = processor.process(frame, None, *dt, true);
        set_enabled_runtime(false);
        set_enabled_runtime(true);
        assert_eq!(processor.process(frame, None, *dt, true), a);
        set_enabled_runtime(false);
        assert_eq!(processor.process(frame, None, *dt, true), *frame);
    }
    if let Some(dest) = env::var_os("SISR_IMU_MANUAL_RELAY") {
        use crate::motion_ms as ms;
        let mut corrected = BufWriter::new(fs::File::create_new(dest).unwrap());
        processor.reset_device();
        ms::start_manual_calibration(3.0);
        let mut first_lock = None;
        let mut suppressed = 0;
        for (i, (frame, _)) in rows.iter().enumerate() {
            let dt = timestamps[i].duration_since(timestamps[i.saturating_sub(1)]);
            let output = processor.process(frame, None, Some(dt.as_secs_f32()), true);
            if ms::output_bias_active() {
                if first_lock.is_none() {
                    first_lock = Some(i);
                    ms::cancel_manual_calibration(); // close the modal
                }
                assert_eq!(output[..13], frame[..13]);
                assert_eq!(output[19..], frame[19..]);
                suppressed += usize::from(output[13..19] == [0; 6]);
            } else {
                assert_eq!(&output, frame);
            }
            corrected.write_all(&output).unwrap();
        }
        corrected.flush().unwrap();
        let at = first_lock.expect("fixture needs at least three continuous still seconds");
        let zero = ms::calib_snapshot();
        assert_eq!(zero.phase, ms::CalibUiPhase::Completed);
        println!(
            "ZERO lock={} zeroed={} resets={} bias={:?}",
            at, suppressed, zero.shake_resets, zero.bias_dps
        );
        ms::clear_zero_bias();
        for (frame, dt) in &rows {
            assert_eq!(processor.process(frame, None, *dt, true), *frame);
        }
        processor.reset_device();
    }
    println!(
        "REPLAY rows={} changed={} roll_lost={} accel_changed={} toggles={}",
        rows.len(),
        changed,
        roll_lost,
        accel_changed,
        rows.len().min(4096) * 4
    );
}

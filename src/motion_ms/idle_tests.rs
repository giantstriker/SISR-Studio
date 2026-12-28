//! All ordinary tests use a local tracker. The ignored process-wide test
//! runs in its own process and can additionally replay recorded DS4 frames.
use super::*;
use std::time::{Duration, Instant};

fn pad() -> [u8; 64] {
    let mut f = [0; 64];
    f[0] = 1;
    f[1..5].fill(128);
    f[5] = 8;
    f[13..15].copy_from_slice(&1i16.to_le_bytes());
    f[21..23].copy_from_slice(&4037i16.to_le_bytes());
    f[33] = 1;
    f[35] = 0x80;
    f[39] = 0x80;
    f
}

fn at(start: Instant, ms: u64) -> Instant {
    start + Duration::from_millis(ms)
}

#[test]
fn idle_minute_accepts_sensor_noise_and_never_learns_again_until_activity() {
    let mut t = idle::Tracker::default();
    let start = Instant::now();
    let mut f = pad();
    for i in 0..=12000 {
        f[7] = ((i % 64) * 4) as u8;
        f[15..17].copy_from_slice(&[2i16, -2][i as usize % 2].to_le_bytes());
        let result = t.observe(at(start, i * 10), 1, &f, None, 0);
        assert_eq!(result.is_some(), i == 6000);
        if let Some(sample) = result {
            assert_eq!(sample.zero.apply(&f)[13..19], [0; 6]);
            t.committed();
        }
    }
    // A paddle starts a new idle spell, even if it has no DS4 equivalent.
    assert!(t.observe(at(start, 120010), 1, &f, None, 1 << 8).is_none());
    for i in 0..=6000 {
        // Continue the same alternating noise as the first idle spell.
        // Leaving a constant +2 counts here would be a sustained turn.
        f[15..17].copy_from_slice(&[2i16, -2][i as usize % 2].to_le_bytes());
        let r = t.observe(at(start, 120020 + 10 * i), 1, &f, None, 0);
        assert_eq!(r.is_some(), i == 6000);
    }
}

#[test]
fn any_input_in_the_last_second_or_a_clock_gap_restarts_the_minute() {
    let start = Instant::now();
    let f = pad();
    for (index, value) in [
        (1, 103),
        (2, 137),
        (3, 121),
        (4, 200),
        (5, 0x18),
        (5, 1),
        (6, 0x40),
        (7, 1),
        (7, 2),
        (8, 8),
        (9, 13),
        (35, 0),
        (39, 0),
        (13, 24),
        (20, 8),
        (22, 0),
        (33, 2), // second touch packet contains active contacts
    ] {
        let mut t = idle::Tracker::default();
        let mut b = f;
        b[index] = value;
        for i in 0..=6100 {
            let r = t.observe(
                at(start, i * 10),
                1,
                if i == 5999 { &b } else { &f },
                None,
                0,
            );
            assert!(r.is_none(), "byte {index}={value} i={i}");
        }
    }
    for event in 0..6 {
        let mut t = idle::Tracker::default();
        let subs = [
            [64, 0, 0, 0, 4037, 0],
            [-64, 0, 0, 0, 4037, 0],
            [0, 0, 0, 0, 4037, 0],
        ];
        for i in 0..=6100 {
            let interrupt = i == 5999;
            let policy = if event == 0 && i >= 5999 {
                5
            } else if event == 1 && interrupt {
                2
            } else {
                1
            };
            let sub = (event == 2 && interrupt).then_some(&subs);
            let extra = if event == 3 && interrupt { 0x400 } else { 0 };
            let ms = i * 10 + if event == 4 && i >= 5999 { 500 } else { 0 };
            if event == 5 && interrupt {
                t.reset()
            }
            assert!(
                t.observe(at(start, ms), policy, &f, sub, extra).is_none(),
                "event {event}"
            );
        }
    }
}

#[test]
fn brief_host_pauses_do_not_count_as_idle_or_split_the_last_three_seconds() {
    let start = Instant::now();
    let f = pad();
    for (pause_at, pause_ms, lock_at) in [
        (10_000, 150, 60_150),
        (51_000, 500, 60_500),
        (57_000, 200, 60_200),
        (59_990, 110, 63_100),
    ] {
        let mut t = idle::Tracker::default();
        for ms in (0..=lock_at).step_by(10) {
            if ms > pause_at && ms < pause_at + pause_ms {
                continue;
            }
            let r = t.observe(at(start, ms), 1, &f, None, 0);
            assert_eq!(r.is_some(), ms == lock_at, "pause={pause_at}, ms={ms}");
        }
    }
}

#[test]
fn stale_or_intermittent_samples_and_activity_after_a_stall_discard_the_window() {
    let start = Instant::now();
    let f = pad();
    for case in 0..4 {
        let mut t = idle::Tracker::default();
        let mut ms = 0;
        for i in 0..=6800 {
            if case == 0 && i % 900 == 0 && i != 0 {
                ms += 440; // Five interruptions exceed the two-second budget.
            }
            if case != 0 && i == 5999 {
                if case == 1 {
                    ms -= 20;
                } else {
                    ms += 150;
                }
            }
            let mut sample = f;
            if case == 2 && i == 5999 {
                sample[6] = 1;
            }
            if case == 3 && i == 5999 {
                sample[19..21].copy_from_slice(&(-650i16).to_le_bytes());
            }
            assert!(
                t.observe(at(start, ms), 1, &sample, None, 0).is_none(),
                "case={case}"
            );
            ms += 10;
        }
    }
}

#[test]
fn do_not_mistake_a_steady_turn_tremor_tilt_or_busy_stick_for_bias() {
    let start = Instant::now();
    for pattern in 0..6 {
        let mut t = idle::Tracker::default();
        for i in 0..=6500 {
            let mut f = pad();
            let high = i % 2 == 0;
            match pattern {
                0 => f[13..15].copy_from_slice(&2i16.to_le_bytes()), // steady 0.125 dps
                1 => f[13..15].copy_from_slice(&(-4i16).to_le_bytes()),
                2 => f[13..15].copy_from_slice(&(if high { 7i16 } else { -7 }).to_le_bytes()),
                3 => f[19..21].copy_from_slice(&(if high { 185i16 } else { -185 }).to_le_bytes()),
                4 => f[1] = if high { 132 } else { 124 },
                _ => f[21..23].fill(0),
            }
            assert!(
                t.observe(at(start, 10 * i), 1, &f, None, 0).is_none(),
                "pattern {pattern}"
            );
        }
    }
}

#[test]
#[ignore = "uses global calibration state, run by itself in an offline process"]
fn idle_sensor_session() {
    let mut p = Processor::default();
    assert!(!enabled() && !idle_enabled());
    let f = pad();
    assert_eq!(
        p.process_at(&f, None, Some(0.004), true, 0, || panic!(
            "idle clock queried while disabled"
        )),
        f
    );
    let start = Instant::now();
    let sample =
        |p: &mut Processor, m| p.process_at(&f, None, Some(0.004), true, 0, || at(start, m));
    set_idle_calibration(true);
    for i in 0..6000 {
        assert_eq!(sample(&mut p, 10 * i), f)
    }
    assert_eq!(sample(&mut p, 60000)[13..19], [0; 6]);
    assert!(idle_bias_active() && output_bias_active());
    let generation = bias_generation();
    for i in 6001..12002 {
        assert_eq!(sample(&mut p, 10 * i)[13..19], [0; 6])
    }
    assert_eq!(generation, bias_generation());
    set_enabled_runtime(true);
    assert_eq!(sample(&mut p, 120020)[13..19], [0; 6]);
    set_enabled_runtime(false);
    assert_eq!(sample(&mut p, 120030)[13..19], [0; 6]);
    set_idle_calibration(false);
    assert_eq!(sample(&mut p, 120040), f);
    assert!(!output_bias_active());
    set_idle_calibration(true);
    for i in 0..5999 {
        assert_eq!(sample(&mut p, 120050 + 10 * i), f)
    }
    // Neither quick option toggles nor a hotplug can complete a stale minute.
    set_idle_calibration(false);
    set_idle_calibration(true);
    for i in 0..5999 {
        assert_eq!(sample(&mut p, 180040 + 10 * i), f)
    }
    p.reset_device();
    for i in 0..5999 {
        assert_eq!(sample(&mut p, 240030 + 10 * i), f)
    }
    p.process_at(&f, None, None, false, 0, || panic!("no IMU"));
    for i in 0..6000 {
        assert_eq!(sample(&mut p, 300030 + 10 * i), f)
    }
    assert_eq!(sample(&mut p, 360030)[13..19], [0; 6]);
    p.reset_device();
    assert!(!output_bias_active() && idle_enabled());
    start_manual_calibration(3.);
    for i in 0..800 {
        sample(&mut p, 360040 + 4 * i);
    }
    cancel_manual_calibration();
    assert!(output_bias_active() && !idle_bias_active());
    for i in 0..7200 {
        sample(&mut p, 364000 + 10 * i);
    }
    assert!(output_bias_active() && !idle_bias_active());
    set_idle_calibration(false);
    assert!(output_bias_active());
    clear_zero_bias();
    assert_eq!(sample(&mut p, 437000), f);
    // Clearing between two reports invalidates pending idle observations,
    // even if no explicit correction had been applied yet.
    set_idle_calibration(true);
    for i in 0..6000 {
        assert_eq!(sample(&mut p, 438000 + 10 * i), f);
    }
    clear_zero_bias();
    for i in 0..6000 {
        assert_eq!(sample(&mut p, 498000 + 10 * i), f);
    }
    assert_eq!(sample(&mut p, 558000)[13..19], [0; 6]);
    clear_zero_bias();
    assert!(!output_bias_active() && idle_enabled());
    assert_eq!(sample(&mut p, 558010), f);
    set_idle_calibration(false);
    p.reset_device();
    if let Some(path) = std::env::var_os("SISR_IDLE_DS4") {
        let input = fs::read(path).unwrap();
        let frames: Vec<[u8; 64]> = input
            .chunks_exact(64)
            .map(|f| f.try_into().unwrap())
            .collect();
        assert!(!frames.is_empty());
        set_idle_calibration(true);
        let live = std::env::var_os("SISR_IDLE_REAL_CLOCK").is_some();
        let began = Instant::now();
        let mut locked = None;
        let mut prev = began;
        let mut zero = 0;
        let mut total = 0;
        let mut i = 0;
        let mut file = std::env::var_os("SISR_IDLE_OUTPUT")
            .map(|dst| std::io::BufWriter::new(fs::File::create_new(dst).unwrap()));
        loop {
            let b = frames[i % frames.len()];
            let now = if live {
                Instant::now()
            } else {
                at(began, i as u64)
            };
            let ms = now.duration_since(began).as_millis();
            if ms > if live { 125000 } else { 75000 } {
                break;
            }
            if live && now.duration_since(prev) > Duration::from_millis(100) {
                println!(
                    "idle interruption at {ms} ms, {:?}, packet {i}",
                    now.duration_since(prev)
                );
            }
            prev = now;
            let out = p.process_at(&b, None, Some(0.001), true, 0, || now);
            if let Some(dst) = &mut file {
                use std::io::Write;
                dst.write_all(&out).unwrap();
            }
            if idle_bias_active() {
                if locked.is_none() {
                    println!("idle locked at {ms} ms after {i} packets");
                    locked = Some(ms);
                }
                assert_eq!(&out[..13], &b[..13]);
                assert_eq!(&out[19..], &b[19..]);
                zero += usize::from(out[13..19] == [0; 6]);
                total += 1;
            } else {
                assert_eq!(out, b);
            }
            i += 1;
            if live {
                std::thread::sleep(Duration::from_millis(1))
            }
        }
        println!("IDLE samples={i} total={total} zero={zero} live={live} locked={locked:?}");
        assert!(locked.is_some_and(|ms| ms >= 60000));
        assert!(total > 500 && zero == total);
        set_idle_calibration(false);
    }
}

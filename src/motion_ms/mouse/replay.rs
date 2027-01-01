//! Compare the same Steam mouse movements at the final output boundary.
//! Input rows are time in seconds, dx, dy and the physical button mask.
use super::*;
use crate::motion_ms::{MsGyroConfig as Config, SmoothingKind, curves::CurveKind};
type Sample = (f64, i32, i32, u16);
fn run(cfg: Config, events: &[Sample]) -> Vec<[i32; 2]> {
    let now = Instant::now();
    let mut o = Output {
        proc: Processor::default(),
        epoch: 1,
        sample: now,
        last_event: None,
        mix: 1.,
        buttons: 0,
    };
    o.proc.cached_cfg = cfg;
    let mut frac = [0.; 2];
    events
        .iter()
        .map(|&(t, x, y, b)| {
            o.buttons = b;
            if [x, y] == [0, 0] || x.abs() > 128 || y.abs() > 128 {
                return [x, y];
            }
            let g = o.response(now + Duration::from_secs_f64(t), [x, y]);
            if g == [1.; 2] {
                frac = [0.; 2];
                return [x, y];
            }
            scale([x, y], g, &mut frac)
        })
        .collect()
}
fn distance(out: &[[i32; 2]]) -> i64 {
    out.iter().flatten().map(|x| i64::from(x.abs())).sum()
}
fn settings() -> Vec<(&'static str, Config)> {
    let mut cases = vec![("neutral", Config::default())];
    for i in 0..8 {
        let mut c = Config::default();
        c.accel.curve = CurveKind::from_i32(i);
        c.accel.fast_multiplier = 2.;
        c.accel.custom_points = crate::motion_ms::curves::legacy_custom_points();
        c.accel.bezier_points = crate::motion_ms::curves::legacy_bezier_points();
        cases.push((CurveKind::NAMES[i as usize], c));
    }
    for (label, kind) in [
        ("EMA", SmoothingKind::Ema),
        ("Decay", SmoothingKind::Decay),
        ("OneEuro", SmoothingKind::OneEuro),
    ] {
        cases.push((
            label,
            Config {
                smoothing: kind,
                smoothing_ms: 12.,
                ..Default::default()
            },
        ));
    }
    cases.extend([
        (
            "noise",
            Config {
                noise_threshold: 1.,
                ..Default::default()
            },
        ),
        (
            "cutoff",
            Config {
                cutoff_dps: 5.,
                ..Default::default()
            },
        ),
        (
            "recovery",
            Config {
                cutoff_dps: 5.,
                recovery_ms: 40.,
                ..Default::default()
            },
        ),
        (
            "brake",
            Config {
                brake_strength: 0.6,
                ..Default::default()
            },
        ),
        (
            "click",
            Config {
                stability_enabled: true,
                ..Default::default()
            },
        ),
    ]);
    cases
}
#[test]
fn final_mouse_response_controls() {
    let mut samples: Vec<Sample> = (0..150)
        .map(|i| {
            (
                i as f64 * 0.004,
                match i {
                    0..=29 => 1,
                    30..=65 => 42,
                    66..=100 => 4,
                    _ => {
                        if i % 2 == 0 {
                            3
                        } else {
                            -3
                        }
                    }
                },
                0,
                0,
            )
        })
        .collect();
    samples.push((0.7, 1, 0, 0));
    let base = run(Config::default(), &samples);
    for (name, mut c) in settings() {
        // One pixel per 4 ms at 45 px/degree is 5.56 deg/s. Check both
        // sides of the threshold before measuring the recovery ramp.
        if c.cutoff_dps > 0. {
            assert_eq!(distance(&run(c.clone(), &samples[..30])), 30);
            c.cutoff_dps = 6.;
        }
        let out = run(c, &samples);
        let dist = distance(&out);
        let delta = distance(&base);
        println!(
            "MS_STEP {name} total={dist} reference={delta} alternating={} slow={} fast={}",
            distance(&out[101..150]),
            distance(&out[..30]),
            distance(&out[30..66])
        );
        match name {
            "neutral" | "click" => assert_eq!(out, base),
            "EMA" | "Decay" | "OneEuro" | "noise" | "brake" => assert!(dist < delta, "{name}"),
            "cutoff" | "recovery" => {
                assert_eq!(distance(&out[..30]), 0);
                if name == "recovery" {
                    assert!(out[30][0] > 0 && out[30][0] < 42);
                    assert_eq!(out[50][0], 42);
                } else {
                    assert_eq!(out[30][0], 42);
                }
            }
            _ => assert!(dist > delta, "{name}"),
        }
    }
}
#[test]
fn button_edges_during_tracking() {
    for gap in [0.004, 0.120] {
        let mut input: Vec<Sample> = (0..12).map(|i| (i as f64 * 0.004, 1, 0, 0)).collect();
        let mut ds4 = [0; 64];
        ds4[9] = 255;
        let r2 = crate::motion_ms::physical_buttons_mask(&ds4);
        input.push((0.044 + gap, 21, 0, r2));
        let c = Config {
            stability_enabled: true,
            ..Default::default()
        };
        let out = run(c, &input);
        println!("MS_R2 gap={gap} input=21 output={}", out[12][0]);
        if gap < 0.05 {
            assert_eq!(out[12][0], 5);
        }
    }
}
#[test]
fn replay_mouse_when_supplied() {
    let Some(dir) = std::env::var_os("SISR_MS_TEST_INPUT") else {
        return;
    };
    for device in ["HidHide", "GIH"] {
        let csv = std::fs::read_to_string(std::path::Path::new(&dir).join(format!("{device}.csv")))
            .unwrap();
        let input: Vec<Sample> = csv
            .lines()
            .map(|line| {
                let v: Vec<_> = line.split(',').collect();
                (
                    v[0].parse().unwrap(),
                    v[1].parse().unwrap(),
                    v[2].parse().unwrap(),
                    0,
                )
            })
            .collect();
        assert!(input.len() > 100);
        let base = run(Config::default(), &input);
        assert!(base.iter().zip(&input).all(|(p, s)| *p == [s.1, s.2]));
        for (name, cfg) in settings() {
            let out = run(cfg, &input);
            let changed = base.iter().zip(&out).filter(|(a, b)| a != b).count();
            println!(
                "MS_REPLAY {device} {name} distance={} changed={changed}/{}",
                distance(&out),
                input.len()
            );
        }
    }
}

// Test-only source. The companion test binary runs the real mapped pump with
// USB auto-attachment disabled. A single simulated IN request is outstanding.
// No HID handle, Steam account, physical controller or installed driver is used.
use super::{GyroReports, decode};
use crate::motion_ms;
use serde_json::{Value, json};
use std::{
    env,
    fs::OpenOptions,
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

fn word(data: &[u8], offset: usize) -> u32 {
    u32::from_be_bytes(data[offset..offset + 4].try_into().unwrap())
}

fn request(seq: u32, dir: u32, ep: u32, len: u32) -> [u8; 48] {
    let mut b = [0; 48];
    for (i, n) in [(0, 1u32), (4, seq), (12, dir), (16, ep), (24, len)] {
        b[i..i + 4].copy_from_slice(&n.to_be_bytes());
    }
    b
}

fn open_host(greeting: &str) -> TcpStream {
    let s: Vec<_> = greeting.split_whitespace().collect();
    assert!(s.len() == 3 && s[0] == "REPLAY" && !s[2].is_empty() && s[2].len() < 32);
    let port = s[1].parse::<u16>().unwrap();
    let mut host = TcpStream::connect(("127.0.0.1", port)).unwrap();
    host.set_nodelay(true).unwrap();
    host.set_read_timeout(Some(Duration::from_secs(6))).unwrap();
    host.set_write_timeout(Some(Duration::from_secs(6)))
        .unwrap();
    let mut import = [0u8; 40];
    import[..4].copy_from_slice(&[1, 17, 128, 3]);
    import[8..8 + s[2].len()].copy_from_slice(s[2].as_bytes());
    host.write_all(&import).unwrap();
    let mut answer = [0u8; 320];
    host.read_exact(&mut answer).unwrap();
    assert_eq!(&answer[..8], &[1, 17, 0, 3, 0, 0, 0, 0]);
    assert_eq!(&answer[308..312], &[5, 0x4c, 9, 0xcc]);
    let mut out = [0u8; 80];
    out[..48].copy_from_slice(&request(3, 0, 3, 32));
    out[48..54].copy_from_slice(&[5, 1, 0, 0, 0x3c, 0x66]);
    host.write_all(&out).unwrap();
    host.read_exact(&mut answer[..48]).unwrap();
    assert_eq!(
        (
            word(&answer, 0),
            word(&answer, 4),
            word(&answer, 20),
            word(&answer, 24)
        ),
        (3, 3, 0, 32)
    );
    host
}

fn collect(
    mut host: TcpStream,
    total: usize,
) -> (TcpStream, Vec<Option<(Instant, Instant, [u8; 64])>>, usize) {
    let mut rx = vec![None; total + 1];
    let mut last = 0;
    let mut duplicates = 0;
    let mut last_frame_at = None;
    for seq in 4..u32::MAX {
        let requested = Instant::now();
        host.write_all(&request(seq, 1, 4, 64)).unwrap();
        let mut data = [0u8; 112];
        host.read_exact(&mut data).unwrap();
        let ts = Instant::now();
        assert_eq!(
            (
                word(&data, 0),
                word(&data, 4),
                word(&data, 20),
                word(&data, 24)
            ),
            (3, seq, 0, 64)
        );
        let b: [u8; 64] = data[48..].try_into().unwrap();
        assert_eq!(b[0], 1);
        if b[3] != 0x45 || b[4] != 0xef {
            // A neutral startup packet is expected only before the first
            // numbered report. Distinguish an unexpected idle reset from
            // a corrupt payload when a heavily loaded replay fails.
            assert_eq!(
                last, 0,
                "unexpected replay packet: seq={seq} last={last} duplicates={duplicates} \
                 since_last_frame={:?} request_age={:?} prefix={:02x?}",
                last_frame_at.map(|at| ts.saturating_duration_since(at)),
                ts.saturating_duration_since(requested),
                &b[..10],
            );
            continue;
        }
        let id = u16::from_le_bytes([b[1], b[2]]) as usize;
        assert!(id >= last && id > 0 && id <= total, "id={id}, last={last}");
        if id == last {
            duplicates += 1;
            continue;
        }
        last = id;
        last_frame_at = Some(ts);
        rx[id] = Some((requested, ts, b));
        if id == total {
            break;
        }
    }
    (host, rx, duplicates)
}

fn stats(mut v: Vec<u64>) -> Value {
    if v.is_empty() {
        return Value::Null;
    }
    v.sort_unstable();
    let q = |p: usize| v[(p * v.len()).div_ceil(1000) - 1] as f64 / 1000.;
    json!({"samples":v.len(),"p50_us":q(500),"p95_us":q(950),"p99_us":q(990),"p999_us":q(999),"max_us":q(1000),
       "over_1ms":v.iter().filter(|n|**n>1000000).count(),"over_2ms":v.iter().filter(|n|**n>2000000).count(),
       "over_5ms":v.iter().filter(|n|**n>5000000).count()})
}

fn frame(n: usize, values: [i16; 6]) -> [u8; 64] {
    let mut b = [0; 64];
    b[0] = 1;
    b[1..3].copy_from_slice(&(n as u16).to_le_bytes());
    b[3] = 0x45;
    b[4] = 0xef;
    b[5] = 8 | ((((n / 8) & 1) as u8) << 5) | if n % 8 == 3 { 16 } else { 0 };
    b[6] = (n * 11) as u8;
    b[7] = (n & 3) as u8;
    b[8] = (n >> 2) as u8;
    b[9] = 255 - b[8];
    b[10..12].copy_from_slice(&((n * 188) as u16).to_le_bytes());
    for (i, a) in values.iter().enumerate() {
        b[13 + 2 * i..15 + 2 * i].copy_from_slice(&a.to_le_bytes())
    }
    b[36..40].copy_from_slice(&[n as u8, 0xa4, 12, 128]);
    b
}

fn check_report(actual: &[u8; 64], want: &[u8; 64]) {
    assert_eq!(&actual[..7], &want[..7]);
    assert_eq!(actual[7] & 3, want[7] & 3);
    assert_eq!(&actual[8..10], &want[8..10]);
    assert_eq!(&actual[13..25], &want[13..25]);
    assert_eq!(&actual[35..43], &want[35..43]);
}
#[test]
#[ignore = "Run with tools/qa/test-relay-latency.ps1 -WithMotion or -DirectMotion"]
fn replay_from_normalized_frame() {
    const WARM: usize = 96;
    const MAX_PULSE_DETAILS: usize = 16;
    let no_catchup = env::var("SISR_QA_REPLAY_NO_CATCHUP").as_deref() == Ok("1");
    let n: usize = env::var("SISR_QA_REPLAY_SAMPLES").unwrap().parse().unwrap();
    let hz: Vec<u32> = env::var("SISR_QA_REPLAY_RATES")
        .unwrap()
        .split(',')
        .map(|x| x.parse().unwrap())
        .collect();
    let choice = env::var("SISR_QA_REPLAY_DIRECT").unwrap_or_default();
    let direct = choice == "1";
    let neutral = choice == "neutral";
    let passthrough = direct || neutral;
    if !direct {
        assert_eq!(motion_ms::config().passes_through(), neutral, "wrong MS replay profile");
    }
    let variants = if neutral {
        ["no_imu", "neutral_imu", "neutral_subframes"]
    } else if direct {
        ["no_imu", "direct_imu", "direct_subframes"]
    } else {
        ["no_imu", "single_imu", "three_subframes"]
    };
    let total = (n + WARM) * variants.len() * hz.len();
    assert!(n >= 16 && total <= 65534 && hz.iter().all(|&x| (100..=1000).contains(&x)));
    let endpoint = env::current_exe()
        .unwrap()
        .with_file_name("relay-worker.test.exe");
    let mut child = Command::new(endpoint)
        .args(["-test.run=^TestMappedRelayReplay$", "-test.timeout=15m"])
        .env("SISR_QA_REPLAY_CHILD", "yes")
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut pipe = child.stdin.take().unwrap();
    let mut gate = [0u8; 64];
    gate[0] = 1;
    pipe.write_all(&gate).unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut greeting = String::new();
    output.read_line(&mut greeting).unwrap();
    let host = open_host(&greeting);
    let mut gyro = GyroReports::default();
    let mut prior = [false; crate::stick::COUNT];
    let mut times = vec![Instant::now(); total + 1];
    let mut pretimes = vec![0u64; total + 1];
    let mut writes = vec![0u64; total + 1];
    let mut wake = vec![0u64; total + 1];
    let mut expected = vec![[0u8; 64]; total + 1];
    let mut jobs = Vec::new();
    let mut i = 0;
    let mut last_write_start: Option<Instant> = None;
    let reader = std::thread::spawn(move || collect(host, total));
    if direct {
        assert!(!motion_ms::enabled(), "expected raw relay on first use");
    } else {
        motion_ms::set_enabled_runtime(true);
    }
    for (variant, label) in variants.iter().enumerate() {
        for &rate in &hz {
            // Exercise the bypass, single IMU and Switch-style three-subframe paths.
            let mut proc = motion_ms::Processor::default();
            let step = Duration::from_secs_f64(1. / f64::from(rate));
            let mut due = last_write_start.map_or_else(Instant::now, |last| last + step);
            let start = i + WARM + 1;
            let mut changed = 0;
            for k in 0..n + WARM {
                while let Some(pause) = due.checked_duration_since(Instant::now()) {
                    std::thread::sleep(pause);
                    if !no_catchup || pause.is_zero() {
                        break;
                    }
                }
                i += 1;
                let values = [
                    (i % 500) as i16 - 250,
                    (i % 777) as i16 - 388,
                    (i % 117) as i16 - 58,
                    32,
                    8170,
                    110,
                ];
                let mut subs = [values; 3];
                subs[0][0] += 31;
                subs[2][1] -= 19;
                let f = frame(i, values);
                times[i] = Instant::now();
                let decoded = decode(&f, &prior, &mut gyro).unwrap();
                let out = proc.process(
                    &f,
                    (variant == 2).then_some(&subs),
                    Some(1. / rate as f32),
                    variant != 0,
                );
                if passthrough {
                    assert_eq!(out, f, "direct mode must preserve all six axes and controls");
                }
                let active = out[13..19] != [0; 6] || out != expected[i - 1];
                assert!(active);
                let ready = Instant::now();
                pipe.write_all(&out).unwrap();
                writes[i] = ready.elapsed().as_nanos() as u64;
                pretimes[i] = ready.duration_since(times[i]).as_nanos() as u64;
                wake[i] = times[i].saturating_duration_since(due).as_nanos() as u64;
                expected[i] = out;
                if out[13..25] != f[13..25] && k >= WARM {
                    changed += 1;
                }
                prior = decoded.buttons;
                if no_catchup {
                    // Space the next input from the actual start of this write,
                    // including after a late wakeup or a change of test rate.
                    assert!(times[i] >= due, "early replay input at frame {i}");
                    last_write_start = Some(ready);
                    due = ready + step;
                } else {
                    due = (due + step).max(Instant::now());
                }
            }
            assert_eq!(changed > 0, !passthrough && variant != 0, "unexpected IMU processing");
            jobs.push((*label, rate, start, i, changed));
        }
    }
    let (_host, rx, duplicates) = reader.join().unwrap();
    drop(pipe);
    let mut tail = String::new();
    output.read_to_string(&mut tail).unwrap();
    assert!(child.wait().unwrap().success(), "{tail}");
    let mut results = vec![];
    let us = |v: u64| v as f64 / 1000.;
    let write_at = |id: usize| times[id] + Duration::from_nanos(pretimes[id]);
    let write_gap_us = |id: usize| us((write_at(id) - write_at(id - 1)).as_nanos() as u64);
    for (mode, rate, lo, hi, changed) in jobs {
        let mut lat = vec![];
        let mut spacing = vec![];
        let mut submit_lag = vec![];
        let mut after_ready = vec![];
        let mut worst = 0;
        let mut slowest = Value::Null;
        let mut skipped = 0usize;
        let mut max_skipped = 0;
        let mut pulses = vec![];
        let mut pulse_loss = 0usize;
        let mut lost_pulse_details = vec![];
        let mut edge_loss = 0;
        let mut edges = vec![];
        for id in lo..=hi {
            let gap = times[id].duration_since(times[id - 1]).as_nanos() as u64;
            spacing.push(gap);
            if let Some((requested, t, b)) = rx[id] {
                skipped = 0;
                check_report(&b, &expected[id]);
                let dt = t.checked_duration_since(times[id]).unwrap().as_nanos() as u64;
                lat.push(dt);
                let host_lag = requested.saturating_duration_since(times[id]).as_nanos() as u64;
                submit_lag.push(host_lag);
                let tail = dt.saturating_sub(pretimes[id]);
                after_ready.push(tail);
                if dt > worst {
                    worst = dt;
                    slowest = json!({
                        "frame":id-lo+1,"total_us":us(dt),"input_spacing_us":us(gap),
                        "sender_late_us":us(wake[id]),"preprocess_us":us(pretimes[id]),
                        "pipe_write_us":us(writes[id]),"host_submit_lag_us":us(host_lag),
                        "ready_to_read_us":us(tail)
                    });
                }
                if id % 8 == 3 {
                    pulses.push(dt);
                }
            } else {
                skipped += 1;
                max_skipped = max_skipped.max(skipped);
                if id % 8 == 3 {
                    pulse_loss += 1;
                    if lost_pulse_details.len() < MAX_PULSE_DETAILS {
                        // Bound runs to this measured job. Signed offsets refer to
                        // the missing input, using the nearest distinct reports.
                        let prev = id - skipped;
                        let next = (id + 1..=hi).find(|&j| rx[j].is_some());
                        let offset = |at: Instant| {
                            if at >= times[id] {
                                us((at - times[id]).as_nanos() as u64)
                            } else {
                                -us((times[id] - at).as_nanos() as u64)
                            }
                        };
                        lost_pulse_details.push(json!({
                            "frame":id-lo+1,"report_id":id,
                            "input_spacing_us":us(gap),
                            "next_input_spacing_us":(id < hi).then(|| offset(times[id+1])),
                            "write_spacing_us":write_gap_us(id),
                            "next_write_spacing_us":(id < hi).then(|| write_gap_us(id+1)),
                            "sender_late_us":us(wake[id]),"preprocess_us":us(pretimes[id]),
                            "pipe_write_us":us(writes[id]),
                            "skipped_run":next.unwrap_or(hi+1)-prev-1,"skipped_position":skipped,
                            "previous_read_offset_us":(prev >= lo).then(|| offset(rx[prev].unwrap().1)),
                            "next_request_offset_us":next.map(|j| offset(rx[j].unwrap().0)),
                            "next_read_offset_us":next.map(|j| offset(rx[j].unwrap().1))
                        }));
                    }
                }
            }
            if id % 8 == 0 && id + 7 <= hi {
                if let Some((_, t, _)) = rx[id..id + 8].iter().flatten().next() {
                    edges.push(t.checked_duration_since(times[id]).unwrap().as_nanos() as u64);
                } else {
                    edge_loss += 1;
                }
            }
        }
        assert!(!lat.is_empty());
        let actual = n as f64 / times[hi].duration_since(times[lo - 1]).as_secs_f64();
        // Pipe writes and host requests overlap other work. Do not add
        // their percentiles or subtract independently aggregated times.
        let result = json!({
            "mode":mode,"target_hz":rate,"actual_hz":(actual*100.).round()/100.,
            "sent":n,"coalesced":n-lat.len(),"max_skipped_run":max_skipped,
            "changed_imu":changed,"latency":stats(lat),"slowest":slowest,
            "preprocess":stats(pretimes[lo..=hi].to_vec()),
            "min_input_spacing_us":us(*spacing.iter().min().unwrap()),
            "input_spacing":stats(spacing),"sender_late":stats(wake[lo..=hi].to_vec()),
            "pipe_write":stats(writes[lo..=hi].to_vec()),
            "host_submit_lag":stats(submit_lag),"ready_to_read":stats(after_ready),
            "one_frame_pulses":stats(pulses),"lost_one_frame_pulses":pulse_loss,
            "lost_pulse_details":lost_pulse_details,
            "lost_pulses_omitted":pulse_loss-lost_pulse_details.len(),
            "lost_transitions":edge_loss,"transitions":stats(edges)
        });
        println!(
            "{} {} Hz: {} us p99, {} over 2 ms, {} missed",
            mode,
            rate,
            result["latency"]["p99_us"],
            result["latency"]["over_2ms"],
            result["coalesced"]
        );
        results.push(result);
    }
    let summary = json!({"version":2,"window":"synthetic normalized frame before Rust decode & motion processing -> USB/IP IN response read, simulated host","warmup_per_rate":WARM,"repeated_reports_including_warmup":duplicates,"no_catchup":no_catchup,"results":results});
    let result = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(env::var_os("SISR_QA_REPLAY_RESULT").unwrap())
        .unwrap();
    serde_json::to_writer_pretty(result, &summary).unwrap();
}

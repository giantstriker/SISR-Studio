use super::{OUTPUT_PRODUCTS, usb_transport::encode_ns2_hd_rumble};
use std::{io::Write, time::Duration};

// The virtual Pro 1 decoder treats amplitude indices as linear percentages.
// Keep probes in its own format so the returned test pattern still matches.
fn switch_probe_bands(dst: &mut [u8], l: u8, r: u8) {
    let amp = |x: u8| (((u16::from(x) * 100 + 127) / 255) as u8).max(u8::from(x != 0));
    let a = amp(l);
    dst.copy_from_slice(&[
        0,
        1,
        0x40 | ((a & 1) << 7),
        0x40 + (a >> 1),
        0,
        1 | (amp(r) << 1),
        0x40,
        0x40,
    ]);
}

#[test]
fn virtual_switch_preserves_nonzero_motors_and_matches_the_probe() {
    let mut bands = [0; 8];
    for large in 0..=255 {
        let small = 255 - large;
        switch_probe_bands(&mut bands, large, small);
        // Same percentage indices and rounding as the relay's pro1Motors.
        let low = 2 * (bands[3] - 0x40) + (bands[2] >> 7);
        let high = bands[5] >> 1;
        for (value, index) in [(large, low), (small, high)] {
            assert_eq!(index == 0, value == 0);
            let decoded = ((u16::from(index) * 255 + 50) / 100) as u8;
            assert!(decoded.abs_diff(value) <= 2);
        }
    }
}

// Physical Switch Pro HD rumble has three logarithmic amplitude ranges.
// At 8-bit precision the breakpoints below reproduce the bundled SDL
// amplitude table, including the hardware's neutral and maximum values.
fn switch_amplitude(v: u8) -> u8 {
    let a = u32::from(v) * 257;
    let index = match a {
        0 => return 0,
        1..=514 => return 1,
        515..=7372 => 15.0 + 4.0 * (a as f64 / 7372.0).log2(),
        7373..=14744 => 15.0 + 16.0 * (a as f64 / 7372.0).log2(),
        _ => 31.0 + 32.0 * (a as f64 / 14744.0).log2(),
    };
    index.ceil().clamp(2.0, 100.0) as u8
}

pub(super) fn switch_bands(dst: &mut [u8], l: u8, r: u8) {
    const OFF: [u8; 4] = [0, 1, 0x40, 0x40];
    let low = switch_amplitude(l);
    let high = switch_amplitude(r);
    let left = if low == 0 { OFF } else {
        [0x74, 0, 0x3d | ((low & 1) << 7), 0x40 + (low >> 1)]
    };
    let right = if high == 0 { OFF } else {
        [0x74, high << 1, 0x3d, 0x40]
    };
    dst[..4].copy_from_slice(&left);
    dst[4..].copy_from_slice(&right);
}

#[test]
fn physical_switch_preserves_weak_pulses_independent_sides_and_neutral() {
    let mut previous = 0;
    for v in 0..=255 {
        let code = switch_amplitude(v);
        assert!(code >= previous && code <= 100);
        assert_eq!(code == 0, v == 0);
        previous = code;
    }
    assert_eq!(switch_amplitude(128), 69);
    assert_eq!(switch_amplitude(255), 100);
    let mut b = [0u8; 8];
    switch_bands(&mut b, 1, 0);
    assert_eq!(b, [0x74, 0, 0xbd, 0x40, 0, 1, 0x40, 0x40]);
    switch_bands(&mut b, 0, 255);
    assert_eq!(b, [0, 1, 0x40, 0x40, 0x74, 200, 0x3d, 0x40]);
    switch_bands(&mut b, 0, 0);
    assert_eq!(b, [0, 1, 0x40, 0x40, 0, 1, 0x40, 0x40]);
}

// A wired controller may report a different product ID through XInput.
// Only accept an alias if a fresh PnP snapshot accounts for every slot.
fn wired_slot(id: (u16,u16), slots: &[Option<(u16,u16)>;4],
              topology: Option<super::XInputTopology>) -> Option<u32> {
    let virtual_id = OUTPUT_PRODUCTS[0];
    let steam = 0x28de;
    // Steam can hide a physical 360 while leaving the identical USB/IP pad
    // visible. Even a single exact VID/PID match then proves nothing.
    if id.0 == steam || (id == virtual_id && !matches!(
        topology,
        Some(super::XInputTopology { physical: 1, usbip: 0, other: 0 })
    )) {
        return None;
    }
    let mut exact = slots.iter().enumerate().filter(|(_,v)| **v == Some(id));
    if let Some((i,_)) = exact.next() {
        return exact.next().is_none().then_some(i as u32);
    }
    let t = topology?;
    if t.physical != 1 || t.other != 0 || t.usbip > 1
        || slots.iter().flatten().count() != 1 + t.usbip
        || slots.iter().flatten().filter(|p| **p == virtual_id).count() != t.usbip {
        return None;
    }
    slots.iter().position(|p| p.is_some_and(|pair| {
        pair != virtual_id && pair.0 != steam && (pair.0 == id.0 || pair == (0,0))
    })).map(|i| i as u32)
}

// A slot may be renumbered or reused between an effect and its stop.
// Keep the reported identity, including any alias, for the entire burst.
#[derive(Clone, Default)]
pub(super) struct XInputBurst {
    target: Option<(u32, (u16, u16))>,
}

impl XInputBurst {
    fn write(
        &mut self,
        slot: u32,
        reported: (u16, u16),
        stop: bool,
        submit: impl FnOnce(u32) -> bool,
    ) -> bool {
        let target = (slot, reported);
        if self.target.is_some_and(|previous| previous != target) || !submit(slot) {
            return false;
        }
        self.target = (!stop).then_some(target);
        true
    }
}

// One-shot native output. Persistent writers retain their own XInputBurst.
pub(super) fn xbox(id: (u16, u16), l: u8, r: u8) -> bool {
    xbox_burst(id, l, r, &mut XInputBurst::default())
}

pub(super) fn xbox_burst(id: (u16, u16), l: u8, r: u8, burst: &mut XInputBurst) -> bool {
    type Caps = unsafe extern "system" fn(u32, u32, u32, *mut u32) -> u32;
    type Set = unsafe extern "system" fn(u32, *const u16) -> u32;
    if id == OUTPUT_PRODUCTS[0]
        && super::windows_release_candidates(1).is_none_or(|v| v.contains(&0))
    {
        return false;
    }
    unsafe {
        // Keep XInput loaded through the whole burst, including stop.
        static XINPUT: std::sync::OnceLock<Option<libloading::os::windows::Library>> = std::sync::OnceLock::new();
        let Some(lib) = XINPUT.get_or_init(|| {
            libloading::os::windows::Library::load_with_flags("xinput1_4.dll", 0x800).ok()
        }) else { return false; };
        let Ok(caps) = lib.get_ordinal::<Caps>(108) else {
            return false;
        };
        let Ok(set) = lib.get::<Set>(b"XInputSetState") else {
            return false;
        };
        let slots: [Option<(u16,u16)>;4] = std::array::from_fn(|slot| {
            let mut info = [0u32; 16];
            (caps(1, slot as u32, 0, info.as_mut_ptr()) == 0)
                .then_some((info[5] as u16, (info[5] >> 16) as u16))
        });
        let topology = super::xinput_topology().map(|(_, t)| t);
        let Some(slot) = wired_slot(id, &slots, topology) else { return false; };
        let Some(reported) = slots[slot as usize] else { return false; };
        burst.write(slot, reported, (l, r) == (0, 0), |slot| {
            set(slot, [l as u16 * 257, r as u16 * 257].as_ptr()) == 0
        })
    }
}
fn report(model: i32, l: u8, r: u8, seq: u8) -> Vec<u8> {
    match model {
        1 => vec![5, 1, 0, 0, r, l],
        3 | 4 => {
            let mut b = vec![0; 40];
            b[..5].copy_from_slice(&[2, 3, 0, r, l]);
            b[39] = 4;
            b
        }
        5 => {
            let mut b = vec![0; 10];
            b[0] = 16;
            b[1] = seq;
            switch_probe_bands(&mut b[2..], l, r);
            b
        }
        2 => {
            let mut b = vec![0; 23];
            b[0] = 2;
            let side = encode_ns2_hd_rumble(seq, l, r);
            b[1..7].copy_from_slice(&side);
            b[17..23].copy_from_slice(&side);
            b
        }
        _ => vec![],
    }
}

fn open_output(model: i32) -> Option<(std::fs::File, usize)> {
    let id = *OUTPUT_PRODUCTS.get(model as usize)?;
    let mut candidates = super::checked_interfaces(std::ptr::null())?
        .into_iter()
        .filter_map(|path| {
            let node = super::interface_id(&path)?;
            if super::product(&node) != Some(id)
                || !matches!(super::preview_origin(&path), super::Origin::UsbIp(_))
            {
                return None;
            }
            let (parents, bus) = super::ancestry(&node)?;
            if !bus
                || !parents
                    .iter()
                    .any(|p| super::output_device(p) == Some(model))
            {
                return None;
            }
            let f = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(path)
                .ok()?;
            let size = super::native_hid::output_size(&f)?;
            Some((f, size))
        });
    let first = candidates.next()?;
    candidates.next().is_none().then_some(first)
}

// Keep pulse, retry and stop on one verified USB/IP controller. XUSB writes
// can complete before the relay is listening, so a write receipt alone is
// insufficient. The mixer still requires an actual returned pulse and stop.
fn xbox_probe(
    (large, small): (u8, u8),
    returned: &std::sync::atomic::AtomicBool,
    mut send: impl FnMut(u8, u8) -> bool,
    mut wait: impl FnMut(Duration),
) -> Result<(), &'static str> {
    let direct = send(large, small);
    wait(Duration::from_millis(if direct { 210 } else { 30 }));
    let retry = !direct || !returned.load(std::sync::atomic::Ordering::Acquire);
    // Change one step on each active motor so the driver sees a new state.
    // Probe::matches allows two steps of rounding. A silent side stays off.
    let alternate = |v: u8| match v {
        0 => 0,
        1 => 2,
        _ => v - 1,
    };
    let resent = retry && send(alternate(large), alternate(small));
    if direct || resent {
        wait(Duration::from_millis(if direct { 210 } else { 420 }));
    }
    // A failed write may still have reached the controller.
    if !send(0, 0) {
        wait(Duration::from_millis(30));
        if !send(0, 0) {
            return Err("虚拟手柄停振写入失败");
        }
    }
    if direct || resent {
        Ok(())
    } else {
        Err("虚拟手柄振动报告写入失败")
    }
}

pub(crate) fn probe(
    model: i32,
    (l, r): (u8, u8),
    returned: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> std::sync::mpsc::Receiver<Result<(), &'static str>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        if super::windows_outputs().as_deref() != Some(&[model]) {
            let _ = tx.send(Err("当前虚拟手柄型号不匹配或设备不唯一"));
            return;
        }
        if model == 0 {
            // The USB device may be present before xusb22 publishes its
            // interface. Never substitute a physical or Steam XInput slot.
            let mut output = super::xbox_motors::virtual_output();
            for _ in 0..3 {
                if output.is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(60));
                if super::windows_outputs().as_deref() != Some(&[0]) {
                    break;
                }
                output = super::xbox_motors::virtual_output();
            }
            let result = match output {
                Some(file) => xbox_probe(
                    (l, r),
                    &returned,
                    |a, b| super::xbox_motors::write(&file, a, b),
                    std::thread::sleep,
                ),
                None => Err("虚拟手柄振动报告写入失败"),
            };
            let _ = tx.send(result);
            return;
        }
        let mut output = open_output(model);
        let send = |output: &mut Option<(std::fs::File, usize)>, a, b, seq, control: bool| {
            let Some((f, n)) = output else { return false };
            let mut data = report(model, a, b, seq);
            if data.is_empty() || data.len() > *n {
                return false;
            }
            data.resize(*n, 0);
            if control {
                super::native_hid::control_output(f, &data)
            } else {
                f.write(&data).ok() == Some(*n)
            }
        };
        if output.is_none() {
            let _ = tx.send(Err("未能打开虚拟手柄 HID 输出接口"));
            return;
        }
        let retry = matches!(model, 2..=4);
        let direct = send(&mut output, l, r, 1, false);
        if direct {
            std::thread::sleep(Duration::from_millis(210));
        }
        // A completed Windows write does not prove that the emulator
        // decoded the packet. Retry only on the same open HID handle.
        let control = retry
            && (!direct || !returned.load(std::sync::atomic::Ordering::Acquire))
            && send(&mut output, l, r, 2, true);
        if !direct && !control {
            let _ = tx.send(Err("虚拟手柄振动报告写入失败"));
            return;
        }
        std::thread::sleep(Duration::from_millis(if direct { 210 } else { 420 }));
        let ok =
            send(&mut output, 0, 0, 3, control) || (retry && send(&mut output, 0, 0, 4, !control));
        let _ = tx.send(if ok {
            Ok(())
        } else {
            Err("虚拟手柄停振写入失败")
        });
    });
    rx
}
#[test]
fn xbox_probe_retries_only_missing_feedback_and_keeps_disabled_motors_off() {
    use std::sync::atomic::{AtomicBool, Ordering};
    for pattern in [(130, 0), (0, 102), (130, 102)] {
        for acknowledged in [true, false] {
            let returned = AtomicBool::new(false);
            let mut writes = Vec::new();
            let mut elapsed = Duration::ZERO;
            let result = xbox_probe(
                pattern,
                &returned,
                |a, b| {
                    writes.push((a, b));
                    true
                },
                |delay| {
                    elapsed += delay;
                    returned.store(acknowledged, Ordering::Release);
                },
            );
            assert_eq!(result, Ok(()));
            assert_eq!(elapsed, Duration::from_millis(420));
            assert_eq!(writes[0], pattern);
            assert_eq!(writes.last(), Some(&(0, 0)));
            assert_eq!(writes.len(), if acknowledged { 2 } else { 3 });
            if !acknowledged {
                assert_eq!(writes[1], (pattern.0.saturating_sub(1), pattern.1.saturating_sub(1)));
            }
        }
    }
}

#[test]
fn xbox_probe_retries_failed_pulse_and_stop_on_the_bound_writer() {
    let returned = std::sync::atomic::AtomicBool::new(false);
    for (replies, expected) in [
        ([false, true, false, true], Ok(())),
        ([true, true, false, false], Err("虚拟手柄停振写入失败")),
        ([false, false, false, true], Err("虚拟手柄振动报告写入失败")),
    ] {
        let mut writes = Vec::new();
        let mut elapsed = Duration::ZERO;
        let result = xbox_probe(
            (130, 102),
            &returned,
            |a, b| {
                writes.push((a, b));
                replies[writes.len() - 1]
            },
            |delay| elapsed += delay,
        );
        assert_eq!(result, expected);
        assert_eq!(writes, [(130, 102), (129, 101), (0, 0), (0, 0)]);
        assert!(elapsed <= Duration::from_millis(480));
    }
}

#[test]
fn virtual_reports_and_stops() {
    assert_eq!(report(1, 130, 102, 1), [5, 1, 0, 0, 102, 130]);
    for m in [3, 4] {
        assert_eq!(&report(m, 130, 102, 1)[..5], &[2, 3, 0, 102, 130]);
    }
    assert_eq!(
        &report(5, 130, 102, 1)[2..],
        &[0, 1, 192, 89, 0, 81, 64, 64]
    );
    assert_eq!(&report(5, 0, 0, 2)[2..], &[0, 1, 64, 64, 0, 1, 64, 64]);
    assert_eq!(
        &report(2, 130, 102, 1)[1..7],
        &encode_ns2_hd_rumble(1, 130, 102)
    );
}

#[test]
fn xbox_routes_separate_physical_virtual_and_steam_slots() {
    let physical = (0x045e,0x0b12);
    let alias = Some((0x045e,0x02ff));
    let virtual_id = OUTPUT_PRODUCTS[0];
    let topology = Some(super::XInputTopology { physical:1, usbip:1, other:0 });
    let slots = [Some(virtual_id),None,alias,None];
    assert_eq!(wired_slot(physical,&slots,topology),Some(2));
    assert_eq!(wired_slot(virtual_id,&slots,None),None);
    assert_eq!(wired_slot(virtual_id,&slots,topology),None);
    assert_eq!(wired_slot(physical,&slots,None),None);
    assert_eq!(wired_slot(physical,&[Some(virtual_id),Some((0x28de,0x11ff)),None,None],topology),None);
    assert_eq!(wired_slot(physical,&[None,Some(physical),None,Some(physical)],topology),None);
    assert_eq!(wired_slot(physical,&[None,None,Some(physical),None],None),Some(2));
}

#[test]
fn exact_360_fallback_requires_a_fresh_unambiguous_physical_topology() {
    use super::XInputTopology as T;
    let id = OUTPUT_PRODUCTS[0];
    let single = [None, Some(id), None, None];
    let only_physical = T { physical: 1, usbip: 0, other: 0 };
    assert_eq!(wired_slot(id, &single, Some(only_physical)), Some(1));
    for topology in [
        None, // Absent or expired PnP snapshot.
        Some(T { physical: 0, usbip: 1, other: 0 }),
        Some(T { usbip: 1, ..only_physical }), // Real pad hidden by Steam.
        Some(T { physical: 2, ..only_physical }),
        Some(T { other: 1, ..only_physical }),
    ] {
        assert_eq!(wired_slot(id, &single, topology), None);
    }
    let steam = (0x28de, 0x11ff);
    let clone = (0x4131, 0x3519);
    let mixed = Some(T { usbip: 1, ..only_physical });
    assert_eq!(wired_slot(clone, &[Some(id), Some(steam), Some(clone), None], mixed), Some(2));
    assert_eq!(wired_slot(clone, &[Some(id), Some(steam), None, None], mixed), None);
    assert_eq!(wired_slot(steam, &[Some((0, 0)), None, None, None], Some(only_physical)), None);
}

#[test]
fn xinput_burst_pins_slot_and_reported_product_until_a_successful_stop() {
    let mut burst = XInputBurst::default();
    let alias = (0x045e, 0x02ff);
    let other = (0x045e, 0x0b12);
    let unexpected = |_: u32| -> bool { panic!("must not touch a replacement XInput endpoint") };
    assert!(!burst.write(0, other, false, |_| false)); // No pulse, no binding.
    assert!(burst.write(1, alias, false, |slot| slot == 1));
    assert!(burst.write(1, alias, false, |_| true));
    for stop in [false, true] {
        assert!(!burst.write(2, alias, stop, unexpected));
        assert!(!burst.write(1, other, stop, unexpected));
    }
    assert!(!burst.write(1, alias, true, |_| false));
    assert!(!burst.write(2, alias, true, unexpected));
    assert!(burst.write(1, alias, true, |_| true));
    assert!(burst.write(2, other, false, |slot| slot == 2));
}

use super::{OUTPUT_PRODUCTS, usb_transport::encode_ns2_hd_rumble};
use std::{io::Write, time::Duration};

pub(super) fn switch_bands(dst: &mut [u8], l: u8, r: u8) {
    let amp = |x: u8| ((u16::from(x) * 100 + 127) / 255) as u8;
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

// Fail closed on ambiguous XInput slots. Never assume controller zero.
pub(super) fn xbox(id: (u16, u16), l: u8, r: u8, virtual_pad: bool) -> bool {
    type Caps = unsafe extern "system" fn(u32, u32, u32, *mut u32) -> u32;
    type Set = unsafe extern "system" fn(u32, *const u16) -> u32;
    if !virtual_pad
        && id == OUTPUT_PRODUCTS[0]
        && super::windows_outputs().is_none_or(|v| v.contains(&0))
    {
        return false;
    }
    unsafe {
        let Ok(lib) = libloading::os::windows::Library::load_with_flags("xinput1_4.dll", 0x800)
        else {
            return false;
        };
        let Ok(caps) = lib.get_ordinal::<Caps>(108) else {
            return false;
        };
        let Ok(set) = lib.get::<Set>(b"XInputSetState") else {
            return false;
        };
        let mut slots = (0..4).filter(|&slot| {
            // XINPUT_CAPABILITIES_EX starts with 20 bytes of XINPUT_CAPABILITIES.
            let mut info = [0u32; 16];
            caps(1, slot, 0, info.as_mut_ptr()) == 0
                && (info[5] as u16, (info[5] >> 16) as u16) == id
        });
        let Some(slot) = slots.next() else {
            return false;
        };
        if slots.next().is_some() {
            return false;
        }
        set(slot, [l as u16 * 257, r as u16 * 257].as_ptr()) == 0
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
            switch_bands(&mut b[2..], l, r);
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
pub(crate) fn probe(
    model: i32,
    (l, r): (u8, u8),
    returned: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> std::sync::mpsc::Receiver<Result<(), &'static str>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut output = if model == 0 { None } else { open_output(model) };
        let send = |output: &mut Option<(std::fs::File, usize)>, a, b, seq, control: bool| {
            if model == 0 {
                return xbox(OUTPUT_PRODUCTS[0], a, b, true);
            }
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
        if super::windows_outputs().as_deref() != Some(&[model]) {
            let _ = tx.send(Err("当前虚拟手柄型号不匹配或设备不唯一"));
            return;
        }
        if model != 0 && output.is_none() {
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

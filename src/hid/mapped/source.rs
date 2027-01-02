//! The helper is a single-device process. Only the reader thread may
//! exchange its pipe, and only after the previous import has disappeared.
use super::*;
use crate::controller::Controller;
use std::sync::atomic::AtomicU8;

// Empty standby retains the last relay. The first physical reader always
// overrides that hint before it can publish even one non-neutral frame.
static PREFERRED: AtomicU8 = AtomicU8::new(Controller::Ds4 as u8);
static GENERATION: AtomicU64 = AtomicU64::new(0);

pub(super) fn preferred() -> Controller {
    Controller::ALL[PREFERRED.load(SeqCst) as usize]
}

pub(crate) fn source_controller() -> Option<Controller> {
    (source_bridge() && started()).then(preferred)
}

pub(crate) fn source_generation() -> u64 {
    GENERATION.load(SeqCst)
}

pub(in crate::hid) fn prime_source() -> bool {
    // The WinUSB transition needs to probe the HID identity before taking
    // the physical device. Never choose by enumeration order.
    if let Some(pads) = crate::hid::checked_pads()
        && let [(id, _)] = pads.as_slice()
        && let Some(kind) = crate::hid::native_hid::relay_hint(id)
    {
        PREFERRED.store(reader_model(kind) as u8, SeqCst);
        return matches!(kind, 2 | 3 | 4 | 10);
    }
    false
}

pub(super) fn publish(model: Controller, id: String) {
    PREFERRED.store(model as u8, SeqCst);
    *SOURCE_HID_ID.lock().unwrap_or_else(|e| e.into_inner()) = Some(id);
    GENERATION.fetch_add(1, SeqCst);
    ACTIVE.store(true, SeqCst);
}

fn reader_model(kind: u8) -> Controller {
    // The generic HID reader has no model-specific protocol. Preserve its
    // previous compatibility path instead of guessing an Xbox identity.
    if crate::guide_relay::eligible(kind) { Controller::Edge }
    else if kind == 10 { Controller::Xbox }
    else { Controller::from_reader(kind).unwrap_or(Controller::Ds4) }
}

pub(in crate::hid) fn source_output(kind: Option<u8>) -> Res<Option<Stream>> {
    if !switcher::taking() || !source_bridge() || switcher::restoring() {
        return Err("中转已停止".into());
    }
    let model = kind.map(reader_model).unwrap_or_else(preferred);
    let before = (model == Controller::Xbox).then(crate::steam::relay_xbox::before_attach);
    let stream = Stream::new_source(model, Attachment::Reader)?;
    if let Some(snapshot) = before {
        crate::steam::relay_xbox::after_attach(snapshot);
    }
    Ok(Some(stream))
}

pub(in crate::hid) fn follow_reader(output: &mut Option<Stream>, kind: u8) -> Res<()> {
    let Some(previous) = output.as_ref().and_then(|s| s.raw_source) else {
        return Ok(());
    };
    rotate(output, previous, reader_model(kind), release_result, || {
        source_output(Some(kind))
    })
}

// Stream::drop closes the pipe, attempts a final neutral report and waits
// for the USB import to disappear. A failed release blocks the next model.
fn rotate<T>(
    output: &mut Option<T>,
    previous: Controller,
    next: Controller,
    release: impl FnOnce() -> Res<()>,
    attach: impl FnOnce() -> Res<Option<T>>,
) -> Res<()> {
    if previous == next {
        return Ok(());
    }
    drop(output.take());
    release()?;
    *output = attach()?;
    Ok(())
}

pub(super) fn valid_id(id: &str) -> Option<Controller> {
    if id.len() > 199
        || !id.is_ascii()
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'&' | b'-' | b'\\'))
    {
        return None;
    }
    let id = id.to_ascii_uppercase();
    let mut parts = id.split('\\');
    if parts.next()? != "HID" {
        return None;
    }
    let hw = parts.next()?;
    if parts.next()?.is_empty() || parts.next().is_some() {
        return None;
    }
    let (vid, pid) = crate::hid::product(&id)?;
    let base = format!("VID_{vid:04X}&PID_{pid:04X}");
    let suffix = hw.strip_prefix(&base)?;
    if !suffix.is_empty() && !suffix.starts_with('&') {
        return None;
    }
    Controller::ALL
        .into_iter()
        .find(|p| p.product() == (vid, pid))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cross_model_reattachment_never_overlaps_or_reuses_a_failed_pipe() {
        use std::cell::Cell;
        struct Active<'a>(&'a Cell<bool>);
        impl Drop for Active<'_> {
            fn drop(&mut self) {
                assert!(self.0.replace(false));
            }
        }
        let live = Cell::new(true);
        let mut current = Some(Active(&live));
        let mut prior = Controller::Ds4;
        let count = Cell::new(0);
        for _ in 0..1000 {
            for model in Controller::ALL {
                rotate(
                    &mut current,
                    prior,
                    model,
                    || {
                        assert!(!live.get());
                        count.set(count.get() + 1);
                        Ok(())
                    },
                    || {
                        assert!(!live.replace(true));
                        Ok(Some(Active(&live)))
                    },
                )
                .unwrap();
                prior = model;
                rotate(
                    &mut current,
                    model,
                    model,
                    || panic!("same pad released"),
                    || panic!("same pad changed"),
                )
                .unwrap();
                assert!(current.is_some() && live.get());
            }
        }
        assert_eq!(count.get(), 6000);
        assert!(
            rotate(
                &mut current,
                prior,
                Controller::Ds4,
                || Err("busy".into()),
                || panic!("attached over a failed release")
            )
            .is_err()
        );
        assert!(current.is_none() && !live.get());
        live.set(true);
        current = Some(Active(&live));
        assert!(
            rotate(
                &mut current,
                prior,
                Controller::Ds4,
                || Ok(()),
                || Err("cancelled".into())
            )
            .is_err()
        );
        assert!(current.is_none() && !live.get());
    }
    #[test]
    fn xbox_probe_and_standby_match_the_active_reader() {
        for (id, kind) in [
            (r"HID\VID_4131&PID_3519&IG_02\DEV", 3),
            (r"hid\vid_4131&pid_3519&ig_01\dev", 3),
            (r"HID\VID_045E&PID_028E&IG_00\DEV", 3),
            (r"HID\VID_045E&PID_0B12&IG_04\DEV", 4),
            (r"HID\VID_045E&PID_0B00&IG_00\DEV", 10),
            (r"HID\VID_045E&PID_02E3&IG_01\DEV", 10),
        ] {
            assert_eq!(crate::hid::native_hid::relay_hint(id).map(reader_model), Some(reader_model(kind)));
        }
        assert_eq!(reader_model(3), Controller::Edge);
        assert_eq!(reader_model(10), Controller::Xbox);
        assert_eq!(crate::hid::native_hid::relay_hint(r"HID\VID_4131&PID_3519&MI_02\DEV"),None);
    }
    #[test]
    fn every_reader_selects_a_distinct_verified_interface_before_any_output() {
        for (kind, arg, id) in [
            (1, "--source-ds4", r"HID\VID_054C&PID_09CC\1&STAR&0"),
            (6, "--source-ds", r"HID\VID_054C&PID_0CE6&MI_03\2&TEST&0"),
            (7, "--source-edge", r"HID\VID_054C&PID_0DF2\3"),
            (9, "--source-xbox", r"HID\VID_045E&PID_028E&IG_00\4"),
            (2, "--source-ns", r"HID\VID_057E&PID_2009\5"),
            (8, "--source-ns2", r"HID\VID_057E&PID_2069&MI_00\6"),
        ] {
            let model = Controller::from_reader(kind).unwrap();
            assert_eq!(reader_model(kind), if matches!(kind,7|8) {model} else {Controller::Edge});
            assert_eq!(model.relay_arg(), arg);
            assert_eq!(valid_id(id), Some(model));
            assert_eq!(valid_id(&id.to_lowercase()), Some(model));
        }
        for id in [
            r"HID\VID_054C&PID_09CC0\X",
            r"USB\VID_054C&PID_09CC\X",
            r"HID\VID_054C&PID_09CC\",
            r"HID\VID_045E&PID_028E\A\X",
            "HID\\VID_054C&PID_09CC\\A\"A",
            r"HID\VID_054C&PID_ffff\X",
        ] {
            assert!(valid_id(id).is_none(), "{id}");
        }
    }
}

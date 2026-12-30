use super::*;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Readback {
    pub id: u32,
    pub model: i32,
    pub keys: [bool; 18],
    pub pulses: events::Pulses,
    pub extra: u32,
    pub xy: [f32; 4],
}

impl Pads {
    fn read_sdl(&self, id: u32, p: Pad, model: i32) -> Option<Readback> {
        unsafe {
            if !(self.connected)(p) || (self.instance)(p) != id {
                return None;
            }
            let mut keys = [false; 18];
            for (i, k) in keys[..15].iter_mut().enumerate() {
                *k = (self.button)(p, i as i32);
            }
            keys[15] = (self.axis)(p, 4) > 8000;
            keys[16] = (self.axis)(p, 5) > 8000;
            keys[17] = match model {
                2 | 4 | 5 => (self.button)(p, TOUCH_BUTTON),
                1 | 3 | 6 => (self.button)(p, 15), // Xbox Share / Switch Capture
                _ => false,
            };
            let mode = crate::signal_row::virtual_mode(model, -1);
            let bits = (15..=21).fold(0u32, |bits, i| bits | (u32::from((self.button)(p, i)) << i));
            Some(Readback {
                id,
                pulses: events::Pulses::from_buttons(self.events.for_id(id), mode, false),
                extra: events::Pulses::from_buttons(bits, mode, false).extra,
                model,
                keys,
                xy: stick::positions(std::array::from_fn(|i| (self.axis)(p, i as i32))),
            })
        }
    }

    // Match the verified endpoint to an exact model. A stale DS4 must not be
    // presented as a newly selected Edge, even within the same family.
    pub fn output_preview(&self, expected: i32) -> Option<Readback> {
        if self.output.model() == Some(expected)
            && let Some((id, keys, xy)) = self.output.state()
        {
            return Some(Readback {
                id,
                model: expected,
                pulses: Default::default(),
                extra: 0,
                keys,
                xy,
            });
        }
        let (id, p, _) = self.display_only?;
        let model = self.display_model.filter(|m| *m == expected)?;
        self.read_sdl(id, p, model)
    }

    // In native Steam game mode there is no Studio USB controller. Only use
    // an actual Steam-owned SDL slot, never the editor's selected skin, an
    // arbitrary XInput slot, or the physical controller's unmodified state.
    pub fn steam_preview(&self) -> Option<Readback> {
        let mut found = None;
        for dev in &self.devices {
            let p = dev.handle;
            let model = unsafe {
                if !(self.connected)(p) || (self.instance)(p) != dev.id || (self.is_virtual)(dev.id)
                {
                    continue;
                }
                let path = (self.path)(p);
                let path = if path.is_null() {
                    ""
                } else {
                    CStr::from_ptr(path).to_str().ok()?
                };
                let serial = (self.serial)(p);
                let serial = if serial.is_null() {
                    ""
                } else {
                    CStr::from_ptr(serial).to_str().ok()?
                };
                if !steam_slot(
                    path,
                    (self.steam_handle)(p),
                    (self.vendor)(p),
                    (self.product)(p),
                ) || is_gih_source(path, serial)
                    || studio_model(serial).is_some()
                    || (is_virtual_bus_path(path)
                        && !steam_pipe(path)
                        && (self.steam_handle)(p) == 0)
                {
                    continue;
                }
                let Some(model) = steam_model(
                    path,
                    (self.vendor)(p),
                    (self.product)(p),
                    (self.real_type)(p),
                ) else {
                    continue;
                };
                model
            };
            if found.is_some() {
                return None;
            }
            found = self.read_sdl(dev.id, p, model);
        }
        found
    }
}

// Only called after route_output established the USB/IP origin or verified
// serial. A short serial alone is never sufficient to classify a controller.
pub(super) fn endpoint_model(kind: i32, serial: &str, product: u16) -> Option<i32> {
    studio_model(serial).or(match (kind, product) {
        (0, _) => Some(1),
        (2, 0x2009) => Some(6),
        (2, 0x2069) => Some(3),
        _ => None,
    })
}
pub(super) fn switch_descriptor(serial: &str) -> bool {
    let s = serial.trim().as_bytes();
    s.is_empty()
        || matches!(s,[b'0',v] if v.is_ascii_hexdigit())
        || serial.trim().eq_ignore_ascii_case("98-b6-e9-05-7e-09")
}

fn steam_model(path: &str, vendor: u16, product: u16, actual: i32) -> Option<i32> {
    // Steam metadata describes the original controller. Its emulated
    // Xbox endpoint keeps Xbox labels even when backed by a PS/NS pad.
    if matches!((vendor, product), (0x045e, 0x028e) | (0x28de, 0x11ff))
        || (steam_pipe(path)
            && path
                .to_ascii_lowercase()
                .contains("hid#vid_045e&pid_028e&ig_"))
    {
        return Some(1);
    }
    match actual {
        2 | 3 => Some(1),
        4 | 5 => Some(2),
        6 if product == 0x0df2 => Some(5),
        6 => Some(4),
        7 if product == 0x2069 => Some(3),
        7..=10 => Some(6),
        _ => None,
    }
}
pub(super) fn steam_pipe(path: &str) -> bool {
    path.get(..9)
        .is_some_and(|s| s.eq_ignore_ascii_case(r"\\.\pipe\"))
}
pub(super) fn steam_slot(path: &str, handle: u64, vendor: u16, product: u16) -> bool {
    handle != 0
        || (vendor, product) == (0x28de, 0x11ff)
        || (steam_pipe(path)
            && path
                .to_ascii_lowercase()
                .contains("hid#vid_045e&pid_028e&ig_"))
}
pub(super) fn anonymous_slot(path: &str) -> bool {
    path.is_empty()
        || path
            .get(..7)
            .is_some_and(|p| p.eq_ignore_ascii_case("xinput#"))
        || (path.len() == 64 && path.bytes().all(|b| b.is_ascii_hexdigit()))
}

// An SDL instance ID survives a USB/IP output being added. Preserve a
// previously proven physical slot only while that same ID and PnP device
// remain present. Never guess which of two anonymous slots is physical.
pub(super) fn xinput_source(
    topology: Option<crate::hid::XInputTopology>,
    stale: bool,
    verified: bool,
    slots: usize,
) -> (bool, bool) {
    let Some(t) = topology else {
        return (false, verified);
    };
    let kept = verified && t.physical == 1 && t.other == 0;
    let certain = t.usbip == 0 && t.physical == 1 && t.other == 0 && slots == 1 && !stale;
    let native = kept || certain;
    (
        native || (!stale && t.usbip == 0 && t.other == 0 && t.physical >= slots && slots > 0),
        native,
    )
}

pub(super) fn physical_candidate(
    path: &str,
    steam: u64,
    virtual_slot: bool,
    output_xbox: bool,
) -> bool {
    // An unresolved HID interface may have a virtual parent (e.g. ViGEm).
    // Only an actual physical ancestry check can promote it on a later scan.
    if steam != 0
        || virtual_slot
        || is_virtual_bus_path(path)
        || crate::hid::interface_id(path).is_some()
    {
        return false;
    }
    !output_xbox || !anonymous_slot(path)
}

pub(crate) fn clear_source(w: &Studio) {
    w.set_shift_held(0);
    display_axes(w, [0; 4]);
    display_touch(w, Touch::default());
    w.set_pressed(ModelRc::from([false; stick::COUNT].as_slice()));
    w.set_gyro_available(false);
    w.set_physical_count(0);
    w.set_physical_model("".into());
    w.set_virtual_readback(false);
    w.set_virtual_model(0);
}

#[test]
fn xinput_rejects_steam_and_preserves_the_same_preexisting_physical_slot() {
    use crate::hid::XInputTopology as T;
    let pipe = r"\\.\pipe\HID#VID_045E&PID_028E&IG_00#test";
    assert!(steam_slot(pipe, 0, 0x045e, 0x028e));
    assert_eq!(steam_model(pipe, 0, 0, 6), Some(1));
    assert_eq!(steam_model("", 0x28de, 0x11ff, 7), Some(1));
    assert_eq!(steam_model("", 0x054c, 0x0df2, 6), Some(5));
    assert!(!physical_candidate(
        r"\\?\HID#VID_045E&PID_028E&IG_00#123#{GUID}",
        0,
        false,
        false
    ));
    assert!(steam_slot("", 0, 0x28de, 0x11ff));
    assert!(steam_slot("hid", 123, 0, 0));
    assert!(!physical_candidate(pipe, 0, false, false));
    assert!(!physical_candidate(&"a".repeat(64), 0, false, true));
    let mut t = T {
        physical: 1,
        ..Default::default()
    };
    assert!(!xinput_source(Some(t), true, false, 1).0);
    // A newer physical-only scan confirms a first anonymous ID even when
    // the requested output family is already Xbox.
    let (show, verified) = xinput_source(Some(t), false, false, 1);
    assert!(show && verified);
    t.usbip = 1;
    assert_eq!(xinput_source(Some(t), true, verified, 2), (true, true));
    assert_eq!(xinput_source(Some(t), true, false, 2), (false, false));
    assert_eq!(xinput_source(Some(t), false, false, 1), (false, false));
    t.physical = 0;
    assert_eq!(xinput_source(Some(t), true, verified, 1), (false, false));
    assert_eq!(xinput_source(None, true, false, 1), (false, false));
}

#[test]
fn short_nintendo_serial_needs_a_verified_bus_and_steam_slots_are_not_physical() {
    for (serial, product, model) in [
        ("98-b6-e9-05-7e-09", 0x2009, 6),
        ("0A", 0x2069, 3),
        ("", 0x2069, 3),
    ] {
        assert!(switch_descriptor(serial));
        assert_eq!(studio_model(serial), None);
        assert_eq!(endpoint_model(2, serial, product), Some(model));
        let d = OpenPad {
            id: 1,
            handle: std::ptr::null_mut(),
            physical: false,
            verified_slot: false,
            opened: Instant::now(),
            waiting_scan: false,
            physical_gyro: false,
            physical_fingers: None,
        };
        for origin in [
            Origin::Unknown,
            Origin::Physical,
            Origin::UsbIp(0),
            Origin::UsbIp(1),
            Origin::UsbIp(2),
        ] {
            let mut slot = None;
            assert_eq!(
                route_output(&mut slot, &d, origin, serial, 2, |_| panic!(
                    "unowned handle"
                )),
                origin == Origin::UsbIp(2) || (serial.is_empty() && origin == Origin::UsbIp(0))
            );
        }
    }
    assert!(!switch_descriptor("13"));
    assert!(!physical_candidate("XInput#1", 1, false, false));
    assert!(!physical_candidate("XInput#1", 0, false, true));
    assert!(!physical_candidate("", 0, false, true));
    assert!(physical_candidate("XInput#1", 0, false, false));
    assert!(physical_candidate("hid#vid_054c", 0, false, true));
}

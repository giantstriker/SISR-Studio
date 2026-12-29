//! Bind feedback to the XUSB interface on the selected HID collection's
//! own USB parent. Steam can present a different set of XInput slots to
//! each process. Do not infer physical identity from the player number.
use super::{Guid, Origin, ancestry, checked_paths, origin, product, wide};
use std::{
    fs::File,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    sync::Arc,
};
use windows_sys::Win32::System::IO::DeviceIoControl;

const XUSB: Guid = Guid {
    a: 0xec87f1e3,
    b: 0xc13b,
    c: 0x4100,
    d: [0xb5, 0xf7, 0x8b, 0x84, 0xd5, 0x42, 0x60, 0xcb],
};
const XUSB_SET_STATE: u32 = 0x8000_a010;

// A wired XUSB interface addresses its only controller as pad 0 regardless
// of the IG_nn name Windows assigned to its HID child. Wireless receivers
// expose several pads on one interface, so leave them on verified XInput.
fn wired_protocol(ids: &[u16]) -> bool {
    ids.split(|&c| c == 0)
        .filter(|id| !id.is_empty())
        .any(|id| {
            let id = String::from_utf16_lossy(id);
            id.eq_ignore_ascii_case(r"USB\Class_FF&SubClass_5D&Prot_01")
        })
}

fn wired_xusb22(instance: &[u16]) -> bool {
    let mut node = 0;
    let mut buf = [0u16; 1024];
    let mut size = std::mem::size_of_val(&buf) as u32;
    unsafe {
        if super::CM_Locate_DevNodeW(&mut node, instance.as_ptr(), 0) != 0
            || super::CM_Get_DevNode_Registry_PropertyW(
                node,
                5,
                std::ptr::null_mut(),
                buf.as_mut_ptr(),
                &mut size,
                0,
            ) != 0
            || !super::unwide(&buf).eq_ignore_ascii_case("xusb22")
        {
            return false;
        }
        size = std::mem::size_of_val(&buf) as u32;
        // CM_DRP_COMPATIBLEIDS is a UTF-16 MULTI_SZ, size is in bytes.
        super::CM_Get_DevNode_Registry_PropertyW(
            node,
            3,
            std::ptr::null_mut(),
            buf.as_mut_ptr(),
            &mut size,
            0,
        ) == 0
            && size % 2 == 0
            && buf.get(..size as usize / 2).is_some_and(wired_protocol)
    }
}

fn eligible(id: &str, parents: &[String], usbip: bool, target: Origin) -> bool {
    super::devices::xinput_collection(id)
        && matches!(target, Origin::Physical | Origin::UsbIp(0))
        && origin(id, parents, usbip) == target
}

fn open(id: &str, target: Origin) -> Option<File> {
    let (parents, usbip) = ancestry(id)?;
    if !eligible(id, &parents, usbip, target) {
        return None;
    }
    let mut found = None;
    for parent in &parents {
        if !parent.starts_with("USB\\VID_") || product(parent) != product(id) {
            continue;
        }
        let instance = wide(parent);
        if !wired_xusb22(&instance) {
            continue;
        }
        for path in checked_paths(XUSB, instance.as_ptr())? {
            if found.replace(path).is_some() {
                return None;
            }
        }
    }
    let file = File::options()
        .write(true)
        .share_mode(3)
        .open(found?)
        .ok()?;
    // A disconnect between enumeration and open must not switch the route.
    (ancestry(id)? == (parents, usbip)).then_some(file)
}

pub(super) fn virtual_output() -> Option<File> {
    let mut found = None;
    for path in super::checked_interfaces(std::ptr::null())? {
        let Some(id) = super::interface_id(&path) else {
            continue;
        };
        if product(&id) != Some(super::OUTPUT_PRODUCTS[0]) {
            continue;
        }
        let Some(file) = open(&id, Origin::UsbIp(0)) else {
            continue;
        };
        if found.replace(file).is_some() {
            return None;
        }
    }
    found
}

// xusb22 wired output: controller 0, LED unchanged, two independent
// motor amplitudes, vibration-only operation. No input or driver changes.
fn packet(large: u8, small: u8) -> [u8; 5] {
    [0, 0, large, small, 2]
}

pub(super) fn write(file: &File, large: u8, small: u8) -> bool {
    let data = packet(large, small);
    let mut size = 0;
    // Synchronous handle owned by the feedback worker. The buffer lives
    // through completion and the worker can cancel synchronous I/O on close.
    unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            XUSB_SET_STATE,
            data.as_ptr().cast(),
            data.len() as u32,
            std::ptr::null_mut(),
            0,
            &mut size,
            std::ptr::null_mut(),
        ) != 0
    }
}

#[derive(Clone)]
pub(super) struct Xbox {
    instance: Arc<str>,
    id: (u16, u16),
    endpoint: Option<Arc<File>>,
    fallback: super::motors::XInputBurst,
    active: bool,
}

impl Xbox {
    pub(super) fn new(instance: &str) -> Option<Self> {
        Some(Self {
            instance: instance.into(),
            id: product(instance)?,
            endpoint: None,
            fallback: Default::default(),
            active: false,
        })
    }

    pub(super) fn prepare(&mut self) {
        self.endpoint = open(&self.instance, Origin::Physical).map(Arc::new);
        #[cfg(test)]
        println!("wired XUSB endpoint bound: {}", self.endpoint.is_some());
    }

    pub(super) fn send(&mut self, large: u8, small: u8) -> bool {
        let stop = (large, small) == (0, 0);
        if stop && !self.active {
            return true;
        }
        if let Some(file) = &self.endpoint {
            if write(file, large, small) {
                self.active = !stop;
                return true;
            }
            // Never move a playing effect or its stop to a different pad.
            if self.active {
                return false;
            }
            self.endpoint = None;
        }
        // Other drivers and hardware keep the validated XInput path.
        let ok = super::motors::xbox_burst(self.id, large, small, &mut self.fallback);
        if ok {
            self.active = !stop;
        }
        ok
    }
}

#[test]
fn physical_and_virtual_xbox_with_same_product_do_not_share_a_route() {
    let id = r"HID\VID_045E&PID_028E&IG_00\1";
    let usb = vec![r"USB\VID_045E&PID_028E\1".into(), r"PCI\HOST".into()];
    let bus = vec![r"USB\VID_045E&PID_028E\2".into(), r"ROOT\USB\0000".into()];
    assert!(eligible(id, &usb, false, Origin::Physical));
    assert!(!eligible(id, &usb, false, Origin::UsbIp(0)));
    assert!(!eligible(id, &bus, true, Origin::Physical));
    assert!(eligible(id, &bus, true, Origin::UsbIp(0)));
    let relay = vec![r"USB\VID_045E&PID_028E\C1EA054CD4A1".into(), r"ROOT\USB\0000".into()];
    assert!(!eligible(id, &relay, true, Origin::UsbIp(0)));
    assert!(!eligible(id, &relay, true, Origin::Physical));
    assert!(!eligible(id, &bus, false, Origin::Physical));
    for bad in [
        "VID_28DE&PID_11FF&IG_00",
        "VID_4131&PID_3519&IG_0Z",
        "VID_4131&PID_3519",
    ] {
        assert!(!eligible(
            &format!(r"HID\{bad}\1"),
            &usb,
            false,
            Origin::Physical
        ));
    }
    assert_eq!(packet(130, 102), [0, 0, 130, 102, 2]);
    assert_eq!(packet(0, 0), [0, 0, 0, 0, 2]);
}

#[test]
fn renumbered_wired_controllers_can_share_the_machine_but_not_the_endpoint() {
    let usb = vec![
        r"USB\VID_4131&PID_3519&IG_01\8&1".into(),
        r"USB\VID_4131&PID_3519&MI_00\7&2".into(),
        r"PCI\HOST".into(),
    ];
    let bus = vec![
        r"USB\VID_045E&PID_028E&IG_02\3&2".into(),
        r"USB\VID_045E&PID_028E\296013F".into(),
        r"ROOT\USB\0000".into(),
    ];
    for n in [0, 1, 2, 3, 4, 15, 16, 255] {
        let real = format!(r"HID\VID_4131&PID_3519&IG_{n:02X}\9&19E0622D&0&0000");
        let output = format!(r"HID\VID_045E&PID_028E&IG_{n:02X}\4&194A535D&0&0000");
        assert!(eligible(&real, &usb, false, Origin::Physical));
        assert!(eligible(&output, &bus, true, Origin::UsbIp(0)));
        assert!(!eligible(&real, &usb, false, Origin::UsbIp(0)));
        assert!(!eligible(&output, &bus, true, Origin::Physical));
    }
    assert!(wired_protocol(&wide(
        "USB\\MS_COMP_XUSB10\0USB\\Class_ff&SubClass_5d&Prot_01\0"
    )));
    assert!(!wired_protocol(&wide(r"USB\Class_FF&SubClass_5D&Prot_81")));
    assert!(!wired_protocol(&wide(r"USB\Class_FF&SubClass_5D&Prot_010")));
}

#[test]
#[ignore = "Read-only inventory check for a wired Xbox and an active USB/IP Xbox"]
fn live_wired_xbox_endpoints() {
    let inventory = super::checked_pads().expect("physical inventory");
    let [(id, _)] = inventory.as_slice() else {
        panic!("expected one physical controller")
    };
    assert!(open(id, Origin::Physical).is_some(), "physical XUSB");
    assert!(open(id, Origin::UsbIp(0)).is_none());
    assert_eq!(super::windows_outputs(), Some(vec![0]));
    assert!(virtual_output().is_some(), "USB/IP XUSB");
    println!(
        "physical={} and USB/IP Xbox have separate wired endpoints",
        id.split('\\').nth(1).unwrap()
    );
}

//! Read-only labels for controller collections already selected by super::pads().
//! Use cached Plug and Play properties. No HID handles or device I/O are needed.
use super::{CM_Get_Device_IDW, CM_Get_Parent, CM_Locate_DevNodeW, Guid, unwide, wide};
use std::hash::{DefaultHasher, Hash, Hasher};

#[repr(C)]
struct PropertyKey {
    format: Guid,
    id: u32,
}

// DEVPKEY_Device_FriendlyName and DEVPKEY_Device_BusReportedDeviceDesc (devpkey.h).
const FRIENDLY: PropertyKey = PropertyKey {
    format: Guid {
        a: 0xa45c254e,
        b: 0xdf1c,
        c: 0x4efd,
        d: [0x80, 0x20, 0x67, 0xd1, 0x46, 0xa8, 0x50, 0xe0],
    },
    id: 14,
};
const PRODUCT: PropertyKey = PropertyKey {
    format: Guid {
        a: 0x540b947e,
        b: 0x8b40,
        c: 0x45bc,
        d: [0xa8, 0xa2, 0x6a, 0x0b, 0x89, 0x4c, 0xbd, 0xa2],
    },
    id: 4,
};

#[link(name = "cfgmgr32")]
unsafe extern "system" {
    fn CM_Get_DevNode_PropertyW(
        node: u32,
        key: *const PropertyKey,
        kind: *mut u32,
        buffer: *mut u8,
        size: *mut u32,
        flags: u32,
    ) -> u32;
}

fn property(node: u32, key: &PropertyKey) -> Option<String> {
    const DEVPROP_TYPE_STRING: u32 = 0x12;
    let mut buffer = [0u16; 512];
    let mut size = size_of_val(&buffer) as u32;
    let mut kind = 0;
    // The property size is in bytes, the receiving buffer is aligned for UTF-16.
    let status = unsafe {
        CM_Get_DevNode_PropertyW(
            node,
            key,
            &mut kind,
            buffer.as_mut_ptr().cast(),
            &mut size,
            0,
        )
    };
    if status != 0 || kind != DEVPROP_TYPE_STRING || size % 2 != 0 {
        return None;
    }
    Some(unwide(buffer.get(..size as usize / 2)?))
}

// Only inspect the hardware portion. Bluetooth VID&0002054C includes a source
// field before the 16-bit VID. Never parse an instance serial as hardware IDs.
pub(super) fn product_id(upper: &str) -> Option<(u16, u16)> {
    let hw = upper.split('\\').nth(1)?;
    let field = |key: &str| {
        let (prefix, tail) = hw.split_once(key)?;
        if !prefix.is_empty() && !prefix.ends_with(['&', '_']) {
            return None;
        }
        let (delimiter, digits) = tail.split_at_checked(1)?;
        let digits = digits.split(['&', '_']).next()?;
        if !matches!(delimiter, "_" | "&")
            || !(digits.len() == 4
                || (key == "VID" && delimiter == "&" && matches!(digits.len(), 6 | 8)))
            || !digits.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
        u16::from_str_radix(&digits[digits.len() - 4..], 16).ok()
    };
    Some((field("VID")?, field("PID")?))
}

// Windows can renumber the IG_nn HID collection when the cable or the
// virtual controller is reattached. Its suffix is not an XInput player slot.
pub(super) fn xinput_collection(upper: &str) -> bool {
    if !upper.starts_with("HID\\")
        || !matches!(product_id(upper), Some((vid, _)) if vid != 0 && vid != 0x28de)
    {
        return false;
    }
    upper.split('\\').nth(1).is_some_and(|hardware| {
        hardware.split('&').any(|field| {
            field.strip_prefix("IG_").is_some_and(|index| {
                index.len() == 2 && index.bytes().all(|b| b.is_ascii_hexdigit())
            })
        })
    })
}

#[test]
fn xbox_collection_is_a_hardware_field_not_a_player_number() {
    for n in 0..=255 {
        assert!(xinput_collection(&format!(r"HID\VID_4131&PID_3519&IG_{n:02X}\DEV")));
    }
    for id in [
        r"HID\VID_4131&PID_3519\SERIAL&IG_01",
        r"HID\VID_4131&PID_3519&IG_0\DEV",
        r"HID\VID_4131&PID_3519&IG_001\DEV",
        r"HID\VID_4131&PID_3519&IG_XX\DEV",
        r"HID\VID_4131&PID_3519&MI_02&COL01\DEV",
        r"HID\VID_28DE&PID_11FF&IG_02\DEV",
        r"USB\VID_4131&PID_3519&IG_01\DEV",
    ] {
        assert!(!xinput_collection(id), "{id}");
    }
}

// Common generic Windows names such as "Wireless Controller" do not distinguish
// DualShock and DualSense. IDs match the SDL usb_ids.h bundled in this project.
pub(super) fn model(id: Option<(u16, u16)>) -> &'static str {
    match id {
        Some((0x054c, 0x05c4 | 0x09cc)) => "DualShock 4 (PS4)",
        Some((0x054c, 0x0ce6)) => "DualSense (PS5)",
        Some((0x054c, 0x0df2)) => "DualSense Edge",
        Some((0x057e, 0x2009)) => "Nintendo Switch Pro",
        Some((0x057e, 0x2069)) => "Nintendo Switch 2 Pro",
        Some((0x045e, 0x028e)) => "Xbox 360",
        Some((0x045e, 0x02ea | 0x02e0 | 0x02fd | 0x0b20)) => "Xbox One S",
        Some((0x045e, 0x0b12 | 0x0b13)) => "Xbox Series X|S",
        _ => "实体手柄",
    }
}

fn readable(value: &str, id: &str) -> Option<String> {
    let name = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let upper = name.to_ascii_uppercase();
    let instance = id.rsplit('\\').next().unwrap_or("");
    if name.is_empty()
        || name.contains(['\\', '/', '#', '{', '}', '\0'])
        || name.starts_with('@')
        || upper.contains("VID_")
        || upper.contains("VID&")
        || (instance.len() >= 4 && upper.contains(instance))
        || upper
            .split(|c: char| !c.is_ascii_hexdigit() && !matches!(c, ':' | '-'))
            .any(|s| s.bytes().filter(u8::is_ascii_hexdigit).count() >= 12)
        || matches!(
            upper.as_str(),
            "HID-COMPLIANT GAME CONTROLLER"
                | "USB INPUT DEVICE"
                | "USB COMPOSITE DEVICE"
                | "符合 HID 标准的游戏控制器"
                | "USB 输入设备"
                | "USB 复合设备"
        )
    {
        return None;
    }
    Some(name.chars().take(64).collect())
}

pub(super) fn label(id: &str, path: &str) -> String {
    let id = id.to_ascii_uppercase();
    if super::interface_id(path).as_deref() != Some(id.as_str()) || id.contains('\0') {
        return "实体手柄".into();
    }
    let product = product_id(&id);
    let fallback = model(product);
    let mut node = 0;
    // DEVINST is a Configuration Manager identifier, not an owned handle.
    if unsafe { CM_Locate_DevNodeW(&mut node, wide(&id).as_ptr(), 0) } != 0 {
        return fallback.into();
    }
    for depth in 0..=2 {
        for key in [&FRIENDLY, &PRODUCT] {
            if let Some(name) = property(node, key).and_then(|s| readable(&s, &id)) {
                if fallback != "实体手柄"
                    && matches!(
                        name.to_ascii_uppercase().as_str(),
                        "WIRELESS CONTROLLER" | "GAMEPAD" | "CONTROLLER"
                    )
                {
                    continue;
                }
                return name;
            }
        }
        // A composite USB device can keep the product on its parent. Never
        // display a host hub or a Bluetooth adapter as the gamepad's name.
        if depth == 2 || product.is_none() {
            break;
        }
        let mut parent = 0;
        let mut buf = [0u16; 512];
        if unsafe { CM_Get_Parent(&mut parent, node, 0) } != 0
            || unsafe { CM_Get_Device_IDW(parent, buf.as_mut_ptr(), buf.len() as u32, 0) } != 0
            || product_id(&unwide(&buf).to_ascii_uppercase()) != product
        {
            break;
        }
        node = parent;
    }
    fallback.into()
}

fn describe(id: &str, parents: &[String]) -> String {
    let transport = parents
        .iter()
        .find_map(|p| {
            if p.starts_with("BTHLE") {
                Some("低功耗蓝牙")
            } else if p.starts_with("BTHENUM\\") {
                Some("蓝牙")
            } else if p.starts_with("USB\\VID_") {
                Some("USB")
            } else {
                None
            }
        })
        .unwrap_or("连接方式未知");
    let hardware = product_id(id)
        .map(|(vid, pid)| format!(" · VID {vid:04X} / PID {pid:04X}"))
        .unwrap_or_default();
    // A short visual hint only. Access sessions retain the full collection ID.
    let mut hash = DefaultHasher::new();
    id.hash(&mut hash);
    format!("{transport}{hardware} · #{:06X}", hash.finish() & 0xffffff)
}

pub(super) fn detail(id: &str) -> String {
    let id = id.to_ascii_uppercase();
    if !id.starts_with("HID\\") || id.contains('\0') {
        return "设备信息不可用".into();
    }
    describe(&id, &super::inspect(&id).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hardware_ids_and_model_fallbacks() {
        let wired = product_id(r"HID\VID_054C&PID_09CC&MI_03&COL01\PRIVATE");
        let bt = product_id(r"HID\{UUID}_VID&0002054C_PID&09CC\PRIVATE");
        assert_eq!(wired, Some((0x054c, 0x09cc)));
        assert_eq!(wired, bt);
        assert_eq!(model(bt), "DualShock 4 (PS4)");
        assert_eq!(
            product_id(r"HID\VID&02045E_PID&0B13\PRIVATE"),
            Some((0x045e, 0x0b13))
        );
        for invalid in [
            r"HID\UNKNOWN\VID_1234&PID_5678",
            r"HID\VID_00001&PID_1234\X",
            r"HID\VID_00ZZ&PID_1234\X",
        ] {
            assert_eq!(product_id(invalid), None);
        }
        assert_eq!(model(None), "实体手柄");
    }

    #[test]
    fn distinguish_instances_without_showing_serial_or_path() {
        let a = r"HID\VID_054C&PID_05C4\PRIVATE01";
        let b = r"HID\VID_054C&PID_05C4\PRIVATE02";
        let parents = [r"BTHENUM\DEVICE".into(), r"USB\VID_3333".into()];
        let text = describe(a, &parents);
        assert!(text.starts_with("蓝牙 · VID 054C / PID 05C4 · #"));
        assert!(!text.contains("PRIVATE") && !text.contains('\\'));
        assert_ne!(text, describe(b, &parents));
        assert_eq!(text, describe(a, &parents));
        assert!(describe(a, &parents[1..]).starts_with("USB"));
        assert!(describe(a, &[]).starts_with("连接方式未知"));
        assert!(describe(a, &[r"BTHLEDEVICE\XYZ".into()]).starts_with("低功耗蓝牙"));
        assert_eq!(readable("  客厅  手柄 ", a).as_deref(), Some("客厅 手柄"));
        for unsafe_name in [
            a,
            "Controller private01",
            "手柄 00:13:45:67:89:AB",
            r"\\?\HID#X",
            "USB Input Device",
        ] {
            assert_eq!(readable(unsafe_name, a), None);
        }
        assert_eq!(label(a, r"\\?\HID#OTHER#PRIVATE02#{GUID}"), "实体手柄");
        assert_eq!(detail(""), "设备信息不可用");
    }
}

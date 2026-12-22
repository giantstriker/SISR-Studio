//! Read-only Configuration Manager inventory. No HID open, driver install or device restart.
use crate::Result;
use std::path::Path;

#[link(name = "cfgmgr32")]
unsafe extern "system" {
    fn CM_Get_Device_ID_List_SizeW(count: *mut u32, filter: *const u16, flags: u32) -> u32;
    fn CM_Get_Device_ID_ListW(filter: *const u16, buf: *mut u16, count: u32, flags: u32) -> u32;
    fn CM_Locate_DevNodeW(node: *mut u32, id: *const u16, flags: u32) -> u32;
    fn CM_Get_DevNode_Status(status: *mut u32, problem: *mut u32, node: u32, flags: u32) -> u32;
    fn CM_Get_DevNode_Registry_PropertyW(
        node: u32,
        property: u32,
        kind: *mut u32,
        buf: *mut u16,
        bytes: *mut u32,
        flags: u32,
    ) -> u32;
    fn CM_Get_Parent(parent: *mut u32, node: u32, flags: u32) -> u32;
    fn CM_Get_Device_IDW(node: u32, buf: *mut u16, count: u32, flags: u32) -> u32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn QueryDosDeviceW(drive: *const u16, buf: *mut u16, count: u32) -> u32;
    fn GetDriveTypeW(path: *const u16) -> u32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn first(buf: &[u16]) -> Option<String> {
    let end = buf.iter().position(|c| *c == 0)?;
    String::from_utf16(&buf[..end]).ok()
}

#[derive(Debug, Clone)]
pub struct Pad {
    pub id: String,
    pub name: String,
    pub bus: &'static str,
}

fn gamepad(hardware: &str) -> bool {
    let mut pad = false;
    for token in hardware.split('\0') {
        match token {
            "HID_DEVICE_UP:0001_U:0004" | "HID_DEVICE_UP:0001_U:0005" => pad = true,
            other
                if other.starts_with("HID_DEVICE_SYSTEM_KEYBOARD")
                    || other.starts_with("HID_DEVICE_SYSTEM_MOUSE") =>
            {
                return false;
            }
            other if other.starts_with("HID_DEVICE_UP:") => return false,
            _ => {}
        }
    }
    pad
}

fn bus(ancestors: &[String]) -> Option<&'static str> {
    let parent = ancestors.first()?;
    if parent.encode_utf16().count() > 199
        || !["USB\\VID_", "BTHENUM\\", "BTHLE\\", "BTHLEDEVICE\\"]
            .iter()
            .any(|p| parent.starts_with(p))
    {
        return None;
    }
    let mut kind = None;
    for id in ancestors {
        if ["ROOT\\", "SWD\\", "VMBUS\\", "RDPBUS\\"]
            .iter()
            .any(|k| id.starts_with(k))
            || ["VIRTUAL", "VIGEM", "USBIP", "VHCI", "VJOY"]
                .iter()
                .any(|k| id.contains(k))
        {
            return None;
        }
        if id.starts_with("BTHENUM\\") || id.starts_with("BTHLE") {
            kind = Some("蓝牙");
        } else if id.starts_with("USB\\VID_") && kind.is_none() {
            kind = Some("USB");
        } else if id.starts_with("PCI\\") || id.starts_with("ACPI\\") {
            return kind;
        }
    }
    None
}

fn inspect(id: String) -> Option<Pad> {
    if !id.starts_with("HID\\") || id.encode_utf16().count() > 199 {
        return None;
    }
    let mut node = 0;
    let (mut status, mut problem) = (0, 0);
    let mut data = [0u16; 4096];
    let mut bytes = size_of_val(&data) as u32;
    let mut kind = 0;
    // CM_DRP_HARDWAREID is REG_MULTI_SZ. Query the collection, never the composite parent.
    unsafe {
        if CM_Locate_DevNodeW(&mut node, wide(&id).as_ptr(), 0) != 0
            || CM_Get_DevNode_Status(&mut status, &mut problem, node, 0) != 0
            || status & 8 == 0
            || problem != 0
            || CM_Get_DevNode_Registry_PropertyW(
                node,
                2,
                &mut kind,
                data.as_mut_ptr(),
                &mut bytes,
                0,
            ) != 0
            || kind != 7
            || bytes % 2 != 0
        {
            return None;
        }
    }
    let hw = String::from_utf16(data.get(..bytes as usize / 2)?)
        .ok()?
        .to_ascii_uppercase();
    if !hw.ends_with("\0\0") || !gamepad(&hw) {
        return None;
    }
    let mut parents = Vec::new();
    for _ in 0..24 {
        let mut parent = 0;
        unsafe {
            if CM_Get_Parent(&mut parent, node, 0) != 0
                || CM_Get_Device_IDW(parent, data.as_mut_ptr(), data.len() as u32, 0) != 0
            {
                break;
            }
        }
        node = parent;
        let name = first(&data)?.to_ascii_uppercase();
        let complete = name.starts_with("PCI\\") || name.starts_with("ACPI\\");
        parents.push(name);
        if complete {
            break;
        }
    }
    let bus = bus(&parents)?;
    let hw = id.split('\\').nth(1)?;
    let name = if hw.contains("VID_054C&PID_09CC") || hw.contains("VID_054C&PID_05C4") {
        "DualShock 4".into()
    } else if hw.contains("VID_054C&PID_0CE6") {
        "DualSense".into()
    } else if hw.contains("VID_057E&PID_2009") {
        "Switch Pro".into()
    } else {
        hw.to_owned()
    };
    Some(Pad { id, name, bus })
}

pub fn scan() -> Result<Vec<Pad>> {
    let filter = wide("HID");
    const PRESENT_ENUMERATOR: u32 = 0x100 | 1;
    for _ in 0..3 {
        let mut n = 0;
        let status =
            unsafe { CM_Get_Device_ID_List_SizeW(&mut n, filter.as_ptr(), PRESENT_ENUMERATOR) };
        if status != 0 || !(1..=4_000_000).contains(&n) {
            return Err(
                crate::ErrorCode::Io.error(format!("无法读取 HID 设备列表，CM {status:#x}"))
            );
        }
        let mut buf = vec![0u16; n as usize];
        let status = unsafe {
            CM_Get_Device_ID_ListW(filter.as_ptr(), buf.as_mut_ptr(), n, PRESENT_ENUMERATOR)
        };
        if status == 26 {
            continue;
        } // CR_BUFFER_SMALL during a hotplug
        if status != 0 {
            return Err(crate::ErrorCode::Io.error(format!("无法枚举 HID 设备，CM {status:#x}")));
        }
        let mut pads: Vec<_> = buf
            .split(|c| *c == 0)
            .filter(|s| !s.is_empty())
            .filter_map(|v| String::from_utf16(v).ok())
            .filter_map(|s| inspect(s.to_ascii_uppercase()))
            .collect();
        pads.sort_by(|a, b| a.id.cmp(&b.id));
        pads.dedup_by(|a, b| a.id == b.id);
        return Ok(pads);
    }
    Err(crate::ErrorCode::Busy.error("设备列表正在变化，请稍后重新检测"))
}

pub fn executable(value: &str) -> Result<String> {
    let input = Path::new(value);
    if !input.is_absolute()
        || !input.is_file()
        || !input
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    {
        return Err(format!("请指定本地现有 .exe 完整路径，无法使用 {value}").into());
    }
    let full = input.canonicalize().map_err(|e| e.to_string())?;
    let path = full
        .to_str()
        .ok_or("应用路径编码无效")?
        .trim_start_matches(r"\\?\");
    if !path.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        || path.as_bytes().get(1..3) != Some(b":\\")
        || unsafe { GetDriveTypeW(wide(&path[..3]).as_ptr()) } != 3
    {
        return Err("仅允许固定本地磁盘上的应用".into());
    }
    let mut buf = [0u16; 4096];
    if unsafe {
        QueryDosDeviceW(
            wide(&path[..2]).as_ptr(),
            buf.as_mut_ptr(),
            buf.len() as u32,
        )
    } == 0
    {
        return Err("无法识别应用所在卷".into());
    }
    let root = first(&buf)
        .filter(|s| s.starts_with("\\Device\\"))
        .ok_or("无法确认本地设备路径")?;
    Ok(format!("{root}{}", &path[2..]))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_joystick_or_gamepad_usage() {
        let id = "HID_DEVICE_UP:0001_U:0005";
        assert!(gamepad("HID_DEVICE_UP:0001_U:0004"));
        assert!(gamepad(id));
        assert!(!gamepad("HID_DEVICE_SYSTEM_GAME"));
        for other in [
            "HID_DEVICE_SYSTEM_MOUSE",
            "HID_DEVICE_SYSTEM_KEYBOARD",
            "HID_DEVICE_UP:0001_U:0002",
            "HID_DEVICE_UP:0001_U:0006",
        ] {
            assert!(!gamepad(&format!("{id}\0{other}")));
            assert!(!gamepad(&format!("{other}\0{id}")));
        }
    }
    #[test]
    fn physical_path_only() {
        let usb = "USB\\VID_054C".to_owned();
        let host = "PCI\\A".to_owned();
        assert_eq!(bus(&[usb.clone(), host.clone()]), Some("USB"));
        assert_eq!(
            bus(&["BTHENUM\\ID".into(), usb.clone(), host.clone()]),
            Some("蓝牙")
        );
        assert_eq!(bus(std::slice::from_ref(&usb)), None);
        for bad in [
            "ROOT\\VIGEMBUS",
            "SWD\\ID",
            "USBIP\\BUS",
            "VMBUS\\ID",
            "VIRTUAL",
        ] {
            assert_eq!(bus(&[usb.clone(), bad.into(), host.clone()]), None);
        }
    }
}

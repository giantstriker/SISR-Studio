//! Fail closed if the DS4 remains visible on this Windows desktop.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Entry {
    handle: usize,
    kind: u32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetRawInputDeviceList(list: *mut Entry, count: *mut u32, stride: u32) -> u32;
    fn GetRawInputDeviceInfoW(handle: usize, command: u32, data: *mut u32, size: *mut u32) -> u32;
}

fn check(info: &[u32; 8]) -> Result<(), String> {
    match info {
        [32, 2, 0x054c, 0x09cc, ..] => Err("Raw Input 仍能枚举 DS4，已阻止映射输出".into()),
        [32, 2, ..] => Ok(()),
        _ => Err("Raw Input 设备信息无效".into()),
    }
}

pub(crate) fn verify() -> Result<(), String> {
    let mut list = [Entry::default(); 512];
    let mut n = list.len() as u32;
    // Windows writes at most n RAWINPUTDEVICELIST records, or returns UINT_MAX.
    let count = unsafe {
        GetRawInputDeviceList(
            list.as_mut_ptr(),
            &mut n,
            std::mem::size_of::<Entry>() as u32,
        )
    };
    let entries = list
        .get(..count as usize)
        .ok_or("无法确认 Raw Input 设备列表")?;
    for item in entries.iter().filter(|item| item.kind == 2) {
        // RID_DEVICE_INFO is an 8-byte header and a 24-byte union.
        let mut info = [0u32; 8];
        let mut bytes = 32;
        info[0] = bytes;
        if unsafe { GetRawInputDeviceInfoW(item.handle, 0x2000000b, info.as_mut_ptr(), &mut bytes) }
            != 32
        {
            return Err("Raw Input 设备发生变化，已停止映射".into());
        }
        let allow_virtual_ds4 = crate::hid::mapped::source_bridge()
            || (crate::hid::mapped::model() == 1 && crate::hid::mapped::started());
        if check(&info).is_err() && allow_virtual_ds4 {
            // The virtual DS4 (Virtual Controller A or VIIPER DS4 output) shares VID/PID
            // with a physical DS4. Verify its bus is USB/IP or matches Virtual Controller A.
            let mut buf = [0u16; 2048];
            let mut len = buf.len() as u32;
            let n = unsafe {
                GetRawInputDeviceInfoW(item.handle, 0x20000007, buf.as_mut_ptr().cast(), &mut len)
            } as usize;
            if n < buf.len() {
                let path = String::from_utf16_lossy(&buf[..n]);
                if let Some(id) = crate::hid::interface_id(&path) {
                    let is_source_a = crate::hid::mapped::source_hid_id()
                        .as_deref()
                        .is_some_and(|src| src.eq_ignore_ascii_case(&id))
                        || id.contains("GIHSRCDS4")
                        || id.contains("C1EA054CD4A1")
                        || id.contains("A1D44C05EAC1");
                    if is_source_a
                        || crate::hid::ancestry(&id).is_some_and(|(_, usbip)| usbip)
                    {
                        continue;
                    }
                }
            }
        }
        check(&info)?;
    }
    Ok(())
}

#[test]
fn rejects_sony_and_invalid_inventory() {
    assert!(check(&[32, 2, 0x054c, 0x09cc, 1, 0, 0, 0]).is_err());
    assert!(check(&[0; 8]).is_err());
    assert!(check(&[32, 2, 0x045e, 0x028e, 1, 0, 0, 0]).is_ok());
}

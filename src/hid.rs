//! Windows controller interfaces and reversible per-session HidHide settings.
use serde_json::{Value, json};
use std::{
    ffi::c_void,
    fs,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Instant,
};
#[repr(C)]
struct Guid {
    a: u32,
    b: u16,
    c: u16,
    d: [u8; 8],
}
#[link(name = "hid")]
unsafe extern "system" {
    fn HidD_GetHidGuid(g: *mut Guid);
}
#[link(name = "cfgmgr32")]
unsafe extern "system" {
    fn CM_Get_Device_Interface_List_SizeW(
        n: *mut u32,
        g: *const Guid,
        id: *const u16,
        f: u32,
    ) -> u32;
    fn CM_Get_Device_Interface_ListW(
        g: *const Guid,
        id: *const u16,
        buf: *mut u16,
        n: u32,
        f: u32,
    ) -> u32;
    fn CM_Locate_DevNodeW(node: *mut u32, id: *const u16, f: u32) -> u32;
    fn CM_Get_Parent(next: *mut u32, node: u32, f: u32) -> u32;
    fn CM_Get_Device_IDW(node: u32, name: *mut u16, n: u32, f: u32) -> u32;
    fn CM_Get_DevNode_Registry_PropertyW(
        node: u32,
        prop: u32,
        kind: *mut u32,
        name: *mut u16,
        n: *mut u32,
        f: u32,
    ) -> u32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn QueryDosDeviceW(name: *const u16, out: *mut u16, n: u32) -> u32;
    fn DeviceIoControl(
        h: *mut c_void,
        code: u32,
        i: *const u8,
        n: u32,
        out: *mut u8,
        len: u32,
        got: *mut u32,
        ov: *mut c_void,
    ) -> i32;
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn unwide(v: &[u16]) -> String {
    String::from_utf16_lossy(v.split(|n| *n == 0).next().unwrap_or_default())
}
fn physical(parents: &[String]) -> bool {
    let mut transport = false;
    for p in parents {
        if p.starts_with("ROOT\\")
            || p.starts_with("SWD\\")
            || p.contains("VIGEM")
            || p.contains("USBIP")
            || p.contains("VIRTUAL")
        {
            return false;
        }
        if p.starts_with("USB\\VID_") || p.starts_with("BTHENUM\\") || p.starts_with("BTHLE") {
            transport = true
        }
        if p.starts_with("PCI\\") || p.starts_with("ACPI\\") {
            return transport;
        }
    }
    false
}
fn gamepad(ids: &str) -> bool {
    let mut recognized = false;
    for item in ids.split('\0') {
        match item {
            "HID_DEVICE_UP:0001_U:0004"
            | "HID_DEVICE_UP:0001_U:0005"
            | "HID_DEVICE_SYSTEM_GAME" => recognized = true,
            "HID_DEVICE_SYSTEM_KEYBOARD" | "HID_DEVICE_SYSTEM_MOUSE" => return false,
            other if other.starts_with("HID_DEVICE_UP:") => return false,
            _ => {}
        }
    }
    recognized
}
fn inspect(id: &str) -> Option<Vec<String>> {
    // CM reports registry lengths in bytes and device IDs in UTF-16 code units.
    unsafe {
        let mut node = 0;
        let mut b = [0u16; 4096];
        let mut len = 8192u32;
        if CM_Locate_DevNodeW(&mut node, wide(id).as_ptr(), 0) != 0
            || CM_Get_DevNode_Registry_PropertyW(
                node,
                2,
                std::ptr::null_mut(),
                b.as_mut_ptr(),
                &mut len,
                0,
            ) != 0
        {
            return None;
        }
        let ids = String::from_utf16_lossy(b.get(..len as usize / 2)?).to_ascii_uppercase();
        if !gamepad(&ids) {
            return None;
        }
        let mut parents = vec![];
        for _ in 0..24 {
            let mut next = 0;
            if CM_Get_Parent(&mut next, node, 0) != 0 {
                break;
            }
            node = next;
            if CM_Get_Device_IDW(node, b.as_mut_ptr(), b.len() as u32, 0) != 0 {
                return None;
            }
            parents.push(unwide(&b).to_ascii_uppercase());
        }
        physical(&parents).then_some(parents)
    }
}
fn interfaces(id: *const u16) -> Vec<String> {
    unsafe {
        let mut g = Guid {
            a: 0,
            b: 0,
            c: 0,
            d: [0; 8],
        };
        HidD_GetHidGuid(&mut g);
        let mut n = 0;
        if CM_Get_Device_Interface_List_SizeW(&mut n, &g, id, 0) != 0 || n > 4000000 {
            return vec![];
        }
        let mut buf = vec![0u16; n as usize];
        if CM_Get_Device_Interface_ListW(&g, id, buf.as_mut_ptr(), n, 0) != 0 {
            return vec![];
        }
        buf.split(|v| *v == 0)
            .filter(|s| !s.is_empty())
            .map(String::from_utf16_lossy)
            .collect()
    }
}
fn interface_id(path: &str) -> Option<String> {
    let (id, _) = path.strip_prefix(r"\\?\")?.split_once("#{")?;
    let id = id.replace('#', "\\").to_ascii_uppercase();
    id.starts_with("HID\\").then_some(id)
}
pub fn pads() -> Vec<(String, String)> {
    interfaces(std::ptr::null())
        .into_iter()
        .filter_map(|path| {
            let id = interface_id(&path)?;
            inspect(&id)?;
            Some((id, path))
        })
        .collect()
}

// Match the exact interface (including the collection on composite USB devices).
// Never authorize a path merely because a different physical controller is present.
pub fn verified_source(path: &str) -> bool {
    let Some(id) = interface_id(path) else {
        return false;
    };
    let filter = wide(&id);
    interfaces(filter.as_ptr())
        .iter()
        .any(|p| p.eq_ignore_ascii_case(path))
        && inspect(&id).is_some()
}

#[test]
fn reject_keyboard_mouse_and_unknown_sources() {
    let pad = "HID_DEVICE_UP:0001_U:0005";
    for extra in [
        "HID_DEVICE_SYSTEM_KEYBOARD",
        "HID_DEVICE_SYSTEM_MOUSE",
        "HID_DEVICE_UP:0001_U:0006",
        "HID_DEVICE_UP:0001_U:0002",
    ] {
        assert!(!gamepad(&format!("{pad}\0{extra}")));
        assert!(!gamepad(&format!("{extra}\0{pad}")));
    }
    assert!(gamepad("HID_DEVICE_UP:0001_U:0004"));
    assert!(!gamepad(""));
    assert!(physical(&["BTHENUM\\DEV_01".into(), "PCI\\A".into()]));
    for bus in ["SWD\\USB", "ROOT\\VIGEMBUS", "USB\\VIRTUAL", "USBIP\\DEV"] {
        assert!(!physical(&[
            "USB\\VID_01".into(),
            bus.into(),
            "PCI\\A".into()
        ]));
    }
    for path in [
        "",
        "XInput",
        "PS4 Controller",
        r"\\?\HID#MADEUP#ABC#{bad}",
        r"\\?\ROOT#HID#ABC#{bad}",
    ] {
        assert!(!verified_source(path));
    }
    assert_eq!(
        interface_id(r"\\?\hid#vid_1234&col02#a#{guid}").as_deref(),
        Some(r"HID\VID_1234&COL02\A")
    );
}

fn nt(p: &Path) -> Result<String, String> {
    let path = p.canonicalize().map_err(|e| e.to_string())?;
    let path = path
        .to_str()
        .ok_or("程序路径无效")?
        .trim_start_matches(r"\\?\");
    if path.as_bytes().get(1) != Some(&b':') {
        return Err("请将应用安装或解压到本地磁盘".into());
    }
    let mut buf = [0u16; 1024];
    if unsafe { QueryDosDeviceW(wide(&path[..2]).as_ptr(), buf.as_mut_ptr(), 1024) } == 0 {
        return Err("无法识别应用所在路径".into());
    }
    let device = unwide(&buf);
    if !device.starts_with(r"\Device\") {
        return Err("程序设备路径无效".into());
    }
    Ok(format!("{}{}", device, &path[2..]))
}
fn ioctl(f: &fs::File, op: u32, data: &[u8], out: &mut [u8]) -> Result<usize, String> {
    let mut n = 0;
    let code = (32769 << 16) | (1 << 14) | (op << 2);
    let ok = unsafe {
        DeviceIoControl(
            f.as_raw_handle(),
            code,
            if data.is_empty() {
                std::ptr::null()
            } else {
                data.as_ptr()
            },
            data.len() as u32,
            if out.is_empty() {
                std::ptr::null_mut()
            } else {
                out.as_mut_ptr()
            },
            out.len() as u32,
            &mut n,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(format!("HidHide · {}", std::io::Error::last_os_error()));
    }
    Ok(n as usize)
}
fn list(f: &fs::File, n: u32) -> Result<Vec<String>, String> {
    let needed = ioctl(f, n, &[], &mut [])?;
    if needed > 2000000 || needed % 2 != 0 {
        return Err("驱动列表大小异常".into());
    }
    if needed == 0 {
        return Ok(vec![]);
    }
    let mut bytes = vec![0; needed];
    ioctl(f, n, &[], &mut bytes)?;
    let values = bytes
        .chunks_exact(2)
        .map(|x| u16::from_le_bytes([x[0], x[1]]))
        .collect::<Vec<_>>();
    let s = String::from_utf16(&values).map_err(|_| "驱动列表编码错误")?;
    Ok(s.split('\0')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect())
}
fn read(f: &fs::File) -> Result<Value, String> {
    let mut a = [0];
    let mut inv = [0];
    ioctl(f, 2052, &[], &mut a)?;
    ioctl(f, 2054, &[], &mut inv)?;
    Ok(json!({"active":a[0]!=0,"inverse":inv[0]!=0,"pads":list(f,2050)?,"apps":list(f,2048)?}))
}
fn write(f: &fs::File, v: &Value) -> Result<(), String> {
    let active = v["active"].as_bool().ok_or("缺少开关状态")?;
    if v["inverse"] != false {
        return Err("HidHide 使用反向访问规则，已保留原有设置".into());
    }
    if !active {
        ioctl(f, 2053, &[0], &mut [])?;
    }
    for (key, n) in [("apps", 2049), ("pads", 2051)] {
        let mut bytes = Vec::new();
        for item in v[key].as_array().ok_or("列表格式错误")? {
            for c in wide(item.as_str().ok_or("路径类型错误")?) {
                bytes.extend(c.to_le_bytes())
            }
        }
        bytes.extend([0, 0]);
        ioctl(f, n, &bytes, &mut [])?;
    }
    if active {
        ioctl(f, 2053, &[1], &mut [])?;
    }
    if &read(f)? != v {
        return Err("未能确认 HidHide 设置是否已生效".into());
    }
    Ok(())
}
fn driver() -> Result<fs::File, String> {
    fs::OpenOptions::new()
        .read(true)
        .share_mode(7)
        .open(r"\\.\HidHide")
        .map_err(|e| e.to_string())
}
pub fn report() -> String {
    match driver().and_then(|f| read(&f)) {
        Ok(v) => format!(
            "HidHide {} · 已连接实体手柄 {} 个 · 现有设备规则 {} 条",
            if v["active"] == true {
                "已启用"
            } else {
                "未启用"
            },
            pads().len(),
            v["pads"].as_array().map_or(0, Vec::len)
        ),
        Err(e) => format!("HidHide 不可用 · {e}"),
    }
}
#[derive(Default)]
pub struct Access {
    lease: Option<(Value, Value)>,
}
impl Access {
    fn journal() -> PathBuf {
        crate::root().join("Data/hidhide-session.json")
    }
    pub fn restore(&mut self) -> Result<(), String> {
        if let Some((before, after)) = &self.lease {
            let f = driver()?;
            if &read(&f)? != after {
                return Err("其他应用已更改 HidHide 设置，已保留当前设置和恢复记录".into());
            }
            write(&f, before)?;
            self.lease = None;
            let _ = fs::remove_file(Self::journal());
        }
        Ok(())
    }
    pub fn enable(&mut self) -> Result<String, String> {
        if self.lease.is_some() {
            return Ok("实体手柄访问限制已生效".into());
        }
        let mut ids = pads().into_iter().map(|(id, _)| id).collect::<Vec<_>>();
        ids.sort();
        ids.dedup();
        if ids.is_empty() {
            return Err("未检测到实体手柄，设备设置未更改".into());
        }
        let steam = crate::catalog::steam()
            .ok_or("未找到 Steam")?
            .join("steam.exe");
        let studio = std::env::current_exe().map_err(|e| e.to_string())?;
        let f = driver()?;
        let before = read(&f)?;
        if before["inverse"] != false
            || before["pads"].as_array().is_none_or(|v| {
                v.iter().any(|x| {
                    !ids.iter()
                        .any(|id| id.eq_ignore_ascii_case(x.as_str().unwrap_or("")))
                })
            })
        {
            return Err(
                "HidHide 已设置其他设备规则或反向访问权限。为避免冲突，已保留原有设置。".into(),
            );
        }
        let after =
            json!({"active":true,"inverse":false,"pads":ids,"apps":[nt(&steam)?,nt(&studio)?]});
        let path = Self::journal();
        fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        use std::io::Write;
        fs::File::create_new(&path)
            .and_then(|mut file| {
                file.write_all(
                    json!({"before":before,"after":after})
                        .to_string()
                        .as_bytes(),
                )?;
                file.sync_all()
            })
            .map_err(|e| format!("无法备份当前手柄访问设置 · {e}"))?;
        if let Err(e) = write(&f, &after) {
            if write(&f, &before).is_ok() {
                let _ = fs::remove_file(path);
            }
            return Err(e);
        }
        self.lease = Some((before, after));
        Ok("仅 Steam 和本应用可访问实体手柄。正常退出后将恢复原有权限。".into())
    }
}
impl Drop for Access {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}
#[cfg(test)]
fn decode(b: &[u8]) -> Option<crate::stick::State> {
    decode_sample(b, &[false; crate::stick::COUNT])
}
fn decode_sample(b: &[u8], old: &crate::stick::State) -> Option<crate::stick::State> {
    let k = match b.first()? {
        1 => 5,
        0x11 => 7,
        _ => return None,
    };
    let r = b.get(k..k + 3)?;
    let mut bits = [false; crate::stick::COUNT];
    for (n, idx) in [2, 0, 1, 3, 9, 10, 15, 16, 4, 6, 7, 8, 5, 17]
        .into_iter()
        .enumerate()
    {
        bits[idx] = if n < 4 {
            r[0] & (16 << n) != 0
        } else if n < 12 {
            r[1] & (1 << (n - 4)) != 0
        } else {
            r[2] & (1 << (n - 12)) != 0
        }
    }
    let hat = (r[0] & 15) as usize;
    let dirs = [11, 14, 12, 13];
    if hat < 8 {
        bits[dirs[hat / 2]] = true;
        if hat % 2 == 1 {
            bits[dirs[(hat / 2 + 1) % 4]] = true
        }
    }
    crate::stick::preview(crate::stick::from_bytes(&b[k - 4..k]), old, &mut bits);
    Some(bits)
}
type Sample = Arc<Mutex<Option<(Instant, crate::stick::State)>>>;
#[derive(Default)]
pub struct Preview {
    readers: Vec<(String, Sample, std::thread::JoinHandle<()>)>,
}
impl Preview {
    pub fn scan(&mut self) {
        self.readers.retain(|(_, _, t)| !t.is_finished());
        for (id, path) in pads() {
            if !id.contains("054C")
                || !["PID_09CC", "PID_05C4", "PID&09CC", "PID&05C4"]
                    .iter()
                    .any(|s| id.contains(s))
                || self.readers.iter().any(|r| r.0 == id)
            {
                continue;
            }
            let sample = Sample::default();
            let sink = Arc::downgrade(&sample);
            let t = std::thread::spawn(move || {
                use std::io::Read;
                let Ok(mut file) = fs::OpenOptions::new().read(true).share_mode(3).open(path)
                else {
                    return;
                };
                let mut b = [0u8; 256];
                let mut prior = [false; crate::stick::COUNT];
                while let Ok(n) = file.read(&mut b) {
                    if n == 0 {
                        break;
                    }
                    let Some(state) = sink.upgrade() else { break };
                    if let Some(d) = decode_sample(&b[..n], &prior) {
                        prior = d;
                        if let Ok(mut s) = state.lock() {
                            *s = Some((Instant::now(), d));
                        }
                    }
                }
            });
            self.readers.push((id, sample, t))
        }
    }
    pub fn state(&self) -> Option<crate::stick::State> {
        let mut bits = [false; crate::stick::COUNT];
        let mut found = false;
        for (_, s, _) in &self.readers {
            if let Ok(guard) = s.lock() {
                if let Some((t, sample)) = *guard {
                    if t.elapsed().as_millis() < 500 {
                        found = true;
                        for n in 0..crate::stick::COUNT {
                            bits[n] |= sample[n]
                        }
                    }
                }
            }
        }
        found.then_some(bits)
    }
}
#[test]
fn physical_only() {
    assert!(gamepad("HID_DEVICE_UP:0001_U:0005"));
    assert!(!gamepad(
        "HID_DEVICE_UP:0001_U:0006\0HID_DEVICE_SYSTEM_GAME"
    ));
    assert!(!physical(&["USB\\VID_01".into(), "ROOT\\USBIP".into()]));
    assert!(physical(&["USB\\VID_01".into(), "PCI\\DEV_0".into()]))
}
#[test]
fn raw_buttons() {
    let a = decode(&[1, 0, 0, 0, 0, 0x21, 1, 0]).unwrap();
    assert!(a[0] && a[9] && a[11] && a[14] && !a[3]);
    assert!(decode(&[0x11, 0, 0, 0, 0, 0, 0, 8, 0, 2]).unwrap()[17]);
    assert!(decode(&[1, 0]).is_none())
}

#[test]
fn ds4_sticks_and_clicks() {
    for offset in [1usize, 3] {
        let mut bytes = [0u8; 78];
        bytes[0] = if offset == 1 { 1 } else { 0x11 };
        bytes[offset..offset + 4].copy_from_slice(&[0, 255, 255, 0]);
        bytes[offset + 4] = 8;
        bytes[offset + 5] = 0xc0;
        let first = decode(&bytes).unwrap();
        assert!(first[7] && first[8] && first[19] && first[20] && first[22] && first[25]);
        assert_eq!(first.iter().filter(|x| **x).count(), 6);
        bytes[offset..offset + 4].fill(128);
        bytes[offset + 5] = 0;
        assert!(!decode_sample(&bytes, &first).unwrap().iter().any(|v| *v))
    }
}

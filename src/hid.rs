//! Physical HID interfaces and GIH / HidHide access control.
pub(crate) mod compat;
pub(crate) mod gih;
pub(crate) mod hidhide;
pub(crate) mod session;
mod devices;
pub(crate) mod gordon;
mod usb_transport;
mod relay_wire;
pub(crate) mod motors;
mod native_hid;
mod xbox_motors;
pub(crate) use native_hid::DirectMotors;
pub(crate) mod mapped;
pub(crate) mod steam_map;
pub(crate) mod kbm_guard;
pub(crate) mod layout;
pub(crate) mod winusb;
pub(crate) mod switcher;
pub(crate) fn product(id:&str)->Option<(u16,u16)>{devices::product_id(id)}
mod output;
pub(crate) mod motion;
mod touch;
pub(crate) use output::{OutputPreview,XInputTopology,xinput_topology};
pub(crate) use touch::Touch;

use std::{
    fs,
    os::windows::fs::OpenOptionsExt,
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
            || ["VIGEM", "USBIP", "VIRTUAL", "VHCI", "VJOY"]
                .iter()
                .any(|&tag| p.contains(tag))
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
// Windows recreates both HID and USB IG_nn nodes when XUSB restarts.
// Use only a verified physical ancestor of the same product, never the hub.
pub(crate) fn xinput_parent(id: &str) -> Option<String> {
    if !devices::xinput_collection(id) { return None; }
    let product = devices::product_id(id)?;
    inspect(id)?.into_iter().find(|parent| {
        parent.starts_with("USB\\VID_")
            && devices::product_id(parent) == Some(product)
            && !parent.split('\\').nth(1).is_some_and(|hw| hw.contains("&IG_"))
    })
}

fn inspect(id: &str) -> Option<Vec<String>> {
    let (parents, usbip) = ancestry(id)?;
    (!usbip && physical(&parents)).then_some(parents)
}

fn ancestry(id: &str) -> Option<(Vec<String>, bool)> {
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
        let mut usbip = false;
        for _ in 0..24 {
            let mut next = 0;
            if CM_Get_Parent(&mut next, node, 0) != 0 {
                break;
            }
            node = next;
            if CM_Get_Device_IDW(node, b.as_mut_ptr(), b.len() as u32, 0) != 0 {
                return None;
            }
            let parent = unwide(&b).to_ascii_uppercase();
            // On Windows the virtual host itself is named ROOT\USB\0000.
            // Its hardware ID (not its instance path) identifies the USB/IP bus.
            if parent.starts_with("ROOT\\USB\\") {
                len = (b.len() * 2) as u32;
                if CM_Get_DevNode_Registry_PropertyW(
                    node,
                    2,
                    std::ptr::null_mut(),
                    b.as_mut_ptr(),
                    &mut len,
                    0,
                ) == 0
                {
                    let ids = String::from_utf16_lossy(b.get(..len as usize / 2)?);
                    usbip |= ids
                        .split('\0')
                        .any(|s| s.eq_ignore_ascii_case(r"ROOT\USBIP_WIN2\UDE"));
                }
            }
            parents.push(parent);
        }
        Some((parents, usbip))
    }
}
fn interfaces(id: *const u16) -> Vec<String> { checked_interfaces(id).unwrap_or_default() }
fn checked_interfaces(id:*const u16)->Option<Vec<String>>{
    unsafe {
        let mut g = Guid {
            a: 0,
            b: 0,
            c: 0,
            d: [0; 8],
        };
        HidD_GetHidGuid(&mut g);
        checked_paths(g,id)
    }
}
fn device_paths(g:Guid,id:*const u16)->Vec<String>{checked_paths(g,id).unwrap_or_default()}
fn checked_paths(g:Guid,id:*const u16)->Option<Vec<String>>{
    unsafe {
        let mut n = 0;
        if CM_Get_Device_Interface_List_SizeW(&mut n, &g, id, 0) != 0 || n > 4000000 {
            return None;
        }
        let mut buf = vec![0u16; n as usize];
        if CM_Get_Device_Interface_ListW(&g, id, buf.as_mut_ptr(), n, 0) != 0 {
            return None;
        }
        Some(buf.split(|v| *v == 0)
            .filter(|s| !s.is_empty())
            .map(String::from_utf16_lossy)
            .collect())
    }
}
pub(crate) fn interface_id(path: &str) -> Option<String> {
    let (id, _) = path.strip_prefix(r"\\?\")?.split_once("#{")?;
    let id = id.replace('#', "\\").to_ascii_uppercase();
    id.starts_with("HID\\").then_some(id)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownDevice {
    pub vid: String,
    pub pid: String,
    pub name: String,
}

static CACHED_PADS: Mutex<Option<Vec<(String, String)>>> = Mutex::new(None);
static CACHED_KNOWN: Mutex<Vec<KnownDevice>> = Mutex::new(Vec::new());
static FIRST_SCAN_DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static MONITOR_SIGNAL: std::sync::OnceLock<(Mutex<u64>, std::sync::Condvar)> =
    std::sync::OnceLock::new();

fn machine_name() -> String {
    std::env::var("COMPUTERNAME")
        .unwrap_or_default()
        .trim()
        .to_ascii_uppercase()
}

pub(crate) fn known_devices_path() -> std::path::PathBuf {
    crate::root().join("Data").join("gih_known_devices.json")
}

fn is_virtual_known_id(id: &str) -> bool {
    let up = id.to_ascii_uppercase();
    [
        "GIHSRCDS4",
        "C1EA054CD4A1",
        "A1D44C05EAC1",
        "020BF619A50",
        "A5FA9CCF920",
        "A5FE9CCF920",
        "E5570",
        "E55E0",
        "2&540A18D",
        "USBIP",
        "VIIPER",
    ]
    .iter()
    .any(|bad| up.contains(bad))
}

fn read_known_devices_disk() -> Vec<KnownDevice> {
    let Ok(raw) = fs::read_to_string(known_devices_path()) else {
        return Vec::new();
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return Vec::new();
    };
    let host = machine_name();
    let Some(arr) = val.get("devices").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|d| {
            let m = d.get("machine").and_then(|v| v.as_str()).unwrap_or("");
            if !host.is_empty() && !m.eq_ignore_ascii_case(&host) {
                return None;
            }
            let vid = d.get("vid").and_then(|v| v.as_str())?.to_ascii_uppercase();
            let pid = d.get("pid").and_then(|v| v.as_str())?.to_ascii_uppercase();
            let name = d
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("实体手柄")
                .to_string();
            Some(KnownDevice { vid, pid, name })
        })
        .collect()
}

fn upsert_known_devices_from_pads(pads: &[(String, String)]) {
    let host = machine_name();
    if host.is_empty() {
        return;
    }
    let physical: Vec<(&str, &str, u16, u16)> = pads
        .iter()
        .filter_map(|(id, path)| {
            let up = id.to_ascii_uppercase();
            if !up.starts_with("HID\\") || is_virtual_known_id(id) {
                return None;
            }
            let (vid, pid) = devices::product_id(id)?;
            Some((id.as_str(), path.as_str(), vid, pid))
        })
        .collect();
    if physical.is_empty() {
        return;
    }
    let path = known_devices_path();
    let mut root = fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .unwrap_or_else(|| serde_json::json!({ "version": 1, "devices": [] }));
    let Some(devices) = root.get_mut("devices").and_then(|v| v.as_array_mut()) else {
        return;
    };
    let mut changed = false;
    for (hid_id, dev_path, vid, pid) in physical {
        let vid_s = format!("{vid:04X}");
        let pid_s = format!("{pid:04X}");
        let hid_up = hid_id.to_ascii_uppercase();
        if let Some(entry) = devices.iter_mut().find(|d| {
            d.get("machine").and_then(|v| v.as_str()).is_some_and(|m| m.eq_ignore_ascii_case(&host))
                && d.get("vid").and_then(|v| v.as_str()).is_some_and(|v| v.eq_ignore_ascii_case(&vid_s))
                && d.get("pid").and_then(|v| v.as_str()).is_some_and(|p| p.eq_ignore_ascii_case(&pid_s))
        }) {
            if let Some(arr) = entry.get_mut("hid_instances").and_then(|v| v.as_array_mut()) {
                if !arr.iter().any(|v| v.as_str().is_some_and(|s| s.eq_ignore_ascii_case(&hid_up))) {
                    arr.push(serde_json::Value::String(hid_up));
                    changed = true;
                }
            }
        } else {
            let name = physical_name(hid_id, dev_path);
            devices.push(serde_json::json!({
                "machine": host,
                "vid": vid_s,
                "pid": pid_s,
                "name": name,
                "serial": "",
                "usb_targets": [],
                "hid_instances": [hid_up],
            }));
            changed = true;
        }
    }
    if changed {
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(bytes) = serde_json::to_vec_pretty(&root) {
            let _ = fs::write(&path, bytes);
        }
    }
}

pub fn known_devices() -> Vec<KnownDevice> {
    #[cfg(test)]
    {
        return read_known_devices_disk();
    }
    #[cfg(not(test))]
    {
        ensure_monitor();
        CACHED_KNOWN.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

pub fn has_known_devices() -> bool {
    !known_devices().is_empty()
}

pub fn clear_known_devices() -> Result<(), String> {
    let path = known_devices_path();
    if path.exists() {
        fs::remove_file(&path).map_err(|e| format!("清空记忆存档失败 · {e}"))?;
    }
    CACHED_KNOWN.lock().unwrap_or_else(|e| e.into_inner()).clear();
    nudge_scan();
    Ok(())
}

pub fn init_monitor() {
    ensure_monitor();
}

pub fn first_scan_done() -> bool {
    #[cfg(test)]
    {
        return true;
    }
    #[cfg(not(test))]
    {
        FIRST_SCAN_DONE.load(std::sync::atomic::Ordering::Acquire)
    }
}

pub fn has_physical_usb_pad() -> bool {
    has_physical_usb_pad_in(&pads())
}

fn has_physical_usb_pad_in(list: &[(String, String)]) -> bool {
    let source_a = mapped::source_hid_id();
    list.iter().any(|(id, _)| {
        let up = id.to_ascii_uppercase();
        if !up.starts_with("HID\\VID_") {
            return false;
        }
        if source_a
            .as_deref()
            .is_some_and(|src| src.eq_ignore_ascii_case(id))
            || up.contains("GIHSRCDS4")
            || up.contains("C1EA054CD4A1")
            || up.contains("A1D44C05EAC1")
            || up.contains("USBIP")
        {
            return false;
        }
        true
    })
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> *mut std::ffi::c_void;
    fn SetEvent(event: *mut std::ffi::c_void) -> i32;
    fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
}

fn signal_switcher_rescan() {
    const EVENT_MODIFY_STATE: u32 = 0x0002;
    let name = wide(&format!(r"Local\SISR.GIH.Rescan.{}", std::process::id()));
    unsafe {
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
        if !h.is_null() {
            let _ = SetEvent(h);
            let _ = CloseHandle(h);
        }
    }
}

pub(crate) fn nudge_scan() {
    ensure_monitor();
    if let Some((lock, cv)) = MONITOR_SIGNAL.get() {
        let mut generation = lock.lock().unwrap_or_else(|e| e.into_inner());
        *generation = generation.wrapping_add(1);
        cv.notify_all();
    }
}

pub(super) fn ensure_monitor() {
    MONITOR_SIGNAL.get_or_init(|| {
        let signal = (Mutex::new(0u64), std::sync::Condvar::new());
        let _ = std::thread::Builder::new()
            .name("hw-monitor".into())
            .spawn(move || {
                let mut tick = 0u64;
                let mut last_physical_ids: Vec<String> = Vec::new();
                loop {
                    reader_task::reap();
                    let pads = output::scan_inventory();
                    if let Some(ref list) = pads {
                        crate::physical::refresh(list);
                        let changed = CACHED_PADS.lock().unwrap_or_else(|e| e.into_inner()).as_ref()!=Some(list);
                        if changed || tick%4==0 {
                            upsert_known_devices_from_pads(list);
                        }
                        let source_a = mapped::source_hid_id();
                        let mut cur_physical_ids: Vec<String> = list
                            .iter()
                            .filter_map(|(id, _)| {
                                if is_virtual_known_id(id)
                                    || source_a
                                        .as_deref()
                                        .is_some_and(|src| src.eq_ignore_ascii_case(id))
                                {
                                    None
                                } else {
                                    Some(id.to_ascii_uppercase())
                                }
                            })
                            .collect();
                        cur_physical_ids.sort();
                        cur_physical_ids.dedup();
                        if switcher::taking() && !switcher::restoring() {
                            let new_arrival = cur_physical_ids
                                .iter()
                                .any(|id| !last_physical_ids.contains(id));
                            if new_arrival {
                                signal_switcher_rescan();
                            }
                            last_physical_ids = cur_physical_ids;
                        } else {
                            last_physical_ids.clear();
                        }
                    }
                    *CACHED_PADS.lock().unwrap_or_else(|e| e.into_inner()) = pads;
                    if tick % 4 == 0 {
                        *CACHED_KNOWN.lock().unwrap_or_else(|e| e.into_inner()) =
                            read_known_devices_disk();
                    }
                    winusb::refresh_output_ready();
                    if tick % 4 == 0 {
                        session::refresh_cached_status();
                    }
                    if tick == 0 {
                        FIRST_SCAN_DONE.store(true, std::sync::atomic::Ordering::Release);
                    }
                    tick = tick.wrapping_add(1);
                    if let Some((lock, cv)) = MONITOR_SIGNAL.get() {
                        let g = lock.lock().unwrap_or_else(|e| e.into_inner());
                        let _ = cv.wait_timeout(g, std::time::Duration::from_millis(250));
                    } else {
                        std::thread::sleep(std::time::Duration::from_millis(250));
                    }
                }
            });
        signal
    });
}

fn cached_pads_opt() -> Option<Vec<(String, String)>> {
    ensure_monitor();
    CACHED_PADS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn pads() -> Vec<(String, String)> {
    #[cfg(test)]
    {
        return checked_pads().unwrap_or_default();
    }
    #[cfg(not(test))]
    {
        cached_pads_opt().unwrap_or_default()
    }
}
fn checked_pads()->Option<Vec<(String,String)>>{
    Some(checked_interfaces(std::ptr::null())?
        .into_iter()
        .filter_map(|path| {
            let id = interface_id(&path)?;
            inspect(&id)?;
            Some((id, path))
        })
        .collect())
}

// Only used with the physical collections returned by pads(). Generic USB
// product names can be identical across DualShock 4, DualSense and Edge.
pub(crate) fn physical_name(id: &str, path: &str) -> String {
    match devices::model(devices::product_id(id)) {
        "Nintendo Switch Pro" => "Switch Pro".into(),
        "Nintendo Switch 2 Pro" => "Switch 2 Pro".into(),
        "实体手柄" if devices::xinput_collection(id) => "Xbox (XInput)".into(),
        "实体手柄" => devices::label(id, path),
        known => known.into(),
    }
}

#[test]
fn physical_label_uses_hardware_not_output_preferences() {
    for (pid, label) in [
        ("09CC", "DualShock 4 (PS4)"),
        ("0CE6", "DualSense (PS5)"),
        ("0DF2", "DualSense Edge"),
    ] {
        assert_eq!(physical_name(&format!(r"HID\VID_054C&PID_{pid}\PAD"), ""), label);
    }
}

// Match the exact interface (including the collection on composite USB devices).
// Never authorize a path merely because a different physical controller is present.
pub(crate) fn wired_ds4(path:&str)->bool{
 let Some(id)=interface_id(path) else{return false};
 Sony::model(&id)==Some(Sony::Ps4) && inspect(&id).is_some_and(|ancestors| ancestors.iter().any(|a|a.starts_with(r"USB\VID_054C&PID_09CC")||a.starts_with(r"USB\VID_054C&PID_05C4")))
}
pub fn verified_source(path: &str) -> bool {
    if path == "Studio/Gordon" {
        return !mapped::source_bridge() && crate::physical::gordon_source();
    }
    if !mapped::source_bridge() && crate::physical::selected_kind() == Some(gordon::TYPE) {
        return false;
    }
    if path == "Studio/XboxRelay" {
        return mapped::source_controller() == Some(crate::controller::Controller::Xbox)
            && mapped::source_active();
    }
    let up = path.to_ascii_uppercase();
    if mapped::source_bridge() {
        return interface_id(path).is_some_and(|id| {
            mapped::source_hid_id()
                .as_deref()
                .is_some_and(|src| id.eq_ignore_ascii_case(src))
        }) || up.contains("C1EA054CD4A1")
            || up.contains("A1D44C05EAC1")
            || up.contains("GIHSRCDS4");
    }
    if ["USBIP", "VIIPER", "VIRTUAL", "VIGEM", "VHCI", "VJOY", "ROOT#", "ROOT\\"]
        .iter()
        .any(|bad| up.contains(bad))
    {
        return false;
    }
    if let Some(id) = interface_id(path) {
        return crate::physical::allows(&id) && inspect(&id).is_some();
    }
    // Non-HID physical controller paths (e.g. XInput / XUSB / XBOXGIP / GameInput):
    // 1. Windows device-interface paths (\\?\USB#VID_, \\?\XBOXGIP#, \\?\XUSB with #{)
    if up.starts_with(r"\\?\")
        && up.contains("#{")
        && (up.starts_with(r"\\?\USB#VID_")
            || up.starts_with(r"\\?\XBOXGIP#")
            || up.starts_with(r"\\?\XUSB"))
    {
        return true;
    }
    // 2. A physical PlayStation or Switch controller does not establish that
    // an anonymous Xbox slot is real. Use the monitor's cached inventory, not
    // another bus enumeration in the engine's verification callback.
    let is_gameinput_id = path.len() == 64 && path.bytes().all(|b| b.is_ascii_hexdigit());
    let xinput = up.strip_prefix("XINPUT#").is_some_and(|slot| {
        matches!(slot, "0" | "1" | "2" | "3")
            && possible_xinput_source(xinput_topology().map(|(_, t)| t))
    });
    (xinput || is_gameinput_id) && !pads().is_empty()
}

fn possible_xinput_source(snapshot: Option<XInputTopology>) -> bool {
    // Do not evict a real XInput controller which was already active when
    // Studio attached its output. Missing inventory alone proves nothing.
    !matches!(snapshot, Some(t) if t.usbip > 0 && t.physical == 0)
}

#[test]
fn anonymous_xinput_cannot_promote_the_only_virtual_xbox_via_a_real_ps_pad() {
    let usb = XInputTopology { usbip: 1, physical: 0, other: 0 };
    assert!(!possible_xinput_source(Some(usb)));
    assert!(!possible_xinput_source(Some(XInputTopology { other: 1, ..usb })));
    assert!(possible_xinput_source(Some(XInputTopology { physical: 1, ..usb })));
    assert!(possible_xinput_source(Some(XInputTopology { physical: 1, usbip: 0, ..usb })));
    assert!(possible_xinput_source(None));
    for path in ["XInput#", "XInput#4", "XInput#00", "XInput#x"] {
        assert!(!verified_source(path));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    Physical,
    UsbIp(i32),
    Unknown,
}
fn relay_serial(id: &str) -> bool {
    // IDs returned by interface_id and ancestry are already uppercase.
    ["C1EA054CD4A1", "A1D44C05EAC1", "GIHSRCDS4"].iter().any(|tag| id.contains(tag))
}

fn origin(id: &str, parents: &[String], usbip: bool) -> Origin {
    // The HID instance can be opaque. The USB parent still carries the
    // private relay serial, even while Windows is withdrawing the collection.
    if relay_serial(id) || parents.iter().any(|p| relay_serial(p)) {
        return Origin::Unknown;
    }
    if !usbip {
        return if physical(parents) {
            Origin::Physical
        } else {
            Origin::Unknown
        };
    }
    match devices::product_id(id) {
        Some((0x045e, 0x028e)) => Origin::UsbIp(0),
        Some((0x054c, 0x09cc | 0x0ce6 | 0x0df2)) => Origin::UsbIp(1),
        Some((0x057e, 0x2009 | 0x2069)) => Origin::UsbIp(2),
        _ => Origin::Unknown,
    }
}

pub(crate) fn preview_origin(path: &str) -> Origin {
    let Some(id) = interface_id(path) else {
        return Origin::Unknown;
    };
    if mapped::source_hid_id()
        .as_deref()
        .is_some_and(|src| src.eq_ignore_ascii_case(&id))
        || (mapped::source_bridge()
            && (id.contains("C1EA054CD4A1")
                || id.contains("A1D44C05EAC1")
                || id.contains("GIHSRCDS4")))
    {
        return Origin::Physical;
    }
    if !interfaces(wide(&id).as_ptr())
        .iter()
        .any(|p| p.eq_ignore_ascii_case(path))
    {
        return Origin::Unknown;
    }
    ancestry(&id).map_or(Origin::Unknown, |(parents, usbip)| {
        origin(&id, &parents, usbip)
    })
}

/// True when `path` is any HID collection (including virtual keyboard/mouse)
/// attached to the local `ROOT\USBIP_WIN2\UDE` virtual USB/IP bus.
pub(crate) fn is_usbip_hid_path(path: &str) -> bool {
    let Some(id) = interface_id(path) else {
        return false;
    };
    is_usbip_node(&id)
}

const OUTPUT_PRODUCTS: [(u16,u16);6] = [
    (0x045e,0x028e), (0x054c,0x09cc), (0x057e,0x2069),
    (0x054c,0x0ce6), (0x054c,0x0df2), (0x057e,0x2009),
];

fn output_device(id: &str) -> Option<i32> {
    if !id.starts_with("USB\\") || relay_serial(id) {
        return None;
    }
    let pair = product(id)?;
    OUTPUT_PRODUCTS.iter().position(|p| *p == pair).map(|i|i as i32)
}

// Query present USB device interfaces, not Steam's virtual XInput slot.
// All six relay identities can share the VID/PID of the game output.
pub(crate) fn windows_outputs() -> Option<Vec<i32>> {
    windows_release_candidates(0)
}

pub(crate) fn windows_release_candidates(strict_mask: i32) -> Option<Vec<i32>> {
    let usb = Guid { a: 0xa5dcbf10, b: 0x6530, c: 0x11d2, d: [0x90,0x1f,0,0xc0,0x4f,0xb9,0x51,0xed] };
    let mut models = Vec::new();
    for path in checked_paths(usb, std::ptr::null())? {
        let Some((node,_)) = path.strip_prefix(r"\\?\").and_then(|s|s.split_once("#{")) else { continue };
        let id = node.replace('#',"\\").to_ascii_uppercase();
        if let Some(model) = output_device(&id) {
            match usbip_origin(&id) {
                Some(true) => models.push(model),
                None if strict_mask & (1 << model) != 0 => return None,
                _ => {}
            }
        }
    }
    Some(models)
}

#[test]
fn distinguish_the_source_from_the_six_game_outputs() {
    for (model, (vendor, product)) in OUTPUT_PRODUCTS.into_iter().enumerate() {
        let tag = if model == 1 { "1111C1EA054CD4A1" } else { "C1EA054CD4A1" };
        let hw = format!("VID_{vendor:04X}&PID_{product:04X}");
        let source=format!(r"USB\{hw}\{tag}");
        let output=format!(r"USB\{hw}\OTHER");
        let hid=format!(r"HID\{hw}\7&TEST&0");
        assert_eq!(output_device(&source),None);
        assert_eq!(origin(&hid, &[source], true), Origin::Unknown);
        assert_eq!(output_device(&output),Some(model as i32));
        assert!(matches!(origin(&hid, &[output], true), Origin::UsbIp(_)));
    }
    assert_eq!(output_device(r"USB\VID_054C&PID_09CC\GIHSRCDS4"),None);
    assert_eq!(output_device(r"USB\VID_054C&PID_09CC\C1EA054CD4A1"),None);
    for (i,(vid,pid)) in OUTPUT_PRODUCTS.iter().enumerate() {
        assert_eq!(output_device(&format!(r"USB\VID_{vid:04X}&PID_{pid:04X}\B")), Some(i as i32));
    }
}

fn is_usbip_node(id: &str) -> bool {
    usbip_origin(id).unwrap_or(false)
}

// On retry, a device that vanished during enumeration has an unknown
// origin. Confirm its absence in a later snapshot before re-attaching.
fn usbip_origin(id: &str) -> Option<bool> {
    unsafe {
        let mut node = 0;
        let mut b = [0u16; 4096];
        if CM_Locate_DevNodeW(&mut node, wide(&id).as_ptr(), 0) != 0 {
            return None;
        }
        for _ in 0..24 {
            let mut next = 0;
            if CM_Get_Parent(&mut next, node, 0) != 0 {
                return None;
            }
            node = next;
            if CM_Get_Device_IDW(node, b.as_mut_ptr(), b.len() as u32, 0) != 0 {
                return None;
            }
            let parent = unwide(&b).to_ascii_uppercase();
            if parent.starts_with(r"HTREE\ROOT\") || parent.starts_with(r"PCI\") {
                return Some(false);
            }
            if parent.starts_with("ROOT\\USB\\") {
                let mut len = (b.len() * 2) as u32;
                if CM_Get_DevNode_Registry_PropertyW(
                    node,
                    2,
                    std::ptr::null_mut(),
                    b.as_mut_ptr(),
                    &mut len,
                    0,
                ) != 0 || len % 2 != 0 {
                    return None;
                }
                let slice = b.get(..len as usize / 2)?;
                return Some(String::from_utf16_lossy(slice)
                        .split('\0')
                        .any(|s| s.eq_ignore_ascii_case(r"ROOT\USBIP_WIN2\UDE")));
            }
        }
        None
    }
}

#[test]
fn same_model_needs_an_identified_bus_for_output() {
    let ps = r"HID\VID_054C&PID_09CC\ABC";
    let real = [r"USB\VID_054C&PID_09CC\A".into(), r"PCI\VEN_8086".into()];
    let root = [r"USB\VID_054C&PID_09CC\B".into(), r"ROOT\USB\0000".into()];
    assert_eq!(origin(ps, &real, false), Origin::Physical);
    assert_eq!(origin(ps, &root, false), Origin::Unknown);
    assert_eq!(origin(ps, &root, true), Origin::UsbIp(1));
    assert_eq!(
        origin(r"HID\VID_054C&PID_09CC0\B", &root, true),
        Origin::Unknown
    );
    assert_eq!(
        origin(r"HID\VID_057E&PID_2069\B", &root, true),
        Origin::UsbIp(2)
    );
    assert_eq!(
        origin(r"HID\VID_045E&PID_028E&IG_00\B", &root, true),
        Origin::UsbIp(0)
    );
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
    for bus in [
        "SWD\\USB",
        "ROOT\\VIGEMBUS",
        "USB\\VIRTUAL",
        "USBIP\\DEV",
        "USB\\VHCI",
        "USB\\VJOY",
    ] {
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

pub fn report() -> String {
    format!("GIH · {}", winusb::status().unwrap_or_else(gih::status))
}

type PadSample = (crate::stick::State, crate::stick::Axes);
#[cfg(test)]
fn decode(b: &[u8]) -> Option<crate::stick::State> {
    decode_sample(b, &[false; crate::stick::COUNT]).map(|(buttons, _)| buttons)
}
fn decode_sample(b: &[u8], old: &crate::stick::State) -> Option<PadSample> {
    let k = match b.first()? {
        1 => 5,
        0x11 => 7,
        _ => return None,
    };
    Some(decode_controls(b.get(k - 4..k)?, b.get(k..k + 3)?, old))
}
fn decode_controls(sticks: &[u8], r: &[u8], old: &crate::stick::State) -> PadSample {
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
    let axes = crate::stick::from_bytes(sticks);
    crate::stick::preview(axes, old, &mut bits);
    (bits, axes)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sony {
    Ps4,
    Ps5,
}
impl Sony {
    fn model(id: &str) -> Option<Self> {
        match devices::product_id(id) {
            Some((0x054c, 0x09cc | 0x05c4)) => Some(Self::Ps4),
            Some((0x054c, 0x0ce6 | 0x0df2)) => Some(Self::Ps5),
            _ => None,
        }
    }

    fn read(self, bytes: &[u8], old: &crate::stick::State) -> Option<(PadSample, Option<Touch>)> {
        // SDL distinguishes a basic Bluetooth packet (sometimes padded out
        // to 78 bytes) from a full USB or enhanced Bluetooth report. Basic
        // reports still contain the mechanical click, but no touch points.
        let start = match (self, bytes.first()?, bytes.len()) {
            (_, 1, 10 | 78) => return Some((decode_sample(bytes, old)?, None)),
            (Self::Ps4, 1, 64 | 128) if bytes[31] & 4 == 0 => 1,
            (Self::Ps5, 1, 64 | 128) => 1,
            (Self::Ps4, 0x11, 78..) if bytes[1] & 0x80 != 0 && valid_bt(bytes) => 3,
            (Self::Ps5, 0x31, 78..) if valid_bt(bytes) => 2,
            _ => return None,
        };
        let body = &bytes[start..];
        let (buttons, contacts) = match self {
            Self::Ps4 => (4, 34),
            Self::Ps5 => (7, 32),
        };
        let mut sample = decode_controls(&body[..4], &body[buttons..buttons + 3], old);
        // DualSense trigger axes precede the buttons. DualShock 4 sends
        // them after the buttons. Preserve both digital and analog presses.
        let triggers = if self == Self::Ps5 { 4 } else { 7 };
        sample.0[15] |= body[triggers] >= 32;
        sample.0[16] |= body[triggers + 1] >= 32;
        let records = body[contacts..contacts + 8].try_into().ok()?;
        let touch = Touch::decode(records, self == Self::Ps5, sample.0[17]);
        Some((sample, Some(touch)))
    }
}

fn valid_bt(bytes: &[u8]) -> bool {
    bytes.len() >= 78 && bytes[74..78] == ds4_input_crc(&bytes[..74]).to_le_bytes()
}

// SDL_hidapi_ps4.c: a Bluetooth state report includes the HIDP header in
// the checksum, but the header is not part of the bytes delivered by HID.
fn ds4_input_crc(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in std::iter::once(0xa1).chain(bytes.iter().copied()) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

fn ds4_sensor_frame(bytes: &[u8]) -> Option<(u16, [u8; 6])> {
    // PS4StatePacket_t starts at byte 1 for USB or byte 3 for enhanced BT.
    // A 10-byte basic report has buttons, but no sensor data. USB receivers
    // can keep sending full-size reports after the controller disconnects.
    let body = match (bytes.first()?, bytes.len()) {
        (1, 64 | 128) if bytes[31] & 4 == 0 => &bytes[1..],
        (0x11, 78..) if bytes[1] & 0x80 != 0 && valid_bt(bytes) => &bytes[3..],
        _ => return None,
    };
    let accel = &body[18..24];
    if accel == [0; 6] || accel == [0xff; 6] {
        return None;
    }
    let stamp = u16::from_le_bytes([body[9], body[10]]);
    Some((stamp, body[12..18].try_into().ok()?))
}

#[derive(Default)]
struct GyroReports {
    last: Option<(Instant, u16, [u8; 6])>,
    confirmed: bool,
}

impl GyroReports {
    fn observe(&mut self, bytes: &[u8], now: Instant) -> bool {
        let Some((stamp, axes)) = ds4_sensor_frame(bytes) else {
            *self = Self::default();
            return false;
        };
        // Require two fresh reports with distinct sensor ticks AND changing
        // gyro samples. A zero-filled gyro next to a working accelerometer is
        // insufficient. Once proven, a stationary pad can legitimately read 0.
        if let Some((when, prior, old)) = self.last {
            if now.duration_since(when).as_millis() >= 500 {
                self.confirmed = false;
            } else if stamp == prior {
                return self.confirmed;
            } else {
                self.confirmed |= axes != old;
            }
        }
        self.last = Some((now, stamp, axes));
        self.confirmed
    }
}

#[derive(Clone, Copy)]
pub(crate) struct RawSample {
    pub preview_buttons:u32,
    pub source_epoch:u64,
    pub model: Sony,
    pub buttons: crate::stick::State,
    pub sticks: crate::stick::Axes,
    pub gyro: bool,
    pub touch: Option<Touch>,
}
impl RawSample {
    fn merge(&mut self, other: Self) {
        self.gyro |= other.gyro;
        self.preview_buttons |= other.preview_buttons;
        crate::stick::strongest(&mut self.sticks, other.sticks);
        for (current, button) in self.buttons.iter_mut().zip(other.buttons) {
            *current |= button;
        }
        if let Some(touch) = other.touch {
            self.touch.get_or_insert_default().consider(touch);
        }
    }
}
mod preview;
mod reader_task;
use preview::PreviewWindow;
type Sample = Arc<Mutex<PreviewWindow>>;
#[derive(Default)]
pub struct Preview {
    direct: winusb::Direct,
    readers: Vec<(String, Sample, reader_task::ReaderTask)>,
}
impl Preview {
    pub fn scan(&mut self) {
        self.readers.retain(|(_, _, t)| !t.is_finished());
        let inventory = cached_pads_opt();
        self.direct.scan(inventory.as_ref().map(|v| !v.is_empty()));
        if mapped::source_bridge() || switcher::taking() || switcher::restoring() {
            self.readers.clear();
            return;
        }
        let Some(inventory)=inventory else {return};
        self.readers.retain(|(old,_,_)|inventory.iter().any(|(id,_)|id==old));
        for (id, path) in inventory {
            let Some(model) = Sony::model(&id) else {
                continue;
            };
            if self.readers.iter().any(|r| r.0 == id) {
                continue;
            }
            let kind=match devices::product_id(&id) {
                Some((0x054c,0x0df2))=>7,
                Some((0x054c,0x0ce6))=>6,
                _=>1,
            };
            let sample = Sample::default();
            let sink = Arc::downgrade(&sample);
            let selected_id=id.clone();
            let t = reader_task::ReaderTask::start(&id,move |stop| {
                use std::io::Read;
                let Ok(mut file) = fs::OpenOptions::new().read(true).share_mode(3).open(path)
                else {
                    return;
                };
                let mut b = [0u8; 256];
                let mut prior = [false; crate::stick::COUNT];
                let mut ms_ref = crate::motion_ms::mouse::Reference::default();
                let mut reports = GyroReports::default();
                while !stop.load(std::sync::atomic::Ordering::Acquire) && let Ok(n) = file.read(&mut b) {
                    if n == 0 {
                        break;
                    }
                    let Some(state) = sink.upgrade() else { break };
                    if let Some(((buttons, sticks), touch)) = model.read(&b[..n], &prior) {
                        prior = buttons;
                        let now = Instant::now();
                        let gyro = model == Sony::Ps4 && reports.observe(&b[..n], now);
                        if !mapped::source_bridge() && crate::physical::allows(&selected_id) {
                            let i=match (model,b[0],n) {
                                (_,1,10|78)=>8, (Sony::Ps5,0x31,_)=>6, (Sony::Ps5,_,_)=>5,
                                (_,0x11,_)=>10, _=>8,
                            };
                            crate::detection::input(b[i],b[i+1]);
                            if crate::motion_ms::enabled() && !switcher::taking() {
                                let offset=match (model,b[0]) {(Sony::Ps4,0x11)=>2,(Sony::Ps5,0x31)=>1,_=>0};
                                if n>=64+offset {
                                    let mut raw=[0u8;64];
                                    raw[0]=1;
                                    raw[1..].copy_from_slice(&b[1+offset..64+offset]);
                                    if model==Sony::Ps5 {raw=usb_transport::translate_dualsense(&raw,None);}
                                    ms_ref.observe(&raw,None,None,true,preview::extra_buttons(kind,&b[..n]));
                                }
                            }
                        }
                        if let Ok(mut s) = state.lock() {
                            s.publish(
                                now,
                                RawSample {
                                    source_epoch:0,
                                    preview_buttons:preview::extra_buttons(kind,&b[..n]),
                                    model,
                                    buttons,
                                    sticks,
                                    gyro,
                                    touch,
                                },
                            );
                        }
                    }
                }
            });
            if let Some(t)=t {self.readers.push((id, sample, t));}
        }
    }
    pub fn state(&self) -> Option<RawSample> {
        self.read(None)
    }
    pub fn read(&self,mut events:Option<&mut Vec<RawSample>>) -> Option<RawSample> {
        if let Some(s) = self.direct.read(events.as_deref_mut()) { return Some(s); }
        if mapped::source_bridge() || switcher::taking() || switcher::restoring() { return None; }
        let mut result: Option<RawSample> = None;
        for (id, s, reader) in &self.readers {
            if !crate::physical::allows(id) {
                if let Ok(mut window) = s.lock() { window.read(Some(&mut Vec::new())); }
                continue;
            }
            // A disconnected reader must not leave the previous position on screen
            // until the next scan or the stale-sample timeout.
            if reader.is_finished() {
                continue;
            }
            if let Ok(mut guard) = s.lock()
                && let Some(sample) = guard.read(events.as_deref_mut())
            {
                if let Some(prev) = &mut result {
                    prev.merge(sample);
                } else {
                    result = Some(sample);
                }
            }
        }
        // Parallel readers each expose a complete state. Never replay one
        // controller's release as an event for a different controller.
        if self.readers.iter().filter(|(id,_,_)|crate::physical::allows(id)).count()>1 && let Some(out)=events { out.clear(); }
        result
    }
}
#[test]
fn gyro_model_requires_hardware_fields() {
    assert_eq!(
        Sony::model(r"HID\VID_054C&PID_05C4&MI_00\ABC"),
        Some(Sony::Ps4)
    );
    assert_eq!(
        Sony::model(r"HID\{UUID}_VID&0002054C_PID&09CC\ABC"),
        Some(Sony::Ps4)
    );
    assert_eq!(
        Sony::model(r"HID\VID_054C&PID_0CE6&MI_03\ABC"),
        Some(Sony::Ps5)
    );
    assert_eq!(
        Sony::model(r"HID\{UUID}_VID&0002054C_PID&0DF2\ABC"),
        Some(Sony::Ps5)
    );
    assert_eq!(Sony::model(r"HID\VID_0010&PID_05C4\054C"), None);
    assert_eq!(Sony::model(r"HID\VID_054C&PID_09CC0\ABC"), None);
}

#[test]
fn sony_touch_usb_and_bluetooth_decode_the_same_control_and_finger_positions() {
    for (model, id, start, buttons, points, y) in [
        (Sony::Ps4, 1, 1usize, 4, 34, 460u16),
        (Sony::Ps4, 0x11, 3, 4, 34, 460),
        (Sony::Ps5, 1, 1, 7, 32, 535),
        (Sony::Ps5, 0x31, 2, 7, 32, 535),
    ] {
        let old = [false; crate::stick::COUNT];
        let mut report = vec![0u8; if id == 1 { 64 } else { 78 }];
        report[0] = id;
        if id == 0x11 {
            report[1] = 0x80;
        }
        report[start..start + 4].fill(128);
        report[start + buttons] = 0x28;
        let pos = start + points;
        report[pos..pos + 8].copy_from_slice(&[
            0x80,
            0,
            0,
            0,
            2,
            0xc0,
            (y as u8) << 4 | 3,
            (y >> 4) as u8,
        ]);
        for click in [false, true] {
            report[start + buttons + 2] = if click { 2 } else { 0 };
            if id != 1 {
                let crc = ds4_input_crc(&report[..74]);
                report[74..78].copy_from_slice(&crc.to_le_bytes());
            }
            let ((keys, sticks), touch) = model.read(&report, &old).unwrap();
            assert!(keys[0]);
            assert_eq!(keys[17], click);
            assert_eq!(sticks, [0; 4]);
            let touch = touch.unwrap();
            assert_eq!(touch.fingers, [Some((0.5, 0.5)), None]);
            assert_eq!(touch.halves(), [false, true]);
            assert_eq!(touch.click, click);
        }
        assert!(model.read(&report[..9], &old).is_none());
        if id != 1 {
            report[pos + 4] ^= 0x80;
            assert!(model.read(&report, &old).is_none());
        }
    }
}

#[test]
fn basic_reports_have_a_click_only_and_disconnected_receivers_have_no_sample() {
    let mut report = [0u8; 78];
    report[0] = 1;
    report[7] = 2;
    let old = [false; crate::stick::COUNT];
    for model in [Sony::Ps4, Sony::Ps5] {
        for len in [10, 78] {
            let ((keys, _), touch) = model.read(&report[..len], &old).unwrap();
            assert!(keys[17]);
            assert!(touch.is_none());
        }
    }
    report[31] = 4;
    assert!(Sony::Ps4.read(&report[..64], &old).is_none());
}

#[test]
fn ds4_gyro_requires_live_motion_reports() {
    let mut reports = GyroReports::default();
    let now = Instant::now();
    let mut b = [0u8; 64];
    b[0] = 1;
    assert!(!reports.observe(&b[..10], now));
    assert!(!reports.observe(&b, now));
    b[20] = 32; // accelerometer alone
    assert!(!reports.observe(&b, now));
    b[10] = 17;
    assert!(!reports.observe(&b, now));
    b[13] = 3;
    assert!(!reports.observe(&b, now)); // duplicate sensor tick
    b[10] = 18;
    assert!(reports.observe(&b, now));
    b[13] = 0;
    b[10] = 19;
    assert!(reports.observe(&b, now));
    assert!(!reports.observe(&b, now + std::time::Duration::from_millis(501)));
    b[31] = 4; // disconnected receiver
    assert!(ds4_sensor_frame(&b).is_none());
}

#[test]
fn ds4_gyro_rejects_invalid_bluetooth_reports() {
    let mut b = [0u8; 78];
    b[0] = 0x11;
    b[1] = 0x80;
    b[12..14].copy_from_slice(&123u16.to_le_bytes());
    b[15] = 4;
    b[22] = 32;
    // Independent CRC-32 fixture for 0xA1 followed by this report's 74 bytes.
    b[74..].copy_from_slice(&0xc4a0_d5b0u32.to_le_bytes());
    assert_eq!(ds4_sensor_frame(&b), Some((123, [4, 0, 0, 0, 0, 0])));
    assert!(ds4_sensor_frame(&b[..77]).is_none());
    b[15] ^= 1;
    assert!(ds4_sensor_frame(&b).is_none());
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
        let (first, axes) = decode_sample(&bytes, &[false; crate::stick::COUNT]).unwrap();
        assert_eq!(axes, [-32768, 32512, 32512, -32768]);
        assert!(first[7] && first[8] && first[19] && first[20] && first[22] && first[25]);
        assert_eq!(first.iter().filter(|x| **x).count(), 6);
        bytes[offset..offset + 4].fill(128);
        bytes[offset + 5] = 0;
        let (center, axes) = decode_sample(&bytes, &first).unwrap();
        assert!(!center.iter().any(|v| *v));
        assert_eq!(axes, [0; 4]);
    }
}

pub fn ps5_path(path:&str)->bool{
 matches!(interface_id(path).and_then(|id|product(&id)),Some((0x054c,0x0ce6|0x0df2)))
}

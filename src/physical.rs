//! Select a native input by its HID collection, never by enumeration order.
//! Only the Steam adapter translates a collection to a Steam device slot.
use crate::hid;
use serde_json::{Value, json};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering::SeqCst},
};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Device {
    id: String,
    name: String,
    vid: u16,
    pid: u16,
    serial: String,
    parent: Option<String>,
}

impl Device {
    fn family(&self) -> (u16, u16) {
        match (self.vid, self.pid) {
            (0x054c, 0x05c4 | 0x09cc) => (0x054c, 0x09cc),
            (0x28de, 0x1102 | 0x1142) => (0x28de, 0x1102),
            pair => pair,
        }
    }
    fn target(&self, peers: &[Device]) -> Value {
        let serial = if peers.iter().filter(|d| d.family() == self.family()).count() > 1 {
            self.serial.as_str()
        } else {
            ""
        };
        json!({"vid":self.vid,"pid":self.pid,"serial":serial,"token":self.id})
    }
}
#[derive(Default)]
struct Inventory {
    devices: Vec<Device>,
    active: Option<String>,
    active_parent: Option<String>,
    busy: bool,
    error: Option<String>,
    // Do not silently adopt a different controller on unplug.
}
impl Inventory {
    fn update(&mut self, mut devices: Vec<Device>) -> bool {
        devices.sort_by(|a, b| a.id.cmp(&b.id));
        devices.dedup_by(|a, b| a.id == b.id);
        if self.devices == devices {
            return false;
        }
        if self.active.is_none() && devices.len() == 1 {
            self.active = Some(devices[0].id.clone());
        }
        if let Some(selected) = devices.iter().find(|d| Some(&d.id) == self.active.as_ref()) {
            self.active_parent = selected.parent.clone();
        } else if let Some(parent) = &self.active_parent {
            let mut matches = devices.iter().filter(|d| d.parent.as_ref() == Some(parent));
            if let (Some(device), None) = (matches.next(), matches.next()) {
                self.active = Some(device.id.clone());
            }
        }
        self.devices = devices;
        true
    }
    fn selected(&self) -> Option<&Device> {
        self.devices
            .iter()
            .find(|d| Some(&d.id) == self.active.as_ref())
    }
}
static STATE: Mutex<Inventory> = Mutex::new(Inventory {
    devices: Vec::new(),
    active: None,
    active_parent: None,
    busy: false,
    error: None,
});
static REV: AtomicU64 = AtomicU64::new(0);
static GAME: AtomicBool = AtomicBool::new(false);
static APPLY: AtomicBool = AtomicBool::new(false);
fn state() -> std::sync::MutexGuard<'static, Inventory> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn revision() -> u64 {
    REV.load(SeqCst)
}
pub(crate) fn game_mode(game: bool) {
    GAME.store(game, SeqCst)
}
pub(crate) fn take_error() -> Option<String> {
    state().error.take()
}
pub(crate) fn take_apply() -> bool {
    APPLY.swap(false, SeqCst)
}
pub(crate) fn busy() -> bool {
    state().busy
}

// Only request the serial on a background hardware scan. Some Bluetooth
// drivers expose no serial at all. Never substitute the Windows instance ID.
fn serial(path: &str) -> String {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    #[link(name = "hid")]
    unsafe extern "system" {
        fn HidD_GetSerialNumberString(
            h: *mut std::ffi::c_void,
            b: *mut std::ffi::c_void,
            n: u32,
        ) -> u8;
    }
    let Ok(file) = std::fs::OpenOptions::new()
        .read(true)
        .access_mode(0)
        .share_mode(3)
        .open(path)
    else {
        return String::new();
    };
    let mut buf = [0u16; 126];
    if unsafe { HidD_GetSerialNumberString(file.as_raw_handle(), buf.as_mut_ptr().cast(), 252) }
        == 0
    {
        return String::new();
    }
    let s = String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())]);
    s.trim().to_owned()
}
pub(crate) fn refresh(pads: &[(String, String)]) {
    let gordon = hid::gordon::devices();
    let old = state().devices.clone();
    let mut items = Vec::new();
    for (id, path) in pads.iter().chain(gordon.iter()) {
        let Some((vid, pid)) = hid::product(id) else {
            continue;
        };
        if let Some(d) = old.iter().find(|d| d.id == *id) {
            items.push(d.clone());
            continue;
        }
        let sc = vid == 0x28de && matches!(pid, 0x1102 | 0x1142);
        items.push(Device {
            id: id.clone(),
            parent: hid::xinput_parent(id),
            name: if sc {
                hid::gordon::NAME.into()
            } else {
                hid::physical_name(id, path)
            },
            vid,
            pid,
            serial: if sc { String::new() } else { serial(path) },
        });
    }
    let mut s = state();
    if s.update(items) {
        REV.fetch_add(1, SeqCst);
    }
}
pub(crate) fn allows(id: &str) -> bool {
    let s = state();
    if s.active.is_none() && s.devices.is_empty() {
        return true;
    }
    s.active
        .as_deref()
        .is_some_and(|a| a.eq_ignore_ascii_case(id))
}
pub(crate) fn filtered() -> Vec<(String, String)> {
    hid::pads()
        .into_iter()
        .filter(|(id, _)| allows(id))
        .collect()
}
// SDL exposes the mapped Gordon slot without its Windows HID path.
// Only a unique, active native channel can prove ownership of this slot.
pub(crate) fn gordon_source() -> bool {
    let s = state();
    !s.busy && s.selected().is_some_and(|d| d.family() == (0x28de, 0x1102))
        && s.devices.iter().filter(|d| d.family() == (0x28de, 0x1102)).count() == 1
}

pub(crate) fn selected_xinput_parent() -> Option<String> {
    state().active_parent.clone()
}

pub(crate) fn selected_kind() -> Option<&'static str> {
    let s = state();
    match s.selected()?.family() {
        (0x28de, 0x1102) => Some(hid::gordon::TYPE),
        (0x054c, 0x09cc) => Some("controller_ps4"),
        (0x054c, 0x0ce6 | 0x0df2) => Some("controller_ps5"),
        (0x057e, 0x2009) => Some("controller_switch_pro"),
        (0x057e, 0x2069) => Some("controller_switch2_pro"),
        (0x045e, _) => Some("controller_xbox360"),
        _ => None,
    }
}
pub(crate) fn sdl_allowed(path: &str, vendor: u16, product: u16) -> bool {
    let s = state();
    if s.active.is_none() && s.devices.is_empty() {
        return true;
    }
    let Some(sel) = s.selected() else {
        return false;
    };
    if sel.vid == 0x28de {
        return false;
    }
    if let Some(id) = hid::interface_id(path) {
        return id == sel.id;
    }
    if s.devices.len() == 1 {
        return true;
    }
    (vendor, product) == (sel.vid, sel.pid)
        && s.devices
            .iter()
            .filter(|d| (d.vid, d.pid) == (vendor, product))
            .count()
            == 1
}
pub(crate) fn choices() -> Vec<(String, String, bool)> {
    let s = state();
    let mut result = Vec::new();
    for (i, d) in s.devices.iter().enumerate() {
        let name = if s.devices.iter().filter(|p| p.name == d.name).count() > 1 {
            let n = s.devices[..i].iter().filter(|p| p.name == d.name).count() + 1;
            format!("{} #{}", d.name, n)
        } else {
            d.name.clone()
        };
        result.push((d.id.clone(), name, s.active.as_ref() == Some(&d.id)));
    }
    result
}

pub(crate) fn target() -> Value {
    if hid::mapped::source_bridge() {
        return Value::Null;
    }
    let s = state();
    if let Some(sel) = s.selected() {
        return sel.target(&s.devices);
    }
    if s.active.is_some() || !s.devices.is_empty() {
        return json!({"vid":-1,"pid":-1,"token":"none","serial":""});
    }
    Value::Null
}
pub(crate) fn choose(id: &str) -> Result<(), String> {
    if hid::mapped::source_bridge()
        || hid::switcher::transitioning()
        || hid::switcher::taking()
        || hid::switcher::is_hidhide_only()
        || hid::switcher::restoring()
    {
        return Err("请先在手柄访问中恢复直接访问，再切换真实手柄".into());
    }
    let mut s = state();
    if s.busy {
        return Err("手柄切换进行中".into());
    }
    let next = s
        .devices
        .iter()
        .find(|d| d.id == id)
        .ok_or("手柄列表已变化，请重新选择")?
        .clone();
    if s.active.as_deref() == Some(id) {
        return Ok(());
    }
    let previous = s.selected().map(|d| d.target(&s.devices));
    let destination = next.target(&s.devices);
    let game = GAME.load(SeqCst);
    let version = revision();
    s.busy = true;
    drop(s);
    let job = std::thread::Builder::new()
        .name("physical-selection".into())
        .spawn(move || {
            let outcome =
                crate::steam::switch_physical(game, version, previous, destination, || {
                    let mut s = state();
                    if version != revision()
                        || game != GAME.load(SeqCst)
                        || !s.devices.contains(&next)
                    {
                        return Err("手柄列表已变化，请重新选择".into());
                    }
                    s.active_parent = next.parent;
                    s.active = Some(next.id);

                    REV.fetch_add(1, SeqCst);
                    APPLY.store(true, SeqCst);
                    Ok(())
                });
            let mut s = state();
            s.busy = false;
            if let Err(e) = outcome {
                s.error = Some(e)
            }
        });
    if job.is_err() {
        state().busy = false;
        return Err("无法启动手柄切换任务".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pad(id: &str) -> Device {
        Device {
            id: id.into(),
            parent: None,
            name: "PS".into(),
            vid: 0x054c,
            pid: 0x09cc,
            serial: String::new(),
        }
    }
    #[test]
    fn xinput_renumbering_only_follows_one_matching_usb_parent() {
        let mut s = Inventory::default();
        let xbox = |id: &str, parent: &str| Device { parent: Some(parent.into()), ..pad(id) };
        s.update(vec![xbox("IG_02", "port-a")]);
        s.update(vec![]);
        s.update(vec![xbox("IG_01", "port-b")]);
        assert!(s.selected().is_none());
        s.update(vec![xbox("IG_03", "port-a"), xbox("IG_04", "port-a")]);
        assert!(s.selected().is_none());
        s.update(vec![xbox("IG_03","port-a"), xbox("IG_01","port-b")]);
        assert_eq!(s.selected().unwrap().id,"IG_03");
    }
    #[test]
    fn never_switch_on_reorder_or_unplug() {
        let mut s = Inventory::default();
        s.update(vec![pad("b")]);
        s.update(vec![pad("a"), pad("b")]);
        assert_eq!(s.selected().unwrap().id, "b");
        assert!(!s.update(vec![pad("b"), pad("a")]));
        s.update(vec![pad("a")]);
        assert!(s.selected().is_none());
        s.update(vec![pad("b"), pad("a")]);
        assert_eq!(s.selected().unwrap().id, "b");
    }
    #[test]
    fn simultaneous_connections_require_selection() {
        let mut s = Inventory::default();
        s.update(vec![pad("a"), pad("b")]);
        assert!(s.selected().is_none());
    }
}

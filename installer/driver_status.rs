//! Shared by Setup and Studio. Never open the exclusive HidHide handle just to
//! paint a status badge. A .sys file or a service key may outlive the product.
use std::ffi::c_void;
use std::ptr::{null, null_mut};

type Handle = *mut c_void;
const HKLM: isize = 0x8000_0002u32 as i32 as isize;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn QueryDosDeviceW(name: *const u16, buf: *mut u16, size: u32) -> u32;
}
#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenSCManagerW(machine: *const u16, db: *const u16, access: u32) -> Handle;
    fn OpenServiceW(scm: Handle, name: *const u16, access: u32) -> Handle;
    fn QueryServiceStatus(service: Handle, status: *mut [u32; 7]) -> i32;
    fn CloseServiceHandle(handle: Handle) -> i32;
    fn RegGetValueW(
        key: isize,
        sub: *const u16,
        name: *const u16,
        flags: u32,
        typ: *mut u32,
        data: *mut u8,
        bytes: *mut u32,
    ) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub enum State {
    Ready,
    Missing,
    Incomplete,
    Restart,
    #[default]
    Unknown,
}

struct Service(Handle);
impl Drop for Service {
    fn drop(&mut self) {
        unsafe {
            CloseServiceHandle(self.0);
        }
    }
}

fn service(name: &str) -> State {
    let manager = unsafe { OpenSCManagerW(null(), null(), 1) };
    if manager.is_null() {
        return State::Unknown;
    }
    let manager = Service(manager);
    let handle = unsafe { OpenServiceW(manager.0, wide(name).as_ptr(), 4) };
    if handle.is_null() {
        return match std::io::Error::last_os_error().raw_os_error() {
            Some(1060) => State::Missing,
            Some(1072) => State::Restart,
            _ => State::Unknown,
        };
    }
    let handle = Service(handle);
    let mut status = [0u32; 7]; // SERVICE_STATUS
    if unsafe { QueryServiceStatus(handle.0, &mut status) } == 0 {
        return State::Unknown;
    }
    if status[1] == 4 {
        State::Ready
    } else {
        State::Incomplete
    }
}

fn pair(first: State, second: State) -> State {
    use State::*;
    match (first, second) {
        (Restart, _) | (_, Restart) => Restart,
        (Ready, Ready) => Ready,
        (Missing, Missing) => Missing,
        (Unknown, _) | (_, Unknown) => Unknown,
        _ => Incomplete,
    }
}

// Same interface as VIIPER's getDeviceInterfacePath. A loaded kernel
// service can outlive removal of the virtual host controller until reboot.
#[repr(C)]
struct Guid {
    a: u32,
    b: u16,
    c: u16,
    d: [u8; 8],
}

#[link(name = "cfgmgr32", kind = "raw-dylib")]
unsafe extern "system" {
    fn CM_Get_Device_Interface_List_SizeW(
        len: *mut u32, class: *const Guid, device: *const u16, flags: u32,
    ) -> u32;
}

fn vhci() -> State {
    // {b4030c06-dc5f-4fcc-87eb-e5515a0935c0}, little endian Windows GUID.
    let class = Guid {
        a: 0xb4030c06,
        b: 0xdc5f,
        c: 0x4fcc,
        d: [0x87, 0xeb, 0xe5, 0x51, 0x5a, 0x09, 0x35, 0xc0],
    };
    let mut len = 0;
    match unsafe { CM_Get_Device_Interface_List_SizeW(&mut len, &class, null(), 0) } {
        0 if len > 1 => State::Ready,
        0 => State::Missing,
        _ => State::Unknown,
    }
}

fn usbip_service(name: &str) -> State {
    let key = wide(&format!(r"SYSTEM\CurrentControlSet\Services\{name}"));
    let mut flag = 0u32;
    let mut bytes = 4;
    let rc = unsafe {
        RegGetValueW(HKLM, key.as_ptr(), wide("DeleteFlag").as_ptr(), 0x10,
            null_mut(), (&mut flag as *mut u32).cast(), &mut bytes)
    };
    match rc {
        0 if flag != 0 => State::Restart,
        0 | 2 | 3 => service(name),
        _ => State::Unknown,
    }
}

pub fn usbip() -> State {
    let services = pair(usbip_service("usbip2_ude"), usbip_service("usbip2_filter"));
    pair(services, vhci())
}

fn filter_attached() -> State {
    let key =
        wide(r"SYSTEM\CurrentControlSet\Control\Class\{745A17A0-74D3-11D0-B6FE-00A0C90F57DA}");
    let mut filters = [0u16; 4096];
    let mut size = std::mem::size_of_val(&filters) as u32;
    let rc = unsafe {
        RegGetValueW(
            HKLM,
            key.as_ptr(),
            wide("UpperFilters").as_ptr(),
            0x20,
            null_mut(),
            filters.as_mut_ptr().cast(),
            &mut size,
        )
    };
    match rc {
        2 | 3 => State::Missing,
        0 if size as usize <= std::mem::size_of_val(&filters) => {
            if filters[..size as usize / 2]
                .split(|&c| c == 0)
                .any(|name| String::from_utf16_lossy(name).eq_ignore_ascii_case("HidHide"))
            {
                State::Ready
            } else {
                State::Missing
            }
        }
        _ => State::Unknown,
    }
}

fn control() -> State {
    let mut buffer = [0u16; 512];
    if unsafe {
        QueryDosDeviceW(
            wide("HidHide").as_ptr(),
            buffer.as_mut_ptr(),
            buffer.len() as u32,
        )
    } != 0
    {
        return State::Ready;
    }
    match std::io::Error::last_os_error().raw_os_error() {
        Some(2 | 3 | 55 | 1167) => State::Missing,
        _ => State::Unknown,
    }
}

pub fn hidhide() -> State {
    pair(filter_attached(), control())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_pair_is_not_a_healthy_install() {
        use State::*;
        for a in [Missing, Ready, Incomplete, Unknown] {
            for b in [Missing, Ready, Incomplete, Unknown] {
                assert_eq!(pair(a, b) == Ready, a == Ready && b == Ready);
                assert_eq!(pair(a, b) == Missing, a == Missing && b == Missing);
            }
        }
    }
    #[test]
    fn removed_bus_never_looks_ready_even_when_drivers_are_loaded() {
        use State::*;
        assert_eq!(pair(pair(Ready, Ready), Missing), Incomplete);
        assert_eq!(pair(pair(Restart, Ready), Missing), Restart);
        assert_eq!(pair(pair(Ready, Restart), Ready), Restart);
        assert_eq!(pair(pair(Missing, Missing), Missing), Missing);
        assert_eq!(pair(pair(Ready, Ready), Ready), Ready);
    }

    #[test]
    fn read_only_inventory() {
        println!(
            "HidHide service {:?}, filter {:?}, control {:?}, combined {:?}; USB/IP {:?}",
            service("HidHide"),
            filter_attached(),
            control(),
            hidhide(),
            usbip()
        );
    }
}

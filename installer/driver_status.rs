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

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum State {
    Ready,
    Missing,
    Incomplete,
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
        (Ready, Ready) => Ready,
        (Missing, Missing) => Missing,
        (Unknown, _) | (_, Unknown) => Unknown,
        _ => Incomplete,
    }
}

pub fn usbip() -> State {
    // mausbip is shipped by Windows, not by usbip-win2.
    pair(service("usbip2_ude"), service("usbip2_filter"))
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

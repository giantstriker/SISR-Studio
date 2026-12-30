//! Setup, uninstall and the Components page must agree about the product
//! they operate on. Never execute a registry command line or an unverified ID.
use std::ffi::c_void;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};

type Handle = *mut c_void;
const HKLM: Handle = 0x8000_0002u32 as i32 as isize as Handle;
#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegOpenKeyExW(hkey: Handle, sub: *const u16, opt: u32, sam: u32, out: *mut Handle) -> i32;
    fn RegEnumKeyExW(
        hkey: Handle,
        idx: u32,
        name: *mut u16,
        len: *mut u32,
        res: *mut u32,
        cls: *mut u16,
        cls_len: *mut u32,
        ft: *mut c_void,
    ) -> i32;
    fn RegGetValueW(
        key: isize,
        sub: *const u16,
        name: *const u16,
        flags: u32,
        typ: *mut u32,
        data: *mut u8,
        bytes: *mut u32,
    ) -> i32;
    fn RegCloseKey(hkey: Handle) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateMutexW(attr: *const c_void, owner: i32, name: *const u16) -> Handle;
    fn WaitForSingleObject(handle: Handle, ms: u32) -> u32;
    fn ReleaseMutex(handle: Handle) -> i32;
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

struct Key(Handle);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

impl Key {
    fn string(&self, child: &[u16], name: &str) -> Option<String> {
        let mut text = [0u16; 512];
        let mut bytes = std::mem::size_of_val(&text) as u32;
        let rc = unsafe {
            RegGetValueW(
                self.0 as isize,
                child.as_ptr(),
                wide(name).as_ptr(),
                2,
                null_mut(),
                text.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        if rc != 0 || bytes < 2 || bytes % 2 != 0 {
            return None;
        }
        String::from_utf16(text.get(..bytes as usize / 2)?)
            .ok()
            .map(|s| s.trim_end_matches('\0').to_owned())
    }
}

fn is_hidhide_msi(guid: &str, display: &str, publisher: &str) -> bool {
    let Some(id) = guid.strip_prefix('{').and_then(|s| s.strip_suffix('}')) else {
        return false;
    };
    if id.len() != 36
        || !id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
    {
        return false;
    }
    let vendor = publisher.trim().to_ascii_lowercase();
    if !matches!(
        vendor.as_str(),
        "nefarius software solutions e.u." | "nefarius software solutions" | "nefarius"
    ) {
        return false;
    }
    let name = display.trim().to_ascii_lowercase();
    let simple = name.strip_prefix(&format!("{vendor} ")).unwrap_or(&name);
    matches!(
        simple,
        "hidhide" | "hidhide (x64)" | "hidhide (x86)" | "hidhide (arm64)"
    )
}

pub(crate) fn hidhide_products() -> Result<Vec<String>, String> {
    let mut out = Vec::<String>::new();
    for reg in [
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    ] {
        let mut root = null_mut();
        match unsafe { RegOpenKeyExW(HKLM, wide(reg).as_ptr(), 0, 0x20019, &mut root) } {
            0 => (),
            2 | 3 => continue,
            e => return Err(format!("无法读取驱动注册信息（{e}）。")),
        }
        let root = Key(root);
        for idx in 0..u32::MAX {
            let mut name = [0u16; 256];
            let mut len = name.len() as u32;
            match unsafe {
                RegEnumKeyExW(
                    root.0,
                    idx,
                    name.as_mut_ptr(),
                    &mut len,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            } {
                259 => break,
                0 => (),
                e => return Err(format!("无法列出驱动注册信息（{e}）。")),
            }
            if len != 38 || name[0] != b'{' as u16 || name[37] != b'}' as u16 {
                continue;
            }
            let key = String::from_utf16_lossy(&name[..38]);
            if let (Some(display), Some(vendor)) = (
                root.string(&name, "DisplayName"),
                root.string(&name, "Publisher"),
            ) && is_hidhide_msi(&key, &display, &vendor)
                && !out.iter().any(|id| id.eq_ignore_ascii_case(&key))
            {
                out.push(key);
            }
        }
    }
    Ok(out)
}

// The Switcher takes this same mutex during restore. Call only after it exits,
// and drop the lock before any subsequent restore. ReleaseMutex is thread-bound.
pub(crate) struct DriverGate(OwnedHandle, std::marker::PhantomData<*mut ()>);
impl Drop for DriverGate {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.0.as_raw_handle());
        }
    }
}
impl DriverGate {
    pub(crate) fn acquire() -> Result<Self, String> {
        Self::acquire_named(r"Global\SISR.GIH.Switch.v1")
    }
    fn acquire_named(name: &str) -> Result<Self, String> {
        let raw = unsafe { CreateMutexW(null(), 0, wide(name).as_ptr()) };
        if raw.is_null() {
            return Err("无法检查驱动切换状态。".into());
        }
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        match unsafe { WaitForSingleObject(raw, 0) } {
            0 | 0x80 => Ok(Self(handle, std::marker::PhantomData)),
            _ => Err("另一手柄会话正在运行，请先正常退出再重试。".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hidhide_has_to_be_the_vendor_driver_and_a_real_product_code() {
        let guid = "{00000000-0000-0000-0000-000000000000}";
        let vendor = "Nefarius Software Solutions e.U.";
        assert!(is_hidhide_msi(guid, "HidHide", vendor));
        assert!(is_hidhide_msi(
            guid,
            &format!("{vendor} HidHide (x64)"),
            vendor
        ));
        assert!(!is_hidhide_msi("{other}", "HidHide", vendor));
        assert!(!is_hidhide_msi(guid, "Other HidHide", vendor));
        assert!(!is_hidhide_msi(guid, "HidHide", "Other"));
    }

    #[test]
    fn installed_products_are_unique_and_well_formed() {
        let codes = hidhide_products().unwrap();
        println!("HidHide MSI registrations: {}", codes.len());
        for (i, id) in codes.iter().enumerate() {
            assert!(is_hidhide_msi(id, "HidHide", "Nefarius"));
            assert!(!codes[..i].iter().any(|p| p.eq_ignore_ascii_case(id)));
        }
    }

    #[test]
    fn driver_job_does_not_preempt_an_active_lease_and_releases_on_exit() {
        let key = format!(r"Local\SISR.Test.DriverGuard.{}", std::process::id());
        let guard = DriverGate::acquire_named(&key).unwrap();
        let blocked = || {
            std::thread::scope(|s| {
                s.spawn(|| DriverGate::acquire_named(&key).is_err())
                    .join()
                    .unwrap()
            })
        };
        assert!(blocked());
        drop(guard);
        assert!(!blocked());
    }
}

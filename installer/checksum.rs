//! Verify the embedded ZIP before closing Studio or running any driver helper.
//! This catches damage to the archive, not replacement of the whole installer.
use std::ffi::c_void;
use std::io::Read;
use std::ptr::{null, null_mut};

type Handle = *mut c_void;
#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptOpenAlgorithmProvider(
        alg: *mut Handle,
        name: *const u16,
        implementation: *const u16,
        flags: u32,
    ) -> i32;
    fn BCryptCloseAlgorithmProvider(alg: Handle, flags: u32) -> i32;
    fn BCryptCreateHash(
        alg: Handle,
        hash: *mut Handle,
        object: *mut u8,
        object_len: u32,
        key: *const u8,
        key_len: u32,
        flags: u32,
    ) -> i32;
    fn BCryptDestroyHash(hash: Handle) -> i32;
    fn BCryptHashData(hash: Handle, data: *const u8, len: u32, flags: u32) -> i32;
    fn BCryptFinishHash(hash: Handle, output: *mut u8, len: u32, flags: u32) -> i32;
}

struct Provider(Handle);
impl Drop for Provider {
    fn drop(&mut self) {
        unsafe {
            BCryptCloseAlgorithmProvider(self.0, 0);
        }
    }
}
struct Hash(Handle);
impl Drop for Hash {
    fn drop(&mut self) {
        unsafe {
            BCryptDestroyHash(self.0);
        }
    }
}
fn checked(status: i32) -> Result<(), String> {
    if status < 0 {
        return Err(format!("无法校验安装包（{status:#x}）。"));
    }
    Ok(())
}

pub(super) fn verify(mut reader: impl Read, expected: Option<&str>) -> Result<(), String> {
    let expected = expected
        .filter(|v| v.len() == 64 && v.bytes().all(|c| c.is_ascii_hexdigit()))
        .ok_or("安装包缺少校验信息，请重新获取完整安装包。")?;
    let name: Vec<u16> = "SHA256\0".encode_utf16().collect();
    let mut alg = null_mut();
    checked(unsafe { BCryptOpenAlgorithmProvider(&mut alg, name.as_ptr(), null(), 0) })?;
    let alg = Provider(alg);
    let mut hash = null_mut();
    // Let Windows allocate the hash object. DestroyHash runs before the provider closes.
    checked(unsafe { BCryptCreateHash(alg.0, &mut hash, null_mut(), 0, null(), 0, 0) })?;
    let hash = Hash(hash);
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let n = match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("读取安装包失败：{e}")),
        };
        checked(unsafe { BCryptHashData(hash.0, buffer.as_ptr(), n as u32, 0) })?;
    }
    let mut digest = [0u8; 32];
    checked(unsafe { BCryptFinishHash(hash.0, digest.as_mut_ptr(), digest.len() as u32, 0) })?;
    let actual = digest
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<String>();
    if !actual.eq_ignore_ascii_case(expected) {
        return Err("安装包校验失败。请重新下载安装包，当前程序和手柄设置均未更改。".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_missing_digest_and_corrupt_or_short_archive() {
        let mut bytes = vec![0x53; 65537];
        let digest = "5f49a38366f9cb33cf82f5978ef199ee3a311e2b72ce76e6887b974e9c7895dc";
        assert!(verify(&bytes[..], Some(digest)).is_ok());
        assert!(verify(&bytes[..], Some(&digest.to_ascii_uppercase())).is_ok());
        assert!(verify(&bytes[..], None).is_err());
        assert!(verify(&bytes[..], Some("not a digest")).is_err());
        assert!(verify(&bytes[..65536], Some(digest)).is_err());
        bytes[65536] ^= 1;
        assert!(verify(&bytes[..], Some(digest)).is_err());
    }
}

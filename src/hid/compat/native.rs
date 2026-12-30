//! HidHide 1.5.230. Only a single transaction holds the exclusive control file.
use super::super::wide;
use super::{Control, Field, Res, Snapshot};
use std::{
    ffi::c_void,
    fs,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
};

#[link(name = "kernel32")]
unsafe extern "system" {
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
    let count = ioctl(f, n, &[], &mut bytes)?;
    if count != needed || !bytes.ends_with(&[0, 0]) {
        return Err("驱动返回的规则列表不完整，请重新读取".into());
    }
    let values = bytes
        .chunks_exact(2)
        .map(|x| u16::from_le_bytes([x[0], x[1]]))
        .collect::<Vec<_>>();
    let s = String::from_utf16(&values).map_err(|_| "驱动列表编码错误")?;
    let body = s.trim_end_matches('\0');
    if body.is_empty() {
        return Ok(Vec::new());
    }
    if body
        .split('\0')
        .any(|item| item.is_empty() || item.chars().any(char::is_control))
    {
        return Err("驱动列表格式无效".into());
    }
    Ok(body.split('\0').map(str::to_owned).collect())
}

fn open_error(code: Option<i32>) -> String {
    match code {
        Some(2 | 3 | 55 | 1167) => "HidHide 未就绪。请在「组件管理」安装 HidHide，再重试。",
        Some(32 | 33 | 170) => "控制接口正被占用。请稍后重试。",
        Some(5) => "控制接口被占用或访问权限不足。请稍后重试。",
        _ => {
            return format!(
                "无法连接手柄访问驱动（Windows 错误 {}）",
                code.unwrap_or_default()
            );
        }
    }
    .into()
}
pub(super) fn driver() -> Result<fs::File, String> {
    // ControlDevice is exclusive. Keep this handle local to a read or transaction.
    fs::OpenOptions::new()
        .read(true)
        .share_mode(7)
        .open(r"\\.\HidHide")
        .map_err(|e| open_error(e.raw_os_error()))
}

fn multi(items: &[String]) -> Res<Vec<u8>> {
    let mut bytes = Vec::new();
    for item in items {
        if item.trim().is_empty() || item.chars().any(char::is_control) {
            return Err("访问路径无效".into());
        }
        for c in wide(item) {
            bytes.extend(c.to_le_bytes());
        }
    }
    // This driver clears a list with a zero-byte SET.
    if !bytes.is_empty() {
        bytes.extend([0, 0]);
    }
    Ok(bytes)
}

impl Control for fs::File {
    fn read(&self) -> Res<Snapshot> {
        let flag = |op| -> Res<bool> {
            let mut b = [0u8];
            if ioctl(self, op, &[], &mut b)? != 1 || b[0] > 1 {
                return Err("访问驱动开关返回值无效".into());
            }
            Ok(b[0] != 0)
        };
        Ok(Snapshot {
            active: flag(2052)?,
            inverse: flag(2054)?,
            pads: list(self, 2050)?,
            apps: list(self, 2048)?,
        })
    }
    fn write(&self, field: Field, to: &Snapshot) -> Res<()> {
        // Journal I/O can outlast a hot-unplug. Check the exact collection
        // again immediately before adding it, never when clearing it.
        if field == Field::Pads && !to.pads.is_empty() {
            let [id] = to.pads.as_slice() else {
                return Err("兼容模式每次只能管理一只实体手柄。".into());
            };
            if !super::super::hidhide::scan()
                .map_err(|e| e.to_string())?
                .iter()
                .any(|p| p.id.eq_ignore_ascii_case(id))
            {
                return Err("所选手柄已断开，正在撤销本次修改。".into());
            }
        }
        let (op, data) = match field {
            Field::Pads => (2051, multi(&to.pads)?),
            Field::Apps => (2049, multi(&to.apps)?),
            Field::Inverse => (2055, vec![u8::from(to.inverse)]),
            Field::Active => (2053, vec![u8::from(to.active)]),
        };
        ioctl(self, op, &data, &mut []).map(|_| ())
    }
}

#[test]
fn list_encoding_and_clear() {
    assert_eq!(multi(&[]).unwrap(), Vec::<u8>::new());
    let expected: Vec<u8> = "手柄\0app\0\0"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    assert_eq!(multi(&["手柄".into(), "app".into()]).unwrap(), expected);
    assert!(multi(&["bad\0app".into()]).is_err());
}

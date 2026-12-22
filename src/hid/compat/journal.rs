//! Exclusive, append-only checkpoints sealed with current-user Windows DPAPI.
//! The file contains only one collection, two expected apps, two original
//! switch values and the endpoints of the last guarded operation.
use super::{Change, Record, Res, Snapshot};
use std::{
    ffi::c_void,
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};

const FORMAT: &str = "Studio.ControllerCompat.1";
const MAX: u64 = 1024 * 1024;
type Frame = (String, String, Vec<String>, bool, bool, [usize; 2]);

#[repr(C)]
struct Blob {
    size: u32,
    bytes: *mut u8,
}

#[link(name = "crypt32")]
unsafe extern "system" {
    fn CryptProtectData(
        input: *const Blob,
        description: *const u16,
        entropy: *const Blob,
        reserved: *mut c_void,
        prompt: *mut c_void,
        flags: u32,
        output: *mut Blob,
    ) -> i32;
    fn CryptUnprotectData(
        input: *const Blob,
        description: *mut *mut u16,
        entropy: *const Blob,
        reserved: *mut c_void,
        prompt: *mut c_void,
        flags: u32,
        output: *mut Blob,
    ) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LocalFree(p: *mut c_void) -> *mut c_void;
}

fn protect(input: &[u8], seal: bool) -> Res<Vec<u8>> {
    use std::ptr::{null, null_mut};
    let blob = |arg: &[u8]| Blob {
        size: arg.len() as u32,
        bytes: arg.as_ptr().cast_mut(),
    };
    let src = blob(input);
    let entropy = blob(FORMAT.as_bytes());
    let mut dst = Blob {
        size: 0,
        bytes: null_mut(),
    };
    const UI_FORBIDDEN: u32 = 1;
    // No machine scope or interactive prompt. DPAPI allocates the result.
    unsafe {
        let ok = if seal {
            CryptProtectData(
                &src,
                null(),
                &entropy,
                null_mut(),
                null_mut(),
                UI_FORBIDDEN,
                &mut dst,
            )
        } else {
            CryptUnprotectData(
                &src,
                null_mut(),
                &entropy,
                null_mut(),
                null_mut(),
                UI_FORBIDDEN,
                &mut dst,
            )
        };
        if ok == 0 || dst.bytes.is_null() {
            return Err("无法验证当前用户的手柄恢复记录，未使用该记录写入。".into());
        }
        let out = std::slice::from_raw_parts(dst.bytes, dst.size as usize).to_vec();
        LocalFree(dst.bytes.cast());
        Ok(out)
    }
}

fn explain(e: std::io::Error) -> String {
    if matches!(e.raw_os_error(), Some(32 | 33 | 80 | 183)) {
        "手柄访问记录正在使用或尚未恢复。".into()
    } else {
        format!("无法访问手柄恢复记录。{e}")
    }
}

pub(super) struct Journal {
    file: File,
    end: u64,
    pub(super) expected: [usize; 2],
}

impl Journal {
    fn file(path: &Path, create: bool) -> Res<File> {
        // Reject a redirected journal, and never truncate another owner's file.
        let f = OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .custom_flags(0x0020_0000)
            .create_new(create)
            .open(path)
            .map_err(explain)?;
        let m = f.metadata().map_err(explain)?;
        if !m.is_file() || m.file_attributes() & 0x400 != 0 || m.len() > MAX {
            return Err("恢复记录不是有效的本地文件。".into());
        }
        Ok(f)
    }

    pub(super) fn begin(path: &Path, plan: &Change) -> Res<Self> {
        fs::create_dir_all(path.parent().ok_or("恢复目录无效。")?).map_err(explain)?;
        let mut item = Self {
            file: Self::file(path, true)?,
            end: 0,
            expected: [0, 0],
        };
        if let Err(e) = item.mark(plan, [0, 0]) {
            drop(item);
            let _ = fs::remove_file(path);
            return Err(e);
        }
        Ok(item)
    }

    pub(super) fn mark(&mut self, plan: &Change, expected: [usize; 2]) -> Res<()> {
        let before = &plan.states[0];
        let data = serde_json::to_vec(&(
            FORMAT,
            &plan.id,
            &plan.apps,
            before.active,
            before.inverse,
            expected,
        ))
        .map_err(|e| e.to_string())?;
        let bytes = protect(&data, true)?;
        let end = self.end + 4 + bytes.len() as u64;
        if end > MAX {
            return Err("恢复记录空间不足，请检查驱动状态。".into());
        }
        self.file.seek(SeekFrom::Start(self.end)).map_err(explain)?;
        self.file
            .write_all(&(bytes.len() as u32).to_le_bytes())
            .and_then(|_| self.file.write_all(&bytes))
            .and_then(|_| self.file.set_len(end))
            .and_then(|_| self.file.sync_all())
            .map_err(explain)?;
        self.end = end;
        self.expected = expected;
        Ok(())
    }

    pub(super) fn open(path: &Path, apps: &[String]) -> Res<Record> {
        let mut file = Self::file(path, false)?;
        let mut raw = Vec::new();
        file.read_to_end(&mut raw).map_err(explain)?;
        let mut end = 0;
        let mut last: Option<Frame> = None;
        const INVALID: &str = "恢复记录无效或与当前应用不匹配，未更改驱动。";
        while raw.len() - end >= 4 {
            let len = u32::from_le_bytes(raw[end..end + 4].try_into().unwrap()) as usize;
            let Some(payload) = raw.get(end + 4..end + 4 + len) else {
                // A partially appended checkpoint cannot have authorized
                // another SET. The previous fully flushed frame still governs.
                break;
            };
            let frame: Frame =
                serde_json::from_slice(&protect(payload, false)?).map_err(|_| INVALID)?;
            if frame.0 != FORMAT
                || frame.2 != apps
                || frame.5[0].abs_diff(frame.5[1]) > 1
                || last
                    .as_ref()
                    .is_some_and(|p| p.1 != frame.1 || p.3 != frame.3 || p.4 != frame.4)
            {
                return Err(INVALID.into());
            }
            last = Some(frame);
            end += 4 + len;
        }
        let (_, id, _, active, inverse, expected) = last.ok_or(INVALID)?;
        let plan = Change::new(
            Snapshot {
                active,
                inverse,
                ..Default::default()
            },
            &id,
            apps,
        )?;
        if expected.iter().any(|&n| n >= plan.states.len()) {
            return Err(INVALID.into());
        }
        Ok(Record {
            plan,
            journal: Self {
                file,
                end: end as u64,
                expected,
            },
        })
    }
}

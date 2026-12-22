//! GamepadHidHide v2. Each [Session] owns one non-inheritable file object.
//! Use [scan] to obtain collection IDs. Keep the session alive while its pad is
//! restricted. Other sessions can use different pads and cannot inspect this one.
mod devices;
mod wire;

pub use devices::{Pad, executable, scan};
use std::{
    ffi::c_void,
    fs::{File, OpenOptions},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    ptr,
};
pub use wire::Rules;
pub type Result<T> = std::result::Result<T, Error>;

/// Stable values mirrored in the C header. Zero is reserved for success.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum ErrorCode {
    NoEndpoint = 1,
    Denied = 2,
    Busy = 3,
    Conflict = 4,
    Invalid = 5,
    Offline = 6,
    Protocol = 7,
    Io = 8,
    Unconfirmed = 9,
    Internal = 10,
}
#[derive(Debug)]
pub struct Error {
    pub code: ErrorCode,
    pub message: String,
}
impl ErrorCode {
    fn error(self, msg: impl Into<String>) -> Error {
        Error {
            code: self,
            message: msg.into(),
        }
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for Error {}
impl From<String> for Error {
    fn from(s: String) -> Self {
        ErrorCode::Invalid.error(s)
    }
}
impl From<&str> for Error {
    fn from(s: &str) -> Self {
        ErrorCode::Invalid.error(s)
    }
}

const ENDPOINT: &str = r"\\.\GamepadHidHide";
const GET: u32 = 0x80016400;
const SET: u32 = 0x8001A404;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetHandleInformation(handle: *mut c_void, flags: *mut u32) -> i32;
    fn DeviceIoControl(
        h: *mut c_void,
        code: u32,
        input: *const u8,
        in_len: u32,
        output: *mut u8,
        out_len: u32,
        got: *mut u32,
        ov: *mut c_void,
    ) -> i32;
}

fn explain(e: std::io::Error) -> Error {
    use ErrorCode::*;
    let (code, message) = match e.raw_os_error() {
        Some(2 | 3) => (
            NoEndpoint,
            "GamepadHidHide 控制口不可用。驱动可能未安装，或没有已附加的受支持手柄",
        ),
        Some(5 | 1314) => (Denied, "访问控制接口需要管理员权限，可继续只读检测实体手柄"),
        Some(32 | 33 | 170) => (Busy, "手柄已由其他会话占用或控制口正忙"),
        Some(1306) => (Conflict, "规则已经改变，请重新读取修订号后再操作"),
        Some(87) => (Invalid, "驱动拒绝了无效的规则参数"),
        Some(55 | 1167) => (Offline, "目标手柄已断开或未通过驱动核验"),
        Some(1 | 50 | 122) => (Protocol, "控制接口协议不兼容"),
        _ => (Io, "无法访问 GamepadHidHide 控制接口"),
    };
    code.error(format!("{message}（{e}）"))
}

fn check_private(file: &File) -> Result<()> {
    let mut flags = 0;
    if unsafe { GetHandleInformation(file.as_raw_handle(), &mut flags) } == 0 {
        return Err(explain(std::io::Error::last_os_error()));
    }
    if flags & 1 != 0 {
        return Err(ErrorCode::Denied.error("不能使用可继承的控制句柄"));
    }
    Ok(())
}

fn open() -> Result<File> {
    // Rust uses non-inheriting security attributes by default. Check the actual
    // handle before any request. Never duplicate it or expose it through the ABI.
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(3)
        .open(ENDPOINT)
        .map_err(explain)?;
    check_private(&file)?;
    Ok(file)
}

trait Control {
    fn snapshot(&self) -> Result<Rules>;
    fn submit(&self, bytes: &[u8]) -> Result<()>;
}
impl Control for File {
    fn snapshot(&self) -> Result<Rules> {
        let mut buf = vec![0u8; wire::MAX];
        let mut got = 0;
        if unsafe {
            DeviceIoControl(
                self.as_raw_handle(),
                GET,
                ptr::null(),
                0,
                buf.as_mut_ptr(),
                buf.len() as u32,
                &mut got,
                ptr::null_mut(),
            )
        } == 0
        {
            return Err(explain(std::io::Error::last_os_error()));
        }
        Rules::decode(
            buf.get(..got as usize)
                .ok_or_else(|| ErrorCode::Protocol.error("驱动响应超出缓冲区"))?,
        )
        .map_err(|e| ErrorCode::Protocol.error(e.message))
    }
    fn submit(&self, bytes: &[u8]) -> Result<()> {
        let mut got = 0;
        if unsafe {
            DeviceIoControl(
                self.as_raw_handle(),
                SET,
                bytes.as_ptr(),
                bytes.len() as u32,
                ptr::null_mut(),
                0,
                &mut got,
                ptr::null_mut(),
            )
        } == 0
        {
            return Err(explain(std::io::Error::last_os_error()));
        }
        Ok(())
    }
}

fn initial(dev: &impl Control) -> Result<()> {
    let rules = dev.snapshot()?;
    if rules.active || !rules.apps.is_empty() || !rules.pads.is_empty() || rules.revision == 0 {
        return Err(ErrorCode::Protocol.error("新会话快照不是空白的 v2 会话，已拒绝操作"));
    }
    Ok(())
}

fn online(ids: &[String], inventory: &[Pad]) -> Result<Vec<String>> {
    ids.iter()
        .map(|id| {
            inventory
                .iter()
                .find(|p| p.id.eq_ignore_ascii_case(id))
                .map(|p| p.id.clone())
                .ok_or_else(|| {
                    ErrorCode::Offline
                        .error(format!("未通过当前实体手柄验证，未写入规则。设备 {id}"))
                })
        })
        .collect()
}

/// Resolve local executable paths to NT paths for display. No driver access.
pub fn plan(revision: u64, id: &str, apps: &[String]) -> Result<Rules> {
    let rule = Rules {
        revision,
        active: true,
        pads: online(&[id.to_owned()], &scan()?)?,
        apps: apps
            .iter()
            .map(|a| devices::executable(a))
            .collect::<Result<_>>()?,
    };
    rule.encode()?;
    Ok(rule)
}

fn commit(dev: &impl Control, mut wanted: Rules) -> Result<Rules> {
    let bytes = wanted.encode()?;
    let actual = dev.snapshot()?;
    if actual.revision != wanted.revision {
        return Err(ErrorCode::Conflict.error(format!(
            "规则已改变，当前修订号为 {}，请先重新读取",
            actual.revision
        )));
    }
    if actual == wanted {
        return Ok(actual);
    }
    if let (Some(old), Some(new)) = (actual.pads.first(), wanted.pads.first())
        && !old.eq_ignore_ascii_case(new)
    {
        return Err("一个会话只能管理一只手柄，请先释放现有手柄或打开新会话".into());
    }
    wanted.revision = wanted.revision.checked_add(1).ok_or("修订号已耗尽")?;
    dev.submit(&bytes)?;
    let saved = dev.snapshot().map_err(|e| {
        ErrorCode::Unconfirmed.error(format!("提交后未能读回规则，操作结果待确认。{e}"))
    })?;
    if saved != wanted {
        return Err(ErrorCode::Unconfirmed
            .error("提交后读回的规则与预期不一致，请重新读取，不会覆盖后续修改"));
    }
    Ok(saved)
}

/// One controller lease. The handle stays in this object, including while paused.
/// Dropping the object closes it without issuing any further write requests.
#[must_use = "dropping the session releases its controller"]
pub struct Session {
    dev: File,
}
impl Session {
    /// Open an empty lease and reject unsupported driver versions before writing.
    pub fn open() -> Result<Self> {
        let dev = open()?;
        // Once opened, an interrupted handshake is not evidence of a missing driver.
        initial(&dev).map_err(|mut e| {
            if e.code == ErrorCode::NoEndpoint {
                e.code = ErrorCode::Io;
            }
            e
        })?;
        Ok(Self { dev })
    }
    /// Read only the rules owned by this session.
    pub fn read(&self) -> Result<Rules> {
        self.dev.snapshot()
    }
    /// Claim one verified controller or replace this controller's allowlist.
    /// This call activates the rule. Apps are absolute local .exe paths.
    pub fn replace(&mut self, revision: u64, id: &str, apps: &[String]) -> Result<Rules> {
        let wanted = plan(revision, id, apps)?;
        commit(&self.dev, wanted)
    }

    /// Pause while retaining ownership or resume after checking the device.
    pub fn set_active(&mut self, revision: u64, active: bool) -> Result<Rules> {
        let mut current = self.read()?;
        if revision != current.revision {
            return Err(ErrorCode::Conflict.error("规则已改变，请先重新读取"));
        }
        if current.pads.is_empty() {
            return Err("此会话没有手柄规则".into());
        }
        if active {
            online(&current.pads, &scan()?)?;
        }
        current.active = active;
        commit(&self.dev, current)
    }

    /// Release the controller while keeping the empty session available.
    pub fn clear(&mut self, revision: u64) -> Result<Rules> {
        commit(
            &self.dev,
            Rules {
                revision,
                ..Rules::default()
            },
        )
    }
    /// Release the controller and close the session. Equivalent to dropping it.
    pub fn close(self) {
        drop(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    #[test]
    fn driver_errors_have_stable_codes() {
        use ErrorCode::*;
        for (n, expected) in [
            (2, NoEndpoint),
            (55, Offline),
            (5, Denied),
            (32, Busy),
            (1306, Conflict),
            (87, Invalid),
            (1167, Offline),
            (50, Protocol),
            (1117, Io),
        ] {
            assert_eq!(explain(std::io::Error::from_raw_os_error(n)).code, expected);
        }
    }
    struct Fake(RefCell<Rules>, bool);
    impl Control for Fake {
        fn snapshot(&self) -> Result<Rules> {
            Ok(self.0.borrow().clone())
        }
        fn submit(&self, bytes: &[u8]) -> Result<()> {
            let mut next = Rules::decode(bytes)?;
            assert_eq!(next.revision, self.0.borrow().revision);
            next.revision += 1;
            if self.1 {
                next.active = false;
            }
            *self.0.borrow_mut() = next;
            Ok(())
        }
    }
    #[test]
    fn fresh_session_requires_empty_v2_rules_and_private_handle() {
        let private = File::open(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap();
        check_private(&private).unwrap();
        assert!(initial(&Fake(RefCell::default(), false)).is_err());
        assert!(initial(&Fake(RefCell::new(wire::sample()), false)).is_err());
        initial(&Fake(
            RefCell::new(Rules {
                revision: 42,
                ..Default::default()
            }),
            false,
        ))
        .unwrap();
    }

    #[test]
    fn lease_edit_can_pause_but_must_clear_before_switching_pads() {
        let old = wire::sample();
        let f = Fake(RefCell::new(old.clone()), false);
        let mut next = old.clone();
        next.pads[0] = r"HID\VID_054C&PID_09CC\456".into();
        assert_eq!(
            commit(&f, next.clone()).unwrap_err().code,
            ErrorCode::Invalid
        );
        assert_eq!(f.snapshot().unwrap(), old);
        let paused = commit(
            &f,
            Rules {
                active: false,
                ..old.clone()
            },
        )
        .unwrap();
        assert!(!paused.active);
        assert_eq!(paused.apps, old.apps);
        assert_eq!(paused.pads, old.pads);
        let empty = commit(
            &f,
            Rules {
                revision: paused.revision,
                ..Default::default()
            },
        )
        .unwrap();
        next.revision = empty.revision;
        assert_eq!(commit(&f, next.clone()).unwrap().pads, next.pads);
    }

    #[test]
    fn two_mock_handles_have_private_snapshots_and_pause_retains_claim() {
        use std::rc::Rc;
        struct Handle(usize, Rc<RefCell<[Rules; 2]>>);
        impl Control for Handle {
            fn snapshot(&self) -> Result<Rules> {
                Ok(self.1.borrow()[self.0].clone())
            }
            fn submit(&self, bytes: &[u8]) -> Result<()> {
                let mut next = Rules::decode(bytes)?;
                let mut all = self.1.borrow_mut();
                assert_eq!(all[self.0].revision, next.revision);
                if !next.pads.is_empty() && all[1 - self.0].pads == next.pads {
                    return Err(explain(std::io::Error::from_raw_os_error(170)));
                }
                next.revision += 1;
                all[self.0] = next;
                Ok(())
            }
        }
        impl Drop for Handle {
            fn drop(&mut self) {
                self.1.borrow_mut()[self.0] = Rules::default();
            }
        }
        let driver = Rc::new(RefCell::new([1, 20].map(|revision| Rules {
            revision,
            ..Default::default()
        })));
        let first = Handle(0, driver.clone());
        let other = Handle(1, driver);
        initial(&first).unwrap();
        initial(&other).unwrap();
        let pad = commit(
            &first,
            Rules {
                revision: 1,
                ..wire::sample()
            },
        )
        .unwrap();
        let paused = commit(
            &first,
            Rules {
                active: false,
                ..pad
            },
        )
        .unwrap();
        assert!(other.snapshot().unwrap().pads.is_empty());
        let mut second = Rules {
            revision: 20,
            ..wire::sample()
        };
        assert_eq!(
            commit(&other, second.clone()).unwrap_err().code,
            ErrorCode::Busy
        );
        second.pads[0].push('B');
        second.apps.remove(0);
        let own = commit(&other, second.clone()).unwrap();
        assert_eq!(own.apps, second.apps);
        assert_eq!(first.snapshot().unwrap(), paused);
        let free = commit(
            &other,
            Rules {
                revision: own.revision,
                ..Default::default()
            },
        )
        .unwrap();
        drop(first);
        let claimed = commit(
            &other,
            Rules {
                revision: free.revision,
                ..wire::sample()
            },
        )
        .unwrap();
        assert_eq!(claimed.pads, paused.pads);
    }

    #[test]
    fn stale_submission_never_replays_or_overwrites() {
        let f = Fake(RefCell::default(), false);
        let mut next = wire::sample();
        assert!(commit(&f, next.clone()).is_err());
        assert_eq!(f.snapshot().unwrap(), Rules::default());
        next.revision = 0;
        let applied = commit(&f, next.clone()).unwrap();
        assert_eq!(applied.revision, 1);
        assert!(commit(&f, next).is_err());
        assert_eq!(commit(&f, applied.clone()).unwrap(), applied);
        let restored = commit(
            &f,
            Rules {
                revision: 1,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(!restored.active && restored.pads.is_empty() && restored.apps.is_empty());
    }
    #[test]
    fn bad_readback_never_reports_success() {
        let mut next = wire::sample();
        next.revision = 0;
        assert!(commit(&Fake(RefCell::default(), true), next).is_err());
    }
    #[test]
    fn requires_exact_live_id() {
        let id = wire::sample().pads[0].clone();
        let pads = [Pad {
            id: id.clone(),
            name: "Pad".into(),
            bus: "USB",
        }];
        assert_eq!(
            online(&[id.to_lowercase()], &pads).unwrap(),
            vec![id.clone()]
        );
        assert!(online(&[format!("{id}A")], &pads).is_err());
        assert!(online(&[id], &[]).is_err());
    }
}

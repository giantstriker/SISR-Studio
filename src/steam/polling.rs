//! Session-scoped Steam Input polling. No VDF, shortcut or Steam startup edits.
use super::{Res, catalog, desktop, transport};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    path::Path,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const ENABLED: &str = "UnlockSteamPolling";
const UNDO: &str = "SteamPollingSession";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Session {
    pid: u32,
    created: u64,
}

impl Session {
    // Steam can be restarted without closing Studio. Never restore a value into a
    // different process, even if Windows has already recycled the previous PID.
    fn active() -> Option<Self> {
        use windows_sys::Win32::{
            Foundation::{CloseHandle, FILETIME, STILL_ACTIVE},
            System::Threading::{
                GetExitCodeProcess, GetProcessTimes, OpenProcess,
                PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
            },
        };
        let pid = catalog::steam_pid();
        if pid == 0 {
            return None;
        }
        let [mut started, mut exit, mut kernel, mut user] = [FILETIME::default(); 4];
        let mut path = [0u16; 1024];
        let mut n = path.len() as u32;
        let mut code = 0;
        // SAFETY: limited query access, all output buffers live through the calls,
        // and no early return between obtaining a valid handle and closing it.
        let ok = unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return None;
            }
            let ok = GetProcessTimes(h, &mut started, &mut exit, &mut kernel, &mut user) != 0
                && QueryFullProcessImageNameW(h, 0, path.as_mut_ptr(), &mut n) != 0
                && GetExitCodeProcess(h, &mut code) != 0
                && code == STILL_ACTIVE as u32;
            CloseHandle(h);
            ok
        };
        if !ok
            || !Path::new(&String::from_utf16_lossy(path.get(..n as usize)?))
                .file_name()?
                .eq_ignore_ascii_case("steam.exe")
        {
            return None;
        }
        Some(Self {
            pid,
            created: (u64::from(started.dwHighDateTime) << 32) | u64::from(started.dwLowDateTime),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Undo {
    session: Session,
    original: i32,
}

pub(super) struct Call {
    session: Session,
    change: Option<(i32, i32)>,
}

impl Call {
    pub(super) fn guard_session(&self) -> Res<()> {
        if Session::active() != Some(self.session) {
            return Err("Steam 已重启".into());
        }
        if let Some((from, to)) = self.change {
            let prefs = desktop::prefs();
            let saved = saved(&prefs).ok().flatten();
            if prefs[ENABLED].as_bool() != Some(to == 0)
                || saved
                    != Some(Undo {
                        session: self.session,
                        original: from.max(to),
                    })
            {
                return Err("轮询设置已更改".into());
            }
        }
        Ok(())
    }

    pub(super) fn expression(&self) -> String {
        let script = include_str!("polling.js");
        match self.change {
            None => format!("({script})()"),
            Some((from, to)) => format!("({script})({from},{to})"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Status {
    #[default]
    Off,
    Checking,
    Offline,
    NeedBridge,
    Unable,
    Storage,
    Active,
    Existing,
    Preserved,
    Changed,
    Restored,
    Expired,
    Unconfirmed,
}

impl Status {
    fn hint(self) -> &'static str {
        match self {
            Self::Off => {
                "开启后向 Steam 请求 controller_rate 0。实际频率取决于手柄和客户端，可能增加 CPU 占用。"
            }
            Self::Checking => "正在核对 Steam 的轮询设置…",
            Self::Offline => "等待 Steam 启动，连接后自动重试。",
            Self::NeedBridge => "需在「组件管理」中启用 Steam 布局同步，然后重启 Steam。",
            Self::Unable => "暂时无法读取 Steam 轮询值，未发送修改。请检查客户端连接。",
            Self::Storage => "无法保存轮询恢复记录，请检查设置文件后重试。",
            Self::Active => {
                "已读回 controller_rate 0。实际频率取决于手柄和客户端，可能增加 CPU 占用。"
            }
            Self::Existing => "Steam 原值已是 0，关闭此开关会保留原值。",
            Self::Preserved => "已保留 Steam 当前的轮询值。",
            Self::Changed => "检测到 Steam 轮询值已变更，已保留。可重新应用解锁。",
            Self::Restored => "已恢复并核对 Steam 原来的轮询值。",
            Self::Expired => "Steam 已重新启动，上一会话的轮询设置已失效。",
            Self::Unconfirmed => "轮询修改尚未确认，已保留恢复记录。请重试或重启 Steam。",
        }
    }
}

type ResultOf<T> = Result<T, Status>;
fn saved(prefs: &Value) -> ResultOf<Option<Undo>> {
    if prefs[UNDO].is_null() {
        return Ok(None);
    }
    let item: Undo = serde_json::from_value(prefs[UNDO].clone()).map_err(|_| Status::Storage)?;
    if item.original < 0 || item.session.pid == 0 || item.session.created == 0 {
        return Err(Status::Storage);
    }
    Ok(Some(item))
}

trait Backend {
    fn read(&mut self) -> ResultOf<i32>;
    fn save(&mut self, record: Option<Undo>) -> ResultOf<()>;
    fn change(&mut self, from: i32, to: i32) -> ResultOf<()>;
}

struct Live {
    session: Session,
    enabled: bool,
}

impl Backend for Live {
    fn read(&mut self) -> ResultOf<i32> {
        let reply = transport::request_rate(Call {
            session: self.session,
            change: None,
        })
        .map_err(|_| Status::Unable)?;
        if reply["status"] != "read" {
            return Err(Status::Unable);
        }
        reply["value"]
            .as_u64()
            .and_then(|v| i32::try_from(v).ok())
            .ok_or(Status::Unable)
    }

    fn save(&mut self, record: Option<Undo>) -> ResultOf<()> {
        let mut updated = false;
        desktop::update_settings(&crate::root().join("Data"), |prefs| {
            if prefs[ENABLED].as_bool() == Some(self.enabled) {
                if let Some(item) = record {
                    prefs[UNDO] = json!(item);
                } else if let Some(obj) = prefs.as_object_mut() {
                    obj.remove(UNDO);
                }
                updated = true;
            }
        })
        .map_err(|_| Status::Storage)?;
        updated.then_some(()).ok_or(Status::Storage)
    }

    fn change(&mut self, from: i32, to: i32) -> ResultOf<()> {
        let reply = transport::request_rate(Call {
            session: self.session,
            change: Some((from, to)),
        })
        .map_err(|_| Status::Unconfirmed)?;
        match reply["status"].as_str() {
            Some("sent") => Ok(()),
            Some("changed") => Err(Status::Changed),
            _ => Err(Status::Unconfirmed),
        }
    }
}

// The persistent record is committed before a possible write. A timeout must never
// discard it. An already-zero interval belongs to the user, so it needs no restore.
fn reconcile(
    api: &mut impl Backend,
    session: Session,
    enabled: bool,
    previous: Option<Undo>,
    explicit: bool,
) -> ResultOf<Status> {
    let prior = previous.filter(|v| v.session == session);
    if !enabled {
        let Some(old) = prior else {
            if previous.is_some() {
                api.save(None)?;
                return Ok(Status::Expired);
            }
            return Ok(Status::Off);
        };
        let result = if old.original == 0 {
            Status::Preserved
        } else {
            let current = api.read()?;
            if current == old.original {
                Status::Restored
            } else if current != 0 {
                Status::Preserved
            } else {
                match api.change(0, old.original) {
                    Err(Status::Changed) => Status::Preserved,
                    Err(e) => return Err(e),
                    Ok(()) => {
                        if api.read().ok() != Some(old.original) {
                            return Err(Status::Unconfirmed);
                        }
                        Status::Restored
                    }
                }
            }
        };
        api.save(None)?;
        return Ok(result);
    }

    let current = api.read()?;
    if current == 0 {
        if let Some(old) = prior {
            if old.original != 0 {
                return Ok(Status::Active);
            }
        } else {
            api.save(Some(Undo {
                session,
                original: 0,
            }))?;
        }
        return Ok(Status::Existing);
    }
    if prior.is_some() && !explicit {
        return Ok(Status::Changed);
    }
    api.save(Some(Undo {
        session,
        original: current,
    }))?;
    api.change(current, 0)?;
    if api.read().ok() != Some(0) {
        return Err(Status::Unconfirmed);
    }
    Ok(Status::Active)
}

fn sync(session: Session, enabled: bool, explicit: bool) -> ResultOf<Status> {
    let prefs = desktop::prefs();
    let previous = saved(&prefs)?;
    if !enabled && previous.is_none() {
        return Ok(Status::Off);
    }
    if (enabled || previous.is_some_and(|v| v.session == session && v.original != 0))
        && !catalog::steam().is_some_and(|dir| dir.join(".cef-enable-remote-debugging").is_file())
    {
        return Err(Status::NeedBridge);
    }
    reconcile(
        &mut Live { session, enabled },
        session,
        enabled,
        previous,
        explicit,
    )
}

#[derive(Default)]
pub(crate) struct Controller {
    pub(crate) enabled: bool,
    interactive: bool,
    attempts: u8,
    status: Status,
    last: Option<Session>,
    next: Option<Instant>,
    queued: Option<bool>,
    job: Option<JoinHandle<Status>>,
}

impl Controller {
    pub(crate) fn init(&mut self, prefs: &Value) {
        self.interactive = true;
        self.enabled = prefs[ENABLED].as_bool().unwrap_or(false);
        if self.enabled || !prefs[UNDO].is_null() {
            self.schedule(false);
        }
    }

    pub(crate) fn hint(&self) -> &'static str {
        self.status.hint()
    }

    pub(crate) fn confirmed(&self) -> bool {
        matches!(self.status, Status::Active | Status::Existing)
    }

    pub(crate) fn retry_label(&self) -> Option<&'static str> {
        match self.status {
            Status::Changed if self.enabled => Some("重新应用"),
            Status::Unable
            | Status::NeedBridge
            | Status::Storage
            | Status::Offline
            | Status::Unconfirmed => Some("重试"),
            _ => None,
        }
    }

    fn schedule(&mut self, explicit: bool) {
        self.attempts = 0;
        self.queued = Some(explicit || self.queued == Some(true));
        self.status = Status::Checking;
    }

    pub(crate) fn refresh(&mut self) {
        if (self.enabled || self.retry_label().is_some()) && self.job.is_none() {
            self.schedule(false);
        }
    }

    pub(crate) fn toggle(&mut self) -> Res<()> {
        self.toggle_in(&crate::root().join("Data"))
    }

    fn toggle_in(&mut self, directory: &Path) -> Res<()> {
        if !self.interactive {
            return Ok(());
        }
        let enabled = !self.enabled;
        let mut recovery = false;
        desktop::update_settings(directory, |prefs| {
            recovery = !prefs[UNDO].is_null();
            prefs[ENABLED] = enabled.into();
        })?;
        self.enabled = enabled;
        if !enabled && !recovery && self.job.is_none() {
            // An offline request can be cancelled before any Steam contact.
            self.queued = None;
            self.next = None;
            self.status = Status::Off;
        } else {
            self.schedule(true);
        }
        Ok(())
    }

    pub(crate) fn retry(&mut self) {
        if self.retry_label().is_some() {
            self.schedule(true);
        }
    }

    // Called by the existing maintenance timer. Only join completed jobs. Coalesce
    // rapid toggles and never overlap the two directions of a write/restore.
    pub(crate) fn tick(&mut self) -> bool {
        let before = self.status;
        if let Some(job) = self.job.take() {
            if !job.is_finished() {
                self.job = Some(job);
                return false;
            }
            let status = job.join().unwrap_or(Status::Unconfirmed);
            if self.queued.is_none() {
                self.status = status;
                let watch = self.enabled || self.retry_label().is_some();
                self.next = watch.then(|| Instant::now() + Duration::from_secs(6));
            }
        }
        if self.queued.is_none() && self.next.is_none_or(|t| Instant::now() < t) {
            return self.status != before;
        }
        let request = self.queued.take();
        self.next = Some(Instant::now() + Duration::from_secs(6));
        let Some(session) = Session::active() else {
            self.status = Status::Offline;
            return self.status != before;
        };
        // In steady state we only check for a client restart. Never repeatedly
        // issue console commands or fight a later manual setting.
        if self.last != Some(session) || self.status == Status::Offline {
            self.attempts = 0;
        } else if request.is_none()
            && self.status != Status::NeedBridge
            && (self.status != Status::Unable || self.attempts >= 3)
        {
            return self.status != before;
        }
        self.attempts = self.attempts.saturating_add(1);
        let enabled = self.enabled;
        self.last = Some(session);
        match thread::Builder::new()
            .name("steam-polling".into())
            .spawn(move || {
                sync(session, enabled, request.unwrap_or(false)).unwrap_or_else(|status| status)
            }) {
            Ok(job) => {
                self.job = Some(job);
                self.status = Status::Checking;
            }
            Err(_) => self.status = Status::Unable,
        }
        self.status != before
    }
}

#[cfg(test)]
mod tests;

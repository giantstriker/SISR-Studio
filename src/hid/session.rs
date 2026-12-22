//! Optional, per-controller GamepadHidHide v2 sessions. Each entry owns a
//! private file object. Neither discovery nor reconnection claims a device.
use super::{compat::Compat, devices, pads};
use gamepad_hidhide_v2::{self as ghh, Rules, Session};
use std::collections::BTreeMap;

type Res<T> = Result<T, String>;

pub struct Controller {
    pub id: String,
    pub name: String,
    pub detail: String,
    /// Only state owned by this Studio process is visible to it.
    pub restricted: bool,
    pub paused: bool,
}

pub struct Status {
    pub compat: bool,
    pub pending: bool,
    pub devices: Vec<Controller>,
    pub current: Res<()>,
    pub apps: Res<Vec<String>>,
}

fn applications() -> Res<Vec<String>> {
    let steam = crate::catalog::steam()
        .ok_or("未找到 Steam，请检查应用设置")?
        .join("steam.exe");
    let studio = std::env::current_exe().map_err(|e| e.to_string())?;
    [steam, studio]
        .into_iter()
        .map(|p| {
            if !p.is_absolute() || !p.is_file() {
                return Err("找不到 Steam 或本程序的完整路径".into());
            }
            p.into_os_string()
                .into_string()
                .map_err(|_| "应用路径编码无效".to_string())
        })
        .collect()
}

fn probe_error(error: ghh::Error) -> String {
    match error.code {
        ghh::ErrorCode::NoEndpoint => "请确认已安装签名驱动，并连接受支持的手柄。".into(),
        ghh::ErrorCode::Denied => "管理手柄访问需要管理员权限。".into(),
        ghh::ErrorCode::Busy => "驱动正在使用中，请稍后重新检测。".into(),
        ghh::ErrorCode::Protocol => "驱动版本不兼容，请使用 Gamepad HidHide v2。".into(),
        _ => error.to_string(),
    }
}

impl Status {
    pub fn capture(access: &mut Access) -> Self {
        // The SDK verifies collection usage, USB/Bluetooth ancestry and live
        // CM status. Keep the original interface check and friendly names too.
        let scanned = ghh::scan();
        let mut list = pads();
        list.sort_by(|a, b| a.0.cmp(&b.0));
        list.dedup_by(|a, b| a.0 == b.0);
        let pinned = access.shared.id().is_some();
        let pending = !pinned && access.owned.is_empty() && access.shared.pending();
        let mut compat = pinned || pending;
        let current = if pinned {
            access.shared.probe()
        } else if pending {
            Err("检测到待恢复的兼容模式记录，请先核对并恢复原设置。".into())
        } else {
            access
                .check(|| match select_backend(Session::open().map(drop)) {
                    Ok(use_shared) => {
                        compat = use_shared;
                        Ok(())
                    }
                    Err(e) => Err(e),
                })
                .and_then(|()| {
                    if compat {
                        access.shared.probe()
                    } else {
                        Ok(())
                    }
                })
        };
        let current =
            current.and_then(|()| scanned.as_ref().map(|_| ()).map_err(|e| e.to_string()));
        let verified = scanned.unwrap_or_default();
        list.retain(|(id, _)| verified.iter().any(|p| p.id.eq_ignore_ascii_case(id)));
        // A transient enumeration error must not strand an owned lease with
        // no UI row to release it. Only an unchanged, private GET qualifies.
        for id in access
            .owned
            .keys()
            .map(String::as_str)
            .chain(access.shared.id())
        {
            if !list.iter().any(|(known, _)| known == id) {
                list.push((id.to_string(), String::new()));
            }
        }
        let devices = list
            .into_iter()
            .map(|(id, path)| {
                let state = access.state(&id);
                Controller {
                    name: devices::label(&id, &path),
                    detail: devices::detail(&id),
                    restricted: state == Some(true),
                    paused: state == Some(false),
                    id,
                }
            })
            .collect();
        Self {
            compat,
            pending,
            devices,
            current,
            apps: applications(),
        }
    }
}

// Keep this boundary small so the lifecycle tests never open a real driver.
trait Lease: Send {
    fn read(&self) -> ghh::Result<Rules>;
    fn claim(&mut self, revision: u64, id: &str, apps: &[String]) -> ghh::Result<Rules>;
    fn toggle(&mut self, revision: u64, active: bool) -> ghh::Result<Rules>;
}

impl Lease for Session {
    fn read(&self) -> ghh::Result<Rules> {
        Session::read(self)
    }

    fn claim(&mut self, revision: u64, id: &str, apps: &[String]) -> ghh::Result<Rules> {
        self.replace(revision, id, apps)
    }

    fn toggle(&mut self, revision: u64, active: bool) -> ghh::Result<Rules> {
        self.set_active(revision, active)
    }
}

struct Owned {
    lease: Box<dyn Lease>,
    saved: Rules,
}

#[derive(Default)]
pub struct Access {
    shared: Compat,
    owned: BTreeMap<String, Owned>,
}

// The fallback is limited to discovery. Failed v2 commands are never retried
// against the shared driver, even if they report a disappearing endpoint.
fn select_backend(probe: ghh::Result<()>) -> ghh::Result<bool> {
    match probe {
        Ok(()) => Ok(false),
        Err(e) if e.code == ghh::ErrorCode::NoEndpoint => Ok(true),
        Err(e) => Err(e),
    }
}

impl Access {
    /// Paused sessions still own their controller.
    pub fn active(&self) -> bool {
        !self.owned.is_empty() || self.shared.id().is_some()
    }

    fn state(&self, id: &str) -> Option<bool> {
        if self.shared.id().is_some_and(|v| v.eq_ignore_ascii_case(id)) {
            return Some(true);
        }
        self.owned
            .get(&id.to_ascii_uppercase())
            .map(|v| v.saved.active)
    }

    fn check(&mut self, probe: impl FnOnce() -> ghh::Result<()>) -> Res<()> {
        // An unplug invalidates the claim even if the same device ID has
        // already reappeared. Never re-apply a saved rule to the new device.
        let mut error = None;
        self.owned.retain(|_, item| match item.lease.read() {
            Ok(now) => now == item.saved,
            Err(e) => {
                error.get_or_insert_with(|| e.to_string());
                false
            }
        });
        if let Some(e) = error {
            return Err(e);
        }
        if !self.active() {
            // New control handles start empty. This probe performs GET only.
            probe().map_err(probe_error)?;
        }
        Ok(())
    }

    /// Explicit confirmation or a saved choice matching this physical device
    /// and backend. Always revalidate both programs and the live collection.
    pub fn enable(&mut self, id: &str, confirmed: &[String], compat: bool) -> Res<()> {
        if applications()? != confirmed {
            return Err("应用路径已变化，请重新确认".into());
        }
        if !pads()
            .iter()
            .any(|(device, _)| device.eq_ignore_ascii_case(id))
        {
            return Err("所选实体手柄已断开或未通过硬件验证。".into());
        }
        if self.shared.id().is_some() || self.shared.pending() {
            return Err("请先恢复兼容模式的原设置".into());
        }
        if compat {
            if !self.owned.is_empty()
                || !select_backend(Session::open().map(drop)).map_err(probe_error)?
            {
                return Err("可用驱动已改变，请重新检测并确认".into());
            }
            return self.shared.enable(id, confirmed);
        }
        self.claim(id, confirmed, Session::open)
    }

    pub fn recover(&mut self) -> Res<()> {
        if self.active() || !self.shared.pending() {
            return Err("当前无法恢复，请重新检测手柄状态".into());
        }
        self.shared.recover(&applications()?)
    }

    fn claim<L: Lease + 'static>(
        &mut self,
        id: &str,
        apps: &[String],
        open: impl FnOnce() -> ghh::Result<L>,
    ) -> Res<()> {
        let key = id.to_ascii_uppercase();
        if !key.starts_with("HID\\") || key.contains('\0') {
            return Err("请选择在线的实体手柄".into());
        }
        if self.owned.contains_key(&key) {
            return Err("本程序已经管理该手柄，请选择暂停、恢复或释放".into());
        }
        let mut lease = open().map_err(|e| e.to_string())?;
        let fresh = lease.read().map_err(|e| e.to_string())?;
        // Session::open validates the initial GET. Do not replace an existing
        // lease even if a subsequent read unexpectedly shows a rule.
        if fresh.active || !fresh.pads.is_empty() || !fresh.apps.is_empty() || fresh.revision == 0 {
            return Err("新会话状态无效，已取消启用".into());
        }
        // The SDK revalidates the exact live ID and local executables at the
        // point of use. Busy, stale or unconfirmed submissions are never retried.
        let saved = lease
            .claim(fresh.revision, &key, apps)
            .map_err(|e| e.to_string())?;
        self.owned.insert(
            key,
            Owned {
                lease: Box::new(lease),
                saved,
            },
        );
        Ok(())
    }

    pub fn set_active(&mut self, id: &str, active: bool) -> Res<()> {
        let key = id.to_ascii_uppercase();
        let item = self.owned.get_mut(&key).ok_or("本程序没有管理该手柄")?;
        match item.lease.toggle(item.saved.revision, active) {
            Ok(saved) => {
                item.saved = saved;
                Ok(())
            }
            Err(e) => {
                // An unconfirmed SET or an unplug must not leave an invisible
                // restriction behind. An unchanged lease keeps its prior state.
                if !item.lease.read().is_ok_and(|now| now == item.saved) {
                    self.owned.remove(&key);
                }
                Err(e.to_string())
            }
        }
    }

    pub fn release(&mut self, id: &str) -> Res<()> {
        if let Some(current) = self.shared.id() {
            if !current.eq_ignore_ascii_case(id) {
                return Err("所选手柄与当前兼容会话不符".into());
            }
            return self.shared.release();
        }
        // Closing the private session releases its lease, even if further
        // IOCTLs are unavailable. There is no global snapshot to restore.
        self.owned
            .remove(&id.to_ascii_uppercase())
            .map(drop)
            .ok_or_else(|| "本程序没有管理该手柄".to_string())
    }

    pub fn release_all(&mut self) -> Res<()> {
        self.owned.clear();
        if self.shared.id().is_some() {
            return self.shared.release();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;

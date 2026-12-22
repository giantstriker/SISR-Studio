//! Preferences identify physical collections the user confirmed. They contain
//! no policy, executable names or paths. Never replay an old global HidHide list.
use super::Status;
use std::{
    collections::BTreeSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

type Res<T> = Result<T, String>;
const INVALID: &str = "手柄访问偏好格式无效，已跳过自动启用。";

#[derive(Default, Clone, PartialEq, Eq)]
struct Saved {
    compat: bool,
    ids: BTreeSet<String>,
}

fn valid_id(id: &str) -> bool {
    id.starts_with("HID\\")
        && id.encode_utf16().count() <= 199
        && id.split('\\').count() == 3
        && id.split('\\').all(|p| !p.is_empty())
        && !id.contains(['*', '?', '/'])
        && !id.chars().any(char::is_control)
}

impl Saved {
    fn read(path: &Path) -> Res<Self> {
        let raw = match fs::read(path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.to_string()),
        };
        let obj: serde_json::Value = serde_json::from_slice(&raw).map_err(|_| INVALID)?;
        if obj.as_object().map(|o| o.len()) != Some(3) || obj["version"].as_u64() != Some(2) {
            return Err(INVALID.into());
        }
        let compat = obj["compat"].as_bool().ok_or(INVALID)?;
        let entries = obj["devices"].as_array().ok_or(INVALID)?;
        let mut ids = BTreeSet::new();
        for value in entries {
            let id = value.as_str().ok_or(INVALID)?.to_ascii_uppercase();
            if !valid_id(&id) || !ids.insert(id) {
                return Err(INVALID.into());
            }
        }
        if compat && ids.len() != 1 {
            return Err(INVALID.into());
        }
        Ok(Self { compat, ids })
    }

    fn write(&self, path: &Path) -> Res<()> {
        let parent = path.parent().ok_or("未找到偏好目录")?;
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let data =
            serde_json::json!({"version":2,"compat":self.compat,"devices":self.ids}).to_string();
        let tmp = path.with_extension(format!(
            "{}.{}.tmp",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let mut file = fs::File::create_new(&tmp).map_err(|e| e.to_string())?;
        let result = file
            .write_all(data.as_bytes())
            .and_then(|_| file.sync_all());
        drop(file);
        result.and_then(|_| fs::rename(&tmp, path)).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            e.to_string()
        })
    }
}

pub struct Remembered {
    path: PathBuf,
    saved: Saved,
    // Only at startup. A device that's not yet connected can show up later.
    // Never reacquire a lease revoked, released or paused in this process.
    waiting: BTreeSet<String>,
}

impl Remembered {
    pub fn load() -> Res<Self> {
        Self::from_path(crate::root().join("Data/controller-access-v2.json"))
    }
    pub(super) fn from_path(path: PathBuf) -> Res<Self> {
        let saved = Saved::read(&path)?;
        let waiting = saved.ids.clone();
        Ok(Self {
            path,
            saved,
            waiting,
        })
    }
    pub fn waiting(&self) -> bool {
        !self.waiting.is_empty()
    }
    pub fn connected(&self) -> bool {
        super::pads()
            .iter()
            .any(|(id, _)| self.waiting.contains(id))
    }
    pub fn count(&self) -> usize {
        self.saved.ids.len()
    }
    pub fn contains(&self, id: &str) -> bool {
        self.saved.ids.contains(&id.to_ascii_uppercase())
    }

    fn store(&mut self, next: Saved) -> Res<()> {
        if next != self.saved {
            next.write(&self.path)
                .map_err(|e| format!("未能保存手柄访问偏好，{e}"))?;
            self.saved = next;
        }
        Ok(())
    }

    pub fn remember(&mut self, id: &str, compat: bool) -> Res<()> {
        let id = id.to_ascii_uppercase();
        if !valid_id(&id) {
            return Err(INVALID.into());
        }
        // Shared mode supports exactly one device. Never silently transfer a
        // native v2 selection to the global backend or the other way around.
        let mut next = if compat || self.saved.compat != compat {
            self.waiting.clear();
            Saved {
                compat,
                ..Saved::default()
            }
        } else {
            self.saved.clone()
        };
        self.waiting.remove(&id);
        next.ids.insert(id);
        self.store(next)
    }

    pub fn forget(&mut self, id: Option<&str>) -> Res<()> {
        let mut next = self.saved.clone();
        if let Some(id) = id {
            let id = id.to_ascii_uppercase();
            self.waiting.remove(&id);
            next.ids.remove(&id);
        } else {
            self.waiting.clear();
            next.ids.clear();
        }
        if next.ids.is_empty() {
            next.compat = false;
        }
        self.store(next)
    }

    pub fn replay(
        &mut self,
        s: &Status,
        mut enable: impl FnMut(&str, &[String], bool) -> Res<()>,
    ) -> Res<Vec<String>> {
        if !self.waiting() {
            return Ok(vec![]);
        }
        if s.pending {
            self.waiting.clear();
            return Err("有待恢复的兼容模式记录，请先在手柄访问页恢复原设置。".into());
        }
        let online: Vec<_> = s
            .devices
            .iter()
            .filter(|d| self.waiting.remove(&d.id.to_ascii_uppercase()))
            .filter(|d| !d.restricted && !d.paused)
            .collect();
        if online.is_empty() {
            return Ok(vec![]);
        }
        // Never use a preference cancelled from another instance while waiting.
        if Saved::read(&self.path)? != self.saved {
            self.waiting.clear();
            return Err("已记住的手柄已更改，自动启用已取消。".into());
        }
        s.current.as_ref().map_err(Clone::clone)?;
        if s.compat != self.saved.compat {
            self.waiting.clear();
            return Err("访问驱动已变化，请重新选择实体手柄并确认。".into());
        }
        let apps = s.apps.as_ref().map_err(Clone::clone)?;
        if apps.len() != 2 {
            return Err("无法核对 Steam 和 Studio 的路径。".into());
        }
        let mut applied = vec![];
        let mut errors = vec![];
        for pad in online {
            match enable(&pad.id, apps, s.compat) {
                Ok(()) => applied.push(pad.id.clone()),
                Err(e) => errors.push(format!("{} · {e}", pad.name)),
            }
        }
        if errors.is_empty() {
            Ok(applied)
        } else {
            Err(errors.join("，"))
        }
    }
}

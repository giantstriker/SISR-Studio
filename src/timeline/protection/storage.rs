use super::{Edit, Rule, Rules, patch};
use crate::catalog;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    io::Read,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const MAX_FILE: u64 = 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    version: u8,
    layout: String,
    rules: Vec<Rule>,
}

pub(super) fn check_size(items: &[Rule]) -> Result<(), String> {
    if items.len() > 256
        || serde_json::to_vec(items).map_err(|e| e.to_string())?.len() > MAX_FILE as usize - 4096
    {
        return Err("此布局的延长设置过多，请缩短宏或关闭部分延长开关".into());
    }
    Ok(())
}

fn folder() -> PathBuf {
    crate::editor_files::root().join("Data/Macros/Extended")
}

fn destination(dir: &Path, path: &Path) -> Option<(PathBuf, String)> {
    if catalog::is_internal_layout(path) || !path.extension()?.eq_ignore_ascii_case("vdf") {
        return None;
    }
    let key = std::path::absolute(path)
        .ok()?
        .to_str()?
        .to_ascii_lowercase();
    // Hash is a locator only. Load additionally requires an exact layout identity.
    let id = crate::editor_files::id(&key);
    Some((dir.join(format!("{id:016x}.json")), key))
}

fn link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_attributes() & 0x400 != 0)
}
fn redirected(dir: &Path) -> bool {
    dir.ancestors().take(3).any(link)
}

fn read_rules(dir: &Path, path: &Path) -> Option<Rules> {
    let (file, key) = destination(dir, path)?;
    let m = fs::symlink_metadata(&file).ok()?;
    if !m.is_file() || m.len() > MAX_FILE || m.file_attributes() & 0x400 != 0 || redirected(dir) {
        return None;
    }
    let _pins = catalog::pin_directories(dir, false).ok()?;
    let mut buf = Vec::new();
    let stream = fs::OpenOptions::new()
        .read(true)
        .custom_flags(0x00200000)
        .open(file)
        .ok()?;
    let info = stream.metadata().ok()?;
    if !info.is_file() || info.file_attributes() & 0x400 != 0 || info.len() > MAX_FILE {
        return None;
    }
    stream.take(MAX_FILE + 1).read_to_end(&mut buf).ok()?;
    if buf.len() as u64 > MAX_FILE {
        return None;
    }
    let saved: Stored = serde_json::from_slice(&buf).ok()?;
    if saved.version != 1 || saved.layout != key || saved.rules.len() > 256 {
        return None;
    }
    let mut seen = HashSet::new();
    for rule in &saved.rules {
        if rule.slots.is_empty()
            || !seen.insert(&rule.target)
            || rule
                .slots
                .iter()
                .any(|s| s.times.iter().any(|v| *v > super::LONG_DELAY))
        {
            return None;
        }
    }
    Some(Rules(saved.rules.into()))
}

// Serialize SISR instances without leaving a permanent lease. The OS removes
// this exclusively created file even when a process exits unexpectedly.
fn acquire(file: &Path) -> Result<fs::File, String> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE)
        .open(file.with_extension("lock"))
        .map_err(|e| format!("无法独占保护记录，请重试 · {e}"))
}

struct Pending {
    prior_version: u64,
    edits: Vec<Edit>,
    // Keep the real Steam autosave revision pinned alongside the named layout.
    peer: Option<(PathBuf, String)>,
    since: Instant,
}

#[derive(Default)]
pub struct Guard {
    pub rules: Rules,
    saved: Rules,
    dir: Option<PathBuf>,
    pending: Option<Pending>,
    writes: u8,
    last_write: Option<Instant>,
}

impl Guard {
    pub fn load(path: &Path) -> Self {
        Self::from_dir(&folder(), path)
    }
    fn from_dir(dir: &Path, path: &Path) -> Self {
        let rules = read_rules(dir, path).unwrap_or_default();
        Self {
            saved: rules.clone(),
            dir: Some(dir.to_owned()),
            rules,
            ..Self::default()
        }
    }
    pub fn reload(&self, path: &Path) -> Self {
        self.dir
            .as_deref()
            .map_or_else(|| Self::load(path), |dir| Self::from_dir(dir, path))
    }
    pub fn has_rules(&self) -> bool {
        !self.rules.0.is_empty()
    }
    pub fn changed(&self) -> bool {
        self.rules != self.saved
    }
    pub fn cancel(&mut self) {
        self.pending = None;
    }
    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }

    pub(crate) fn prior_version(&self) -> Option<u64> {
        self.pending.as_ref().map(|p| p.prior_version)
    }
    pub(crate) fn pending_peer(&self) -> Option<&Path> {
        self.pending
            .as_ref()?
            .peer
            .as_ref()
            .map(|(path, _)| path.as_path())
    }
    pub(crate) fn authorize(&self, path: &Path) -> Result<(fs::File, Vec<fs::File>), String> {
        let dir = self.dir.as_deref().ok_or("保护记录目录不可用")?;
        let (file, _) = destination(dir, path).ok_or("当前布局不能登记延长保护")?;
        if redirected(dir) || link(&file) {
            return Err("保护目录不能是链接".into());
        }
        let pins = catalog::pin_directories(dir, false).map_err(|e| e.to_string())?;
        let lease = acquire(&file)?;
        if read_rules(dir, path).as_ref() != Some(&self.saved) {
            return Err("保护记录已更改，未恢复延迟".into());
        }
        Ok((lease, pins))
    }
    pub fn persist(&mut self, path: &Path, text: &str) -> Result<(), String> {
        self.persist_at(&folder(), path, text)
    }
    fn persist_at(&mut self, dir: &Path, path: &Path, text: &str) -> Result<(), String> {
        if !self.changed() {
            return Ok(());
        }
        if fs::read_to_string(path).ok().as_deref() != Some(text) || link(path) {
            return Err("文件已更改，未登记延长保护".into());
        }
        let (file, layout) = destination(dir, path).ok_or("当前布局不能登记延长保护")?;
        if redirected(dir) || link(&file) {
            return Err("保护目录不能是链接".into());
        }
        let _pins = catalog::pin_directories(dir, true).map_err(|e| e.to_string())?;
        let _lease = acquire(&file)?;
        let exists = file.try_exists().map_err(|e| e.to_string())?;
        if (exists && read_rules(dir, path).as_ref() != Some(&self.saved))
            || (!exists && !self.saved.0.is_empty())
        {
            return Err("保护记录已变化或损坏，未覆盖".into());
        }
        let stored = Stored {
            version: 1,
            layout,
            rules: self.rules.0.as_ref().clone(),
        };
        let raw = serde_json::to_string(&stored).map_err(|e| e.to_string())?;
        if raw.len() > MAX_FILE as usize {
            return Err("保护记录过大".into());
        }
        let tmp = dir.join(format!(
            ".guard-{}-{}.tmp",
            std::process::id(),
            crate::version()
        ));
        let mut staging = fs::File::create_new(&tmp).map_err(|e| e.to_string())?;
        use std::io::Write;
        let result = staging
            .write_all(raw.as_bytes())
            .and_then(|()| staging.sync_all());
        drop(staging);
        if fs::read_to_string(path).ok().as_deref() != Some(text)
            || link(path)
            || redirected(dir)
            || link(&file)
            || (exists && read_rules(dir, path).as_ref() != Some(&self.saved))
        {
            let _ = fs::remove_file(&tmp);
            return Err("布局或保护记录已更改，未覆盖".into());
        }
        if let Err(e) = result.and_then(|()| {
            if exists {
                fs::rename(&tmp, &file)
            } else {
                catalog::publish_absent(&tmp, &file)
            }
        }) {
            let _ = fs::remove_file(tmp);
            return Err(e.to_string());
        }
        self.dir = Some(dir.to_owned());
        self.saved = self.rules.clone();
        self.writes = 0;
        self.last_write = None;
        self.cancel();
        Ok(())
    }

    // Queue only a new observation against the exact confirmed before-image.
    pub fn observed(
        &mut self,
        prior_version: u64,
        before: &str,
        after: &str,
        peer: Option<(&Path, &str)>,
    ) {
        self.cancel();
        if self.changed() || self.writes >= 2 {
            return;
        }
        if let Some(edits) = self.saved.transition(before, after) {
            self.pending = Some(Pending {
                prior_version,
                edits,
                peer: peer.map(|(p, s)| (p.to_owned(), s.to_owned())),
                since: Instant::now(),
            });
        }
    }

    pub fn carry_from(&mut self, prior: &Self, version: u64, before: &str, after: &str) {
        if self.saved != prior.saved || prior.changed() {
            return;
        }
        self.writes = prior.writes;
        self.last_write = prior.last_write;
        self.observed(version, before, after, None);
    }

    // No write on mere load, no global filesystem watcher, no blind retry.
    // A change on a named layout outside the verified apply window is ambiguous.
    pub fn prepared(
        &mut self,
        current: &Path,
        raw: &str,
        active: &Path,
        recent_apply: bool,
        now: Instant,
    ) -> Result<Option<(String, Option<(PathBuf, String)>)>, String> {
        let Some(item) = self.pending.as_ref() else {
            return Ok(None);
        };
        let age = now.saturating_duration_since(item.since);
        if age < Duration::from_millis(650) {
            return Ok(None);
        }
        let Some(item) = self.pending.take() else {
            return Ok(None);
        };
        if age > Duration::from_secs(15)
            || self.changed()
            || self.writes >= 2
            || self
                .last_write
                .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_secs(5))
            || item.peer.as_ref().map_or(current, |p| p.0.as_path()) != active
            || (item.peer.is_none() && !recent_apply)
        {
            return Err("延迟变更来源不确定或回退过于频繁，已暂停自动恢复。请在宏中核对。".into());
        }
        let next = patch(raw, item.edits).ok_or("延迟字段已更改，未恢复")?;
        let expected = self
            .saved
            .transition(&next, raw)
            .and_then(|edits| patch(raw, edits));
        if expected.as_ref() != Some(&next) {
            return Err("已保留磁盘上的新修改，未恢复延迟".into());
        }
        Ok(Some((next, item.peer)))
    }

    pub fn repaired(&mut self, now: Instant) {
        self.writes = self.writes.saturating_add(1);
        self.last_write = Some(now);
        self.cancel();
    }
}

#[cfg(test)]
mod tests;

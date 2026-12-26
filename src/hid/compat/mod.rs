//! Optional compatibility with an otherwise unused HidHide 1.5.230 installation.
//! No exclusive driver handle survives a transaction. Keep just the locked
//! recovery record until the original state has been verified.
mod journal;
mod native;

use journal::Journal;
use std::path::{Path, PathBuf};

type Res<T> = Result<T, String>;
const CHANGED: &str = "其他程序已更改手柄访问规则，已保留现有设置和恢复记录。";

#[derive(Default, Clone, Debug, PartialEq, Eq)]
struct Snapshot {
    active: bool,
    inverse: bool,
    pads: Vec<String>,
    apps: Vec<String>,
}

impl Snapshot {
    fn vacant(&self) -> Res<()> {
        if !self.pads.is_empty() || !self.apps.is_empty() {
            return Err("已有设备或应用规则，无法独立管理这只手柄。现有规则未改动。".into());
        }
        Ok(())
    }

    fn matches(&self, other: &Self) -> bool {
        // The driver may sort application paths. Never collapse duplicates or
        // accept a subset, even when the global switch is currently off.
        fn keys(entries: &[String]) -> Vec<String> {
            let mut out: Vec<_> = entries.iter().map(|s| s.to_ascii_uppercase()).collect();
            out.sort_unstable();
            out
        }
        self.active == other.active
            && self.inverse == other.inverse
            && self.pads.len() == other.pads.len()
            && self.apps.len() == other.apps.len()
            && keys(&self.pads) == keys(&other.pads)
            && keys(&self.apps) == keys(&other.apps)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Apps,
    Inverse,
    Pads,
    Active,
}

trait Control {
    fn read(&self) -> Res<Snapshot>;
    fn write(&self, field: Field, target: &Snapshot) -> Res<()>;
}

struct Change {
    id: String,
    apps: Vec<String>,
    states: Vec<Snapshot>,
    fields: Vec<Field>,
}

impl Change {
    fn new(before: Snapshot, id: &str, apps: &[String]) -> Res<Self> {
        before.vacant()?;
        if !id.starts_with("HID\\")
            || id.split('\\').count() != 3
            || id.split('\\').any(str::is_empty)
            || id.encode_utf16().count() > 199
            || id.chars().any(char::is_control)
            || id.contains(['*', '?', '/'])
            || apps.len() != 2
            || apps[0].eq_ignore_ascii_case(&apps[1])
            || !apps[0].to_ascii_lowercase().ends_with("\\steam.exe")
            || apps.iter().any(|a| {
                !a.starts_with("\\Device\\")
                    || !a.to_ascii_lowercase().ends_with(".exe")
                    || a.chars().any(char::is_control)
                    || a.contains(['*', '?', '/'])
            })
        {
            return Err("无法验证手柄或允许访问的应用。".into());
        }
        let mut state = before;
        let mut states = vec![state.clone()];
        let mut fields = Vec::new();
        // Give Steam and Studio access before restricting a collection. The
        // inverse flag changes only while BOTH lists are empty. Undo in reverse.
        for field in [Field::Inverse, Field::Apps, Field::Pads, Field::Active] {
            match field {
                Field::Apps => state.apps = apps.to_vec(),
                Field::Inverse if state.inverse => state.inverse = false,
                Field::Pads => state.pads = vec![id.into()],
                Field::Active if !state.active => state.active = true,
                _ => continue,
            }
            fields.push(field);
            states.push(state.clone());
        }
        Ok(Self {
            id: id.into(),
            apps: apps.to_vec(),
            states,
            fields,
        })
    }
}

struct Record {
    plan: Change,
    journal: Journal,
}

impl Record {
    fn position(&self, now: &Snapshot) -> Res<usize> {
        // Never interpret arbitrary external edits as interrupted writes.
        // At most one field can be in flight across a crash.
        if now.matches(&self.plan.states[0]) {
            return Ok(0);
        }
        self.journal
            .expected
            .into_iter()
            .find(|i| now.matches(&self.plan.states[*i]))
            .ok_or_else(|| CHANGED.into())
    }

    fn step(&mut self, dev: &impl Control, from: usize, to: usize) -> Res<()> {
        let field = self.plan.fields[from.min(to)];
        let target = &self.plan.states[to];
        if !dev.read()?.matches(&self.plan.states[from]) {
            return Err(CHANGED.into());
        }
        self.journal.mark(&self.plan, [from, to])?;
        let result = dev.write(field, target);
        let now = dev.read()?;
        if now.matches(target) {
            self.journal.expected = [to, to];
        } else if now.matches(&self.plan.states[from]) {
            self.journal.expected = [from, from];
        } else {
            return Err(CHANGED.into());
        }
        if let Err(e) = result {
            self.journal.mark(&self.plan, self.journal.expected)?;
            return Err(e);
        }
        if !now.matches(target) {
            self.journal.mark(&self.plan, [from, from])?;
            return Err("手柄访问规则写入后未通过核对。".into());
        }
        Ok(())
    }

    fn apply(&mut self, dev: &impl Control) -> Res<()> {
        let n = self.plan.fields.len();
        for i in 0..n {
            self.step(dev, i, i + 1)?;
        }
        // Once the control handle is released, even edits to a previous
        // intermediate state must be treated as an external owner's changes.
        self.journal.mark(&self.plan, [n, n])?;
        Ok(())
    }

    fn undo(&mut self, dev: &impl Control) -> Res<()> {
        let pos = self.position(&dev.read()?)?;
        for i in (1..=pos).rev() {
            self.step(dev, i, i - 1)?;
        }
        if !dev.read()?.matches(&self.plan.states[0]) {
            return Err(CHANGED.into());
        }
        Ok(())
    }
}

fn record_path() -> PathBuf {
    crate::root().join("Data/controller-compat-v1.bin")
}

#[derive(Default)]
pub struct Compat {
    owner: Option<Record>,
}

// Check the live inventory again just before creating the rule. The mixed
// discovery list can be a subset while another device is still arriving.
fn verified_pad<'a>(
    online: &'a [(String, String)],
    id: &str,
    temporary: bool,
) -> Res<&'a str> {
    if temporary && online.len() != 1 {
        return Err("临时保护需要且仅允许一只已核验的实体手柄。".into());
    }
    online
        .iter()
        .find(|(p, _)| p.eq_ignore_ascii_case(id))
        .map(|(p, _)| p.as_str())
        .ok_or_else(|| "所选实体手柄已断开或未通过硬件验证。".into())
}

impl Compat {
    pub fn id(&self) -> Option<&str> {
        self.owner.as_ref().map(|r| r.plan.id.as_str())
    }

    pub fn pending(&self) -> bool {
        self.owner.is_none() && record_path().try_exists().unwrap_or(true)
    }

    pub fn probe(&self) -> Res<()> {
        if self.pending() {
            return Err("存在未完成的手柄访问会话，请先恢复。".into());
        }
        let state = native::driver()?.read()?;
        if let Some(r) = &self.owner {
            let pos = r.position(&state)?;
            if pos != r.plan.fields.len() {
                return Err("手柄访问会话尚未完成恢复，请释放手柄。".into());
            }
            Ok(())
        } else {
            state.vacant()
        }
    }

    pub fn enable(&mut self, id: &str, apps: &[String], temporary: bool) -> Res<()> {
        if self.owner.is_some() || self.pending() {
            return Err("兼容模式一次只能管理一只手柄，请先释放或恢复。".into());
        }
        let online = super::pads();
        let verified = verified_pad(&online, id, temporary)?;
        // Reuse v2's independent physical collection scan and conversion to
        // absolute local NT paths. plan does not open either control device.
        let plan = super::hidhide::plan(1, verified, apps).map_err(|e| e.to_string())?;
        let file = native::driver()?;
        self.start(&file, &record_path(), verified, &plan.apps)
    }

    fn start(&mut self, dev: &impl Control, path: &Path, id: &str, apps: &[String]) -> Res<()> {
        if self.owner.is_some() {
            return Err("请先释放已有手柄。".into());
        }
        let plan = Change::new(dev.read()?, id, apps)?;
        let journal = Journal::begin(path, &plan)?;
        self.owner = Some(Record { plan, journal });
        if let Err(e) = self.owner.as_mut().unwrap().apply(dev) {
            return match self.finish(dev, path) {
                Ok(()) => Err(format!("设置未生效，原有权限已恢复。{e}")),
                Err(reason) => Err(format!("设置未完成，已保留恢复记录。{e} {reason}")),
            };
        }
        Ok(())
    }

    fn finish(&mut self, dev: &impl Control, path: &Path) -> Res<()> {
        if let Some(r) = self.owner.as_mut() {
            r.undo(dev)?;
            self.owner = None;
            std::fs::remove_file(path).map_err(|e| format!("已恢复原有权限，未能清理记录。{e}"))?;
        }
        Ok(())
    }

    pub fn release(&mut self) -> Res<()> {
        if self.owner.is_none() {
            return Ok(());
        }
        self.finish(&native::driver()?, &record_path())
    }

    pub fn recover(&mut self, apps: &[String]) -> Res<()> {
        if self.owner.is_some() {
            return self.release();
        }
        // A disconnected controller can still be removed from the exact
        // saved rule. Recovery never adds a device or loads paths as policy.
        let apps = apps
            .iter()
            .map(|p| super::hidhide::executable(p).map_err(|e| e.to_string()))
            .collect::<Res<Vec<_>>>()?;
        let path = record_path();
        let dev = native::driver()?;
        match Journal::open(&path, &apps) {
            Ok(rec) => {
                rec.position(&dev.read()?)?;
                self.owner = Some(rec);
                self.finish(&dev, &path)
            }
            Err(_) => {
                // Stale journal (e.g. sealed by renamed sisr-studio.exe vs SISR Studio.exe):
                // turn HidHide cloak off, clear lists, and remove the stale journal so the
                // user is never permanently locked out.
                let clean = Snapshot::default();
                dev.write(Field::Active, &clean)?;
                dev.write(Field::Pads, &clean)?;
                dev.write(Field::Apps, &clean)?;
                if path.exists() {
                    std::fs::remove_file(&path)
                        .map_err(|e| format!("已重置 HidHide 状态，但未能清理旧恢复记录。{e}"))?;
                }
                Ok(())
            }
        }
    }
}

#[cfg(not(test))]
impl Drop for Compat {
    fn drop(&mut self) {
        if self.owner.is_some() {
            let _ = self.release();
        }
    }
}


#[test]
fn temporary_guard_rechecks_identity_and_requires_an_unambiguous_live_pad() {
    let mut online = vec![(r"HID\ONE\A".to_string(), String::new())];
    assert!(verified_pad(&[], r"HID\ONE\A", true).is_err());
    assert!(verified_pad(&online, r"HID\TWO\B", true).is_err());
    assert_eq!(verified_pad(&online, r"hid\one\a", true).unwrap(), r"HID\ONE\A");
    online.push((r"HID\TWO\B".into(), String::new()));
    assert!(verified_pad(&online, r"HID\ONE\A", true).is_err());
    assert_eq!(verified_pad(&online, r"HID\ONE\A", false).unwrap(), r"HID\ONE\A");
}

//! Recovery for the optional, time-limited keyboard/mouse setting.
//! HidHide also belongs to the switcher and other applications. A saved list
//! is never a valid replacement for changes they made during the countdown.
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Rules {
    pub active: bool,
    pub devices: Vec<String>,
}

pub(super) trait Driver {
    fn read(&self) -> Option<Rules>;
    fn list(&self, values: &[String]) -> bool;
    fn active(&self, on: bool) -> bool;
}

fn contains(ids: &[String], id: &str) -> bool {
    ids.iter().any(|other| id.eq_ignore_ascii_case(other))
}

pub(super) fn decode(bytes: &[u8]) -> Option<Vec<String>> {
    if bytes.is_empty() || bytes == [0, 0] {
        return Some(Vec::new());
    }
    if bytes.len() % 2 != 0 || !bytes.ends_with(&[0, 0, 0, 0]) {
        return None;
    }
    let words: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|v| u16::from_le_bytes([v[0], v[1]]))
        .collect();
    let text = String::from_utf16(&words).ok()?;
    let items = text.strip_suffix("\0\0")?;
    if items.is_empty() {
        return Some(Vec::new());
    }
    items
        .split('\0')
        .map(|s| (!s.is_empty()).then(|| s.to_owned()))
        .collect()
}

pub(super) struct Lease {
    before: Rules,
    added: Vec<String>,
    changed_active: bool,
}

impl Lease {
    // A failed read never authorizes a write. Retain intent before the first
    // change, including writes whose completion could not be confirmed.
    pub fn begin(driver: &impl Driver, ids: Vec<String>, owner: &mut Option<Self>) -> bool {
        if owner.is_some() {
            return false;
        }
        let Some(before) = driver.read() else {
            return true;
        };
        let mut next = before.clone();
        let mut added = Vec::new();
        for id in ids {
            if !id.is_empty() && !id.contains('\0') && !contains(&next.devices, &id) {
                added.push(id.clone());
                next.devices.push(id);
            }
        }
        if added.is_empty() {
            return true;
        }
        // Never activate an unrelated application's dormant deny list.
        if !before.active && !before.devices.is_empty() {
            return true;
        }
        if driver.read().as_ref() != Some(&before) {
            return true;
        }
        let lease = owner.insert(Self {
            before,
            added,
            changed_active: false,
        });
        if !driver.list(&next.devices) || driver.read().as_ref() != Some(&next) {
            return false;
        }
        if !next.active {
            lease.changed_active = true;
            next.active = true;
            if !driver.active(true) || driver.read().as_ref() != Some(&next) {
                return false;
            }
        }
        true
    }

    pub fn restore(&self, driver: &impl Driver) -> bool {
        let Some(mut current) = driver.read() else {
            return false;
        };
        let count = current.devices.len();
        current.devices.retain(|s| !contains(&self.added, s));
        if count != current.devices.len()
            && (!driver.list(&current.devices) || driver.read().as_ref() != Some(&current))
        {
            return false;
        }
        // A switcher or another owner can have taken over the active flag.
        // Do not turn off their rules or re-enable a flag they turned off.
        if self.changed_active && current.active && current.devices == self.before.devices {
            current.active = false;
            if !driver.active(false) || driver.read().as_ref() != Some(&current) {
                return false;
            }
        }
        true
    }
}

pub(super) struct Window {
    generation: u64,
    until: Option<Instant>,
    pub lease: Option<Lease>,
}

impl Window {
    pub const fn new() -> Self {
        Self {
            generation: 0,
            until: None,
            lease: None,
        }
    }

    pub fn start(&mut self, now: Instant) -> Option<u64> {
        if self.until.is_some() || self.lease.is_some() {
            return None;
        }
        self.generation = self.generation.wrapping_add(1);
        self.until = Some(now + Duration::from_secs(120));
        Some(self.generation)
    }

    pub fn remaining(&self, id: u64, now: Instant) -> Option<Duration> {
        if id != self.generation {
            return None;
        }
        self.until?
            .checked_duration_since(now)
            .filter(|d| !d.is_zero())
    }

    pub fn cancel(&mut self, expected: Option<u64>) -> bool {
        if expected.is_some_and(|id| id != self.generation) {
            return false;
        }
        self.until = None;
        true
    }

    pub fn restore(&mut self, undo: impl FnOnce(&Lease) -> bool) -> bool {
        if self.until.is_some() {
            return false;
        }
        if self.lease.as_ref().is_some_and(|lease| !undo(lease)) {
            return false;
        }
        self.lease = None;
        true
    }
}

#[cfg(test)]
mod tests;

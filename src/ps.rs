//! Manual global output selection. Native game mode still observes physical pads.
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
static DETECTED: AtomicI32 = AtomicI32::new(1);
static ACTIVE: AtomicI32 = AtomicI32::new(1);
static NS_ACTIVE: AtomicI32 = AtomicI32::new(5);
pub fn observe(inventory: &[(String, String)]) {
    if let [(id, _)] = inventory {
        let model = match crate::hid::product(id) {
            Some((0x054c, 0x0ce6)) => 2,
            Some((0x054c, 0x0df2)) => 3,
            _ => 1,
        };
        DETECTED.store(model, Relaxed);
    }
}
pub fn physical() -> i32 {
    DETECTED.load(Relaxed)
}
pub fn model() -> i32 {
    match crate::desktop::ps_choice() {
        n @ 1..=3 => n,
        _ => 1,
    }
}
pub fn ns_model() -> i32 {
    match crate::desktop::ns_choice() {
        2 => 2,
        _ => 1,
    }
}
pub fn ns_resolve(model: i32) -> i32 {
    match model {
        2 => 2,
        _ => 5,
    }
}
pub fn resolve(family: i32, model: i32) -> i32 {
    match (family, model) {
        (1, 2) => 3,
        (1, 3) => 4,
        _ => family,
    }
}
// Output identity survives missing Windows readback during an intentional pause.
pub fn family_of(device: i32) -> Option<i32> {
    match device {
        0 => Some(0),
        1 | 3 | 4 => Some(1),
        2 | 5 => Some(2),
        _ => None,
    }
}

#[test]
fn pause_keeps_all_six_models_in_the_selected_family() {
    for (device, family) in [(0,0),(1,1),(3,1),(4,1),(2,2),(5,2)] {
        assert_eq!(family_of(device), Some(family));
    }
    assert_eq!(family_of(-1), None);
}

pub fn wanted(family: i32) -> i32 {
    if family == 2 {
        ns_resolve(ns_model())
    } else {
        resolve(family, model())
    }
}
pub fn active(family: i32) -> i32 {
    match family {
        1 => ACTIVE.load(Relaxed),
        2 => NS_ACTIVE.load(Relaxed),
        _ => family,
    }
}
pub fn commit(id: i32) {
    if matches!(id, 1 | 3 | 4) {
        ACTIVE.store(id, Relaxed)
    } else if matches!(id, 2 | 5) {
        NS_ACTIVE.store(id, Relaxed)
    }
}
pub fn target(family: i32, game: bool) -> i32 {
    if family == 2 {
        ns_resolve(ns_model())
    } else if game {
        resolve(family, physical())
    } else {
        wanted(family)
    }
}
pub fn changed(game: bool) -> bool {
    target(1, game) != active(1)
}
pub fn ns_changed(game: bool) -> bool {
    target(2, game) != active(2)
}
pub fn family_changed(family: i32, game: bool) -> bool {
    match family {
        1 => changed(game),
        2 => ns_changed(game),
        _ => false,
    }
}
fn has_0x_suffix(s: &str, prefix: &str) -> bool {
    s.strip_prefix(prefix)
        .is_some_and(|t| t.len() == 2 && t.as_bytes()[0] == b'0' && t.as_bytes()[1].is_ascii_hexdigit())
}
fn has_0x_prefix(s: &str, suffix: &str) -> bool {
    s.strip_suffix(suffix)
        .is_some_and(|h| h.len() == 2 && h.as_bytes()[0] == b'0' && h.as_bytes()[1].is_ascii_hexdigit())
}
pub fn model_from_serial(s: &str) -> Option<i32> {
    let clean = s.trim().to_ascii_lowercase().replace([':', '-'], "");
    if has_0x_suffix(&clean, "dsa5fa9ccf92")
        || has_0x_suffix(&clean, "a5fa9ccf92")
        || has_0x_prefix(&clean, "92cf9cfaa5")
        || has_0x_suffix(&clean, "e55701gtd1190a5")
        || has_0x_suffix(&clean, "e55700gtd1190a5")
    {
        return Some(4);
    }
    if has_0x_suffix(&clean, "dsea5fe9ccf92")
        || has_0x_suffix(&clean, "a5fe9ccf92")
        || has_0x_prefix(&clean, "92cf9cfea5")
        || has_0x_suffix(&clean, "e55e01gtd1190a5")
        || has_0x_suffix(&clean, "e55e00gtd1190a5")
    {
        return Some(5);
    }
    None
}
#[cfg(test)]
pub fn serial(s: &str) -> bool {
    model_from_serial(s).is_some()
}
#[test]
fn five_outputs() {
    assert_eq!(
        [
            resolve(0, 3),
            resolve(1, 1),
            resolve(2, 3),
            resolve(1, 2),
            resolve(1, 3)
        ],
        [0, 1, 2, 3, 4]
    );
    assert!(serial("A5:FE:9C:CF:92:00"));
    assert!(serial("A5:FE:9C:CF:92:01"));
    assert!(serial("A5:FE:9C:CF:92:0F"));
    assert!(serial("0F-92-CF-9C-FE-A5"));
    assert!(!serial("A5:FE:9C:CF:92:10"));
    assert!(!serial("10-92-CF-9C-FE-A5"));
}

pub fn trigger_body(frame: &[u8; 32]) -> Option<[u8; 47]> {
    if frame[..8] == [0; 8] || !matches!(frame[8], 4 | 8 | 12) || frame[31] != 0 {
        return None;
    }
    let mut out = [0; 47];
    out[0] = frame[8];
    if out[0] & 4 != 0 {
        out[10..21].copy_from_slice(&frame[9..20]);
    }
    if out[0] & 8 != 0 {
        out[21..32].copy_from_slice(&frame[20..31]);
    }
    Some(out)
}
pub fn release() -> [u8; 47] {
    let mut out = [0; 47];
    out[0] = 12;
    out[10] = 5;
    out[21] = 5;
    out
}
#[test]
fn independent_triggers() {
    let mut f = [0; 32];
    f[8] = 4;
    f[9..20].fill(7);
    f[20..31].fill(8);
    assert!(trigger_body(&f).is_none());
    f[0] = 1;
    let b = trigger_body(&f).unwrap();
    assert_eq!(b[10..21], [7; 11]);
    assert_eq!(b[21..], [0; 26]);
    f[8] = 12;
    assert_eq!(trigger_body(&f).unwrap()[21..32], [8; 11]);
    f[8] = 13;
    assert!(trigger_body(&f).is_none());
    assert_eq!((release()[0], release()[10], release()[21]), (12, 5, 5));
}

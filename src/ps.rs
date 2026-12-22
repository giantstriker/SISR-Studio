//! Three editor families, five distinct Steam devices. Only a verified physical
//! Sony pad may change automatic selection. Never infer the source from the relay.
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
static DETECTED: AtomicI32 = AtomicI32::new(1);
static ACTIVE: AtomicI32 = AtomicI32::new(1);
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
        _ => physical(),
    }
}
pub fn resolve(family: i32, model: i32) -> i32 {
    match (family, model) {
        (1, 2) => 3,
        (1, 3) => 4,
        _ => family,
    }
}
pub fn wanted(family: i32) -> i32 {
    resolve(family, model())
}
pub fn active(family: i32) -> i32 {
    if family == 1 {
        ACTIVE.load(Relaxed)
    } else {
        family
    }
}
pub fn commit(id: i32) {
    if matches!(id, 1 | 3 | 4) {
        ACTIVE.store(id, Relaxed)
    }
}
pub fn target(family: i32, game: bool) -> i32 {
    if game {
        resolve(family, physical())
    } else {
        wanted(family)
    }
}
pub fn changed(game: bool) -> bool {
    target(1, game) != active(1)
}
pub fn serial(s: &str) -> bool {
    let s = s.trim().to_ascii_lowercase();
    matches!(
        s.replace([':', '-'], "").as_str(),
        "dsa5fa9ccf9200"
            | "a5fa9ccf9200"
            | "dsea5fe9ccf9200"
            | "a5fe9ccf9200"
            | "0092cf9cfaa5"
            | "0092cf9cfea5"
            | "e55701gtd1190a500"
            | "e55e01gtd1190a500"
            | "e55700gtd1190a500"
            | "e55e00gtd1190a500"
    )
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
    assert!(!serial("A5:FE:9C:CF:92:01"));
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

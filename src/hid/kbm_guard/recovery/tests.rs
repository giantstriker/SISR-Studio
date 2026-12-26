use super::*;
use std::cell::{Cell, RefCell};

struct Fake {
    state: RefCell<Rules>,
    reads: Cell<usize>,
    writes: Cell<usize>,
    bad_read: Cell<usize>,
    bad_write: Cell<usize>,
}
fn names(values: &[&str]) -> Vec<String> {
    values.iter().map(|n| n.to_string()).collect()
}
impl Fake {
    fn new(active: bool, devices: &[&str]) -> Self {
        Self {
            state: RefCell::new(Rules {
                active,
                devices: names(devices),
            }),
            reads: Cell::new(0),
            writes: Cell::new(0),
            bad_read: Cell::new(0),
            bad_write: Cell::new(0),
        }
    }
    fn wrote(&self) -> bool {
        self.writes.set(self.writes.get() + 1);
        self.writes.get() != self.bad_write.get()
    }
}
impl Driver for Fake {
    fn read(&self) -> Option<Rules> {
        self.reads.set(self.reads.get() + 1);
        (self.reads.get() != self.bad_read.get()).then(|| self.state.borrow().clone())
    }
    fn list(&self, values: &[String]) -> bool {
        self.state.borrow_mut().devices = values.to_vec();
        self.wrote()
    }
    fn active(&self, on: bool) -> bool {
        self.state.borrow_mut().active = on;
        self.wrote()
    }
}

#[test]
fn invalid_lists_cannot_be_rewritten_as_empty() {
    assert_eq!(decode(&[]), Some(vec![]));
    assert_eq!(decode(&[0, 0]), Some(vec![]));
    for invalid in [
        &[3][..],
        &[5, 0],
        &[9, 0, 0, 0],
        &[0, 216, 0, 0, 0, 0],
        &[0, 0, 0, 0, 1, 0, 0, 0, 0, 0],
    ] {
        assert!(decode(invalid).is_none());
    }
    let bytes = "pad\0手柄\0\0"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    assert_eq!(decode(&bytes), Some(names(&["pad", "手柄"])));
}

#[test]
fn stop_during_discovery_and_late_drop_cannot_touch_the_next_session() {
    let now = Instant::now();
    let mut w = Window::new();
    let first = w.start(now).unwrap();
    assert_eq!(w.remaining(first, now), Some(Duration::from_secs(120)));
    assert_eq!(w.remaining(first, now + Duration::from_secs(120)), None);
    assert!(w.cancel(None));
    assert_eq!(w.remaining(first, now), None);
    let second = w.start(now).unwrap();
    assert!(w.start(now).is_none());
    assert!(w.remaining(first, now).is_none());
    assert!(!w.cancel(Some(first)));
    assert!(w.remaining(second, now).is_some());
    assert!(w.cancel(Some(second)));
}

#[test]
fn unknown_and_inactive_foreign_lists_never_trigger_a_write() {
    for failure in [1, 2] {
        let fake = Fake::new(true, &["existing"]);
        fake.bad_read.set(failure);
        let mut owner = None;
        assert!(Lease::begin(&fake, names(&["temp"]), &mut owner));
        assert!(owner.is_none());
        assert_eq!(fake.writes.get(), 0);
    }
    let fake = Fake::new(false, &["foreign"]);
    let mut owner = None;
    assert!(Lease::begin(&fake, names(&["temp"]), &mut owner));
    assert!(owner.is_none());
    assert_eq!(fake.writes.get(), 0);
}

#[test]
fn do_not_recreate_removed_rules_or_remove_the_switchers_new_pad() {
    let fake = Fake::new(true, &["pad-a", "owned-elsewhere"]);
    let mut owner = None;
    assert!(Lease::begin(
        &fake,
        names(&["TEMP", "temp", "PAD-A"]),
        &mut owner
    ));
    assert_eq!(
        fake.state.borrow().devices,
        names(&["pad-a", "owned-elsewhere", "TEMP"])
    );
    fake.state.borrow_mut().devices = names(&["temp", "pad-b", "pad-a"]);
    fake.state.borrow_mut().active = false;
    let lease = owner.unwrap();
    assert!(lease.restore(&fake));
    assert!(lease.restore(&fake));
    assert_eq!(fake.state.borrow().devices, names(&["pad-b", "pad-a"]));
    assert!(!fake.state.borrow().active);
}

#[test]
fn another_active_owner_is_not_disabled() {
    let fake = Fake::new(false, &[]);
    let mut owner = None;
    assert!(Lease::begin(&fake, names(&["temp"]), &mut owner));
    fake.state.borrow_mut().devices.push("new pad".into());
    assert!(owner.unwrap().restore(&fake));
    assert!(fake.state.borrow().active);
    assert_eq!(fake.state.borrow().devices, names(&["new pad"]));
}

#[test]
fn incomplete_writes_or_readback_keep_the_lease_until_retry_succeeds() {
    for (bad_read, bad_write) in [
        (3, 0),
        (4, 0),
        (0, 1),
        (0, 2),
        (5, 0),
        (6, 0),
        (7, 0),
        (0, 3),
        (0, 4),
    ] {
        let fake = Fake::new(false, &[]);
        fake.bad_read.set(bad_read);
        fake.bad_write.set(bad_write);
        let mut w = Window::new();
        let id = w.start(Instant::now()).unwrap();
        let started = Lease::begin(&fake, names(&["temp"]), &mut w.lease);
        assert!(w.cancel(Some(id)));
        let restored = w.restore(|lease| lease.restore(&fake));
        assert!(!started || !restored);
        if !restored {
            assert!(w.start(Instant::now()).is_none());
            assert!(w.restore(|lease| lease.restore(&fake)));
        }
        assert!(w.lease.is_none());
        assert!(fake.state.borrow().devices.is_empty());
        assert!(!fake.state.borrow().active);
    }
}

//! Stateful fake control endpoint. No test opens a driver or touches Studio data.
use super::*;
use std::{
    cell::RefCell,
    fs,
    sync::atomic::{AtomicU64, Ordering},
};

const PAD: &str = r"HID\VID_054C&PID_09CC\A";
fn apps() -> Vec<String> {
    vec![
        r"\Device\Disk1\Steam\steam.exe".into(),
        r"\Device\Disk2\手柄\Studio.exe".into(),
    ]
}
struct Temp(PathBuf);
impl Temp {
    fn path() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(std::env::temp_dir().join(format!(
                "studio-compat-{}-{}-{}.bin",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            )))
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
#[derive(Default)]
struct Fake {
    current: RefCell<Snapshot>,
    writes: RefCell<Vec<Field>>,
    fail: RefCell<Vec<usize>>,
}
impl Control for Fake {
    fn read(&self) -> Res<Snapshot> {
        Ok(self.current.borrow().clone())
    }
    fn write(&self, field: Field, to: &Snapshot) -> Res<()> {
        self.writes.borrow_mut().push(field);
        if self.fail.borrow().contains(&self.writes.borrow().len()) {
            return Err("mock write failure".into());
        }
        let mut now = self.current.borrow_mut();
        match field {
            Field::Active => now.active = to.active,
            Field::Inverse => {
                assert!(now.pads.is_empty() && now.apps.is_empty());
                now.inverse = to.inverse;
            }
            Field::Apps => now.apps = to.apps.clone(),
            Field::Pads => now.pads = to.pads.clone(),
        }
        Ok(())
    }
}

#[test]
fn preserve_empty_switches_and_hold_only_the_private_journal() {
    for active in [false, true] {
        for inverse in [false, true] {
            let temp = Temp::path();
            let dev = Fake::default();
            *dev.current.borrow_mut() = Snapshot {
                active,
                inverse,
                ..Default::default()
            };
            let before = dev.read().unwrap();
            let mut access = Compat::default();
            access.start(&dev, &temp.0, PAD, &apps()).unwrap();
            assert_eq!(access.id(), Some(PAD));
            assert_eq!(
                dev.read().unwrap(),
                Snapshot {
                    active: true,
                    inverse: false,
                    pads: vec![PAD.into()],
                    apps: apps()
                }
            );
            assert!(Journal::open(&temp.0, &apps()).is_err());
            assert!(access.start(&dev, &temp.0, PAD, &apps()).is_err());
            access.finish(&dev, &temp.0).unwrap();
            assert_eq!(dev.read().unwrap(), before);
            assert!(access.id().is_none() && !temp.0.exists());
        }
    }
}

#[test]
fn reject_preexisting_lists_even_if_inactive_or_matching() {
    for inverse in [false, true] {
        for (pads, allowed) in [
            (vec![PAD.into()], vec![]),
            (vec![], apps()),
            (vec![r"HID\KEYBOARD\A".into()], apps()),
        ] {
            let temp = Temp::path();
            let dev = Fake::default();
            *dev.current.borrow_mut() = Snapshot {
                inverse,
                pads,
                apps: allowed,
                ..Default::default()
            };
            assert!(
                Compat::default()
                    .start(&dev, &temp.0, PAD, &apps())
                    .is_err()
            );
            assert!(dev.writes.borrow().is_empty() && !temp.0.exists());
        }
    }
}

#[test]
fn rollback_all_prefixes_and_keep_id_after_failed_rollback() {
    for i in 1..=4 {
        let temp = Temp::path();
        let dev = Fake::default();
        dev.current.borrow_mut().inverse = true;
        let before = dev.read().unwrap();
        *dev.fail.borrow_mut() = vec![i];
        let mut access = Compat::default();
        assert!(access.start(&dev, &temp.0, PAD, &apps()).is_err());
        assert!(access.id().is_none() && !temp.0.exists());
        assert_eq!(dev.read().unwrap(), before);
    }
    let temp = Temp::path();
    let dev = Fake::default();
    dev.current.borrow_mut().inverse = true;
    let before = dev.read().unwrap();
    *dev.fail.borrow_mut() = vec![4, 5];
    let mut access = Compat::default();
    assert!(access.start(&dev, &temp.0, PAD, &apps()).is_err());
    assert_eq!(access.id(), Some(PAD));
    assert!(temp.0.exists());
    drop(access);
    let mut restarted = Compat {
        owner: Some(Journal::open(&temp.0, &apps()).unwrap()),
    };
    restarted.finish(&dev, &temp.0).unwrap();
    assert_eq!(dev.read().unwrap(), before);
}

#[test]
fn external_edits_to_even_a_valid_prefix_are_not_rolled_back() {
    let temp = Temp::path();
    let dev = Fake::default();
    let mut access = Compat::default();
    access.start(&dev, &temp.0, PAD, &apps()).unwrap();
    dev.current.borrow_mut().active = false;
    let count = dev.writes.borrow().len();
    assert!(access.finish(&dev, &temp.0).is_err());
    assert_eq!(access.id(), Some(PAD));
    drop(access);
    let mut restarted = Compat {
        owner: Some(Journal::open(&temp.0, &apps()).unwrap()),
    };
    assert!(restarted.finish(&dev, &temp.0).is_err());
    dev.current.borrow_mut().apps.push("external".into());
    assert!(restarted.finish(&dev, &temp.0).is_err());
    assert_eq!(dev.writes.borrow().len(), count);
    assert!(temp.0.exists());
}

#[test]
fn interrupted_set_recovers_only_its_recorded_endpoints() {
    for observed in [1, 2, 3] {
        let temp = Temp::path();
        let dev = Fake::default();
        let plan = Change::new(Snapshot::default(), PAD, &apps()).unwrap();
        let mut journal = Journal::begin(&temp.0, &plan).unwrap();
        journal.mark(&plan, [0, 1]).unwrap();
        journal.mark(&plan, [1, 2]).unwrap();
        *dev.current.borrow_mut() = plan.states[observed].clone();
        drop(journal);
        let mut access = Compat {
            owner: Some(Journal::open(&temp.0, &apps()).unwrap()),
        };
        if observed == 3 {
            assert!(access.finish(&dev, &temp.0).is_err());
            assert!(dev.writes.borrow().is_empty());
        } else {
            access.finish(&dev, &temp.0).unwrap();
            assert_eq!(dev.read().unwrap(), Snapshot::default());
        }
    }
}

#[test]
fn interrupted_restore_and_wrong_app_or_corrupt_record() {
    let temp = Temp::path();
    let dev = Fake::default();
    let mut access = Compat::default();
    access.start(&dev, &temp.0, PAD, &apps()).unwrap();
    *dev.fail.borrow_mut() = vec![5];
    assert!(access.finish(&dev, &temp.0).is_err());
    drop(access);
    let bytes = fs::read(&temp.0).unwrap();
    assert!(!bytes.windows(PAD.len()).any(|w| w == PAD.as_bytes()));
    assert!(Journal::open(&temp.0, &["wrong".into()]).is_err());
    let mut bad = bytes.clone();
    bad[5] ^= 0xFF;
    fs::write(&temp.0, bad).unwrap();
    assert!(Journal::open(&temp.0, &apps()).is_err());
    fs::write(&temp.0, bytes).unwrap();
    let mut restarted = Compat {
        owner: Some(Journal::open(&temp.0, &apps()).unwrap()),
    };
    restarted.finish(&dev, &temp.0).unwrap();
    assert_eq!(dev.read().unwrap(), Snapshot::default());
    assert!(!temp.0.exists());
}

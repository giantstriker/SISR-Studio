//! Fully in-memory v2 control handles. No device, Steam installation or files.
use super::*;
use std::sync::{Arc, Mutex};

const A: &str = r"HID\VID_054C&PID_09CC\A";
const B: &str = r"HID\VID_054C&PID_09CC\B";

fn apps() -> Vec<String> {
    vec![r"C:\Steam\steam.exe".into(), r"C:\Studio\Studio.exe".into()]
}

#[derive(Default)]
struct State {
    handles: BTreeMap<u64, Rules>,
    opens: u64,
    writes: u64,
    fail_readback: bool,
}

#[derive(Default, Clone)]
struct Driver(Arc<Mutex<State>>);

struct Mock {
    driver: Driver,
    id: u64,
}

impl Driver {
    fn open(&self) -> ghh::Result<Mock> {
        let mut state = self.0.lock().unwrap();
        state.opens += 1;
        let id = state.opens;
        state.handles.insert(
            id,
            Rules {
                revision: 100 * id,
                ..Rules::default()
            },
        );
        Ok(Mock {
            driver: self.clone(),
            id,
        })
    }

    fn unplug(&self, pad: &str) {
        for r in self.0.lock().unwrap().handles.values_mut() {
            if r.pads.iter().any(|p| p == pad) {
                *r = Rules {
                    revision: r.revision + 1,
                    ..Rules::default()
                };
            }
        }
    }
}

impl Drop for Mock {
    fn drop(&mut self) {
        self.driver.0.lock().unwrap().handles.remove(&self.id);
    }
}

impl Lease for Mock {
    fn read(&self) -> ghh::Result<Rules> {
        Ok(self.driver.0.lock().unwrap().handles[&self.id].clone())
    }

    fn claim(&mut self, revision: u64, id: &str, apps: &[String]) -> ghh::Result<Rules> {
        let mut s = self.driver.0.lock().unwrap();
        assert_eq!(revision, s.handles[&self.id].revision);
        if s.handles.values().any(|r| r.pads.iter().any(|p| p == id)) {
            return Err(ghh::Error {
                code: ghh::ErrorCode::Busy,
                message: "occupied".into(),
            });
        }
        if !matches!(id, A | B) {
            return Err("unverified".into());
        }
        let rule = Rules {
            revision: revision + 1,
            active: true,
            pads: vec![id.into()],
            apps: apps.to_vec(),
        };
        s.handles.insert(self.id, rule.clone());
        s.writes += 1;
        Ok(rule)
    }

    fn toggle(&mut self, revision: u64, active: bool) -> ghh::Result<Rules> {
        let mut s = self.driver.0.lock().unwrap();
        let r = s.handles.get_mut(&self.id).unwrap();
        if r.revision != revision || r.pads.is_empty() {
            return Err("stale".into());
        }
        r.active = active;
        r.revision += 1;
        let actual = r.clone();
        s.writes += 1;
        if s.fail_readback {
            return Err("unconfirmed".into());
        }
        Ok(actual)
    }
}

#[test]
fn idle_detection_and_missing_control_endpoint_never_claim() {
    let driver = Driver::default();
    let mut access = Access::default();
    access.check(|| driver.open().map(drop)).unwrap();
    assert!(!access.active());
    assert!(access.check(|| Err("no endpoint".into())).is_err());
    for bad in ["", "XInput", "HID\\BAD\0ID", r"HID\KEYBOARD\ABC"] {
        assert!(access.claim(bad, &apps(), || driver.open()).is_err());
    }
    assert!(access.set_active(A, true).is_err());
    assert!(access.release(A).is_err());
    let state = driver.0.lock().unwrap();
    assert!(state.handles.is_empty());
    assert_eq!(state.writes, 0);
}

#[test]
fn explicit_sessions_are_independent_and_pause_keeps_ownership() {
    let driver = Driver::default();
    let mut mine = Access::default();
    let mut other = Access::default();
    mine.claim(&A.to_ascii_lowercase(), &apps(), || driver.open())
        .unwrap();
    assert_eq!(mine.state(A), Some(true));
    assert_eq!(other.state(A), None);
    assert!(mine.claim(A, &apps(), || driver.open()).is_err());
    mine.set_active(A, false).unwrap();
    assert!(mine.active());
    assert_eq!(mine.state(A), Some(false));
    assert_eq!(
        other.claim(A, &apps(), || driver.open()).unwrap_err(),
        "occupied"
    );
    mine.claim(B, &apps(), || driver.open()).unwrap();
    mine.check(|| panic!("existing handles suffice")).unwrap();
    assert_eq!(mine.state(B), Some(true));
    mine.set_active(A, true).unwrap();
    assert_eq!(mine.state(A), Some(true));
    mine.release(A).unwrap();
    other.claim(A, &apps(), || driver.open()).unwrap();
    assert!(mine.release(A).is_err());
    mine.release_all().unwrap();
    assert!(!mine.active());
    assert_eq!(other.state(A), Some(true));
    {
        let s = driver.0.lock().unwrap();
        assert_eq!(s.handles.len(), 1);
        assert_eq!(s.handles.values().next().unwrap().apps, apps());
    }
    drop(other);
    assert!(driver.0.lock().unwrap().handles.is_empty());
}

#[test]
fn disconnect_or_stale_revision_never_reacquires_a_controller() {
    let driver = Driver::default();
    let mut access = Access::default();
    access.claim(A, &apps(), || driver.open()).unwrap();
    access.claim(B, &apps(), || driver.open()).unwrap();
    driver.unplug(A);
    access.check(|| panic!("B remains attached")).unwrap();
    assert_eq!(access.state(A), None);
    assert_eq!(access.state(B), Some(true));
    driver.unplug(B);
    assert!(access.set_active(B, false).is_err());
    assert!(!access.active());
    access.check(|| driver.open().map(drop)).unwrap();
    let state = driver.0.lock().unwrap();
    assert_eq!(state.writes, 2);
    assert!(state.handles.is_empty());
}

#[test]
fn unconfirmed_change_drops_only_its_own_handle() {
    let driver = Driver::default();
    let mut access = Access::default();
    access.claim(A, &apps(), || driver.open()).unwrap();
    access.claim(B, &apps(), || driver.open()).unwrap();
    driver.0.lock().unwrap().fail_readback = true;
    assert!(access.set_active(A, false).is_err());
    assert_eq!(access.state(A), None);
    assert_eq!(access.state(B), Some(true));
    assert_eq!(driver.0.lock().unwrap().handles.len(), 1);
}

#[test]
fn shared_backend_only_when_v2_is_absent() {
    use ghh::ErrorCode::*;
    let probe = |code| {
        select_backend(Err(ghh::Error {
            code,
            message: String::new(),
        }))
    };
    assert!(!select_backend(Ok(())).unwrap());
    assert!(probe(NoEndpoint).unwrap());
    for code in [
        Denied,
        Busy,
        Conflict,
        Invalid,
        Offline,
        Protocol,
        Io,
        Unconfirmed,
        Internal,
    ] {
        assert_eq!(probe(code).unwrap_err().code, code);
    }
}

/// Opt-in only. The operator must explicitly supply one connected collection ID.
/// Never run this as part of the portable smoke test or on a production game session.
#[test]
#[ignore = "temporarily changes shared HidHide filters on a consenting Windows test machine"]
fn live_compat_roundtrip() -> Result<(), String> {
    let id = std::env::var("STUDIO_TEST_COMPAT_DEVICE").map_err(|_| "explicit device required")?;
    let mut access = Access::default();
    let status = Status::capture(&mut access);
    status.current?;
    if !status.compat
        || status.pending
        || status.devices.len() != 1
        || !status.devices[0].id.eq_ignore_ascii_case(&id)
    {
        return Err(
            "expected exactly the requested physical controller and idle compatibility mode".into(),
        );
    }
    let apps = status.apps?;
    access.enable(&id, &apps, true)?;
    // Finish restoration before evaluating any assertions.
    let active = Status::capture(&mut access);
    access.release(&id)?;
    let after = Status::capture(&mut access);
    active.current?;
    after.current?;
    assert!(
        active.compat
            && !active.pending
            && active
                .devices
                .iter()
                .any(|d| d.restricted && d.id.eq_ignore_ascii_case(&id))
    );
    assert!(after.compat && !after.pending && after.devices.iter().all(|d| !d.restricted));
    assert!(!access.active());
    Ok(())
}

mod remembered {
    use super::*;
    use crate::hid::Remembered;
    use std::{fs, path::PathBuf};

    struct File(PathBuf);
    impl File {
        fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let time = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            Self(std::env::temp_dir().join(format!(
                "studio-remember-{}-{n}-{time}.json",
                std::process::id()
            )))
        }
        fn read(&self) -> Remembered {
            Remembered::from_path(self.0.clone()).unwrap()
        }
    }
    impl Drop for File {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    // The status fixture represents the intersection of both physically verified
    // lists. Only these devices may ever reach the driver simulation.
    fn status(compat: bool, ids: &[&str]) -> Status {
        Status {
            compat,
            pending: false,
            current: Ok(()),
            apps: Ok(apps()),
            devices: ids
                .iter()
                .map(|id| Controller {
                    id: (*id).into(),
                    name: "Gamepad".into(),
                    detail: "test".into(),
                    restricted: false,
                    paused: false,
                })
                .collect(),
        }
    }

    #[test]
    fn exit_preserves_choices_late_connection_and_disable_are_per_device() {
        let file = File::new();
        let driver = Driver::default();
        let mut access = Access::default();
        let mut prefs = file.read();
        assert!(!prefs.waiting());
        for id in [A, B] {
            access.claim(id, &apps(), || driver.open()).unwrap();
            prefs.remember(id, false).unwrap();
        }
        access.release_all().unwrap();
        assert!(!access.active());
        assert_eq!(file.read().count(), 2);
        assert!(!fs::read_to_string(&file.0).unwrap().contains(".exe"));

        let mut boot = file.read();
        let mut enable = |id: &str, paths: &[String], compat: bool| {
            assert!(!compat);
            assert_eq!(paths, apps());
            access.claim(id, paths, || driver.open())
        };
        assert_eq!(boot.replay(&status(false, &[A]), &mut enable).unwrap(), [A]);
        assert!(boot.waiting());
        assert_eq!(
            boot.replay(&status(false, &[A, B]), &mut enable).unwrap(),
            [B]
        );
        assert!(!boot.waiting());
        assert!(
            boot.replay(&status(false, &[A, B]), |_, _, _| panic!())
                .unwrap()
                .is_empty()
        );
        access.set_active(A, false).unwrap();
        boot.forget(Some(A)).unwrap();
        assert!(!file.read().contains(A));
        assert!(file.read().contains(B));
        access.set_active(A, true).unwrap();
        boot.remember(A, false).unwrap();
        access.release(B).unwrap();
        boot.forget(Some(B)).unwrap();
        access.release_all().unwrap();
        assert!(file.read().contains(A));
        assert!(!file.read().contains(B));
        boot.forget(None).unwrap();
        assert!(!file.read().waiting());
    }

    #[test]
    fn only_matching_online_device_backend_and_clean_state_can_replay() {
        let file = File::new();
        let mut prefs = file.read();
        prefs.remember(A, true).unwrap();
        prefs.remember(B, true).unwrap();
        assert_eq!(prefs.count(), 1);
        let mut boot = file.read();
        assert!(
            boot.replay(&status(true, &[A]), |_, _, _| panic!())
                .unwrap()
                .is_empty()
        );
        assert!(boot.waiting());
        assert_eq!(
            boot.replay(&status(true, &[A, B]), |id, paths, compat| {
                assert!(compat);
                assert_eq!(paths, apps());
                assert_eq!(id, B);
                Ok(())
            })
            .unwrap(),
            [B]
        );

        let mut blocked = status(true, &[B]);
        blocked.current = Err("external rules".into());
        let mut pending = status(true, &[B]);
        pending.pending = true;
        let mut extra = status(true, &[B]);
        extra.apps.as_mut().unwrap().push("other.exe".into());
        for s in [status(false, &[B]), blocked, pending, extra] {
            let mut boot = file.read();
            assert!(boot.replay(&s, |_, _, _| panic!()).is_err());
            assert!(!boot.waiting());
        }
        let mut waiting = file.read();
        prefs.forget(None).unwrap();
        assert!(
            waiting
                .replay(&status(true, &[B]), |_, _, _| panic!())
                .is_err()
        );
    }

    #[test]
    fn occupied_and_unverified_controllers_are_never_taken_over() {
        let file = File::new();
        let driver = Driver::default();
        let mut external = Access::default();
        external.claim(A, &apps(), || driver.open()).unwrap();
        let mut prefs = file.read();
        prefs.remember(A, false).unwrap();
        prefs.remember(r"HID\VIRTUAL\FORGED", false).unwrap();
        let mut boot = file.read();
        let mut access = Access::default();
        assert!(
            boot.replay(&status(false, &[A, B]), |id, paths, _| {
                assert_eq!(id, A);
                access.claim(id, paths, || driver.open())
            })
            .is_err()
        );
        assert_eq!(external.state(A), Some(true));
        assert!(!access.active());
        assert_eq!(driver.0.lock().unwrap().writes, 1);
        external.release_all().unwrap();
        assert!(
            boot.replay(&status(false, &[A, B]), |_, _, _| panic!())
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn old_and_malformed_preferences_do_not_authorize_access() {
        let file = File::new();
        for invalid in [
            serde_json::json!([A]),
            serde_json::json!({"version":2,"devices":[A],"compat":false,"apps":["other.exe"]}),
            serde_json::json!({"version":2,"devices":[A,B],"compat":true}),
            serde_json::json!({"version":2,"devices":["*"],"compat":false}),
        ] {
            fs::write(&file.0, invalid.to_string()).unwrap();
            assert!(Remembered::from_path(file.0.clone()).is_err());
        }
    }
}

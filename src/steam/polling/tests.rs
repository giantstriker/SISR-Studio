use super::*;

const A: Session = Session {
    pid: 31,
    created: 1000,
};
const B: Session = Session {
    pid: 31,
    created: 1001,
};

#[derive(Default)]
struct Sim {
    value: i32,
    log: Vec<(i32, i32)>,
    stored: Option<Undo>,
    unavailable: bool,
    readback_lost: bool,
    save_blocked: bool,
    change_outside: Option<i32>,
    ignored: bool,
}

impl Backend for Sim {
    fn read(&mut self) -> ResultOf<i32> {
        if self.unavailable || self.readback_lost && !self.log.is_empty() {
            return Err(Status::Unable);
        }
        Ok(self.value)
    }
    fn save(&mut self, record: Option<Undo>) -> ResultOf<()> {
        if self.save_blocked {
            return Err(Status::Storage);
        }
        self.stored = record;
        Ok(())
    }
    fn change(&mut self, from: i32, to: i32) -> ResultOf<()> {
        assert_eq!(
            self.stored
                .expect("record must precede any command")
                .original,
            from.max(to)
        );
        if let Some(change) = self.change_outside.take() {
            self.value = change;
        }
        if self.value != from {
            return Err(Status::Changed);
        }
        self.log.push((from, to));
        if !self.ignored {
            self.value = to;
        }
        Ok(())
    }
}

impl Sim {
    fn run(&mut self, session: Session, enabled: bool, explicit: bool) -> Status {
        let previous = self.stored;
        reconcile(self, session, enabled, previous, explicit).unwrap_or_else(|s| s)
    }
}

#[test]
fn non_default_original_survives_studio_restart_and_round_trips_exactly() {
    for original in [1, 250, 777, 1000, 2000, 5000, 10000, i32::MAX] {
        let mut sim = Sim {
            value: original,
            ..Default::default()
        };
        assert_eq!(sim.run(A, true, true), Status::Active);
        let data = json!({(ENABLED):true,(UNDO):sim.stored});
        sim.stored = saved(&serde_json::from_str(&data.to_string()).unwrap()).unwrap();
        assert_eq!(sim.run(A, true, false), Status::Active);
        assert_eq!(sim.run(A, false, true), Status::Restored);
        assert_eq!(sim.run(A, false, true), Status::Off);
        assert_eq!(sim.log, [(original, 0), (0, original)]);
        assert_eq!(sim.value, original);
        assert!(sim.stored.is_none());
    }
}

#[test]
fn originally_unlocked_is_never_overwritten() {
    let mut sim = Sim::default();
    assert_eq!(sim.run(A, true, true), Status::Existing);
    assert_eq!(sim.run(A, false, true), Status::Preserved);
    assert!(sim.log.is_empty());
    assert_eq!(sim.value, 0);
}

#[test]
fn newer_user_setting_wins_until_an_explicit_request() {
    let mut sim = Sim {
        value: 1000,
        ..Default::default()
    };
    assert_eq!(sim.run(A, true, true), Status::Active);
    sim.value = 400;
    for _ in 0..20 {
        assert_eq!(sim.run(A, true, false), Status::Changed);
    }
    assert_eq!(sim.run(A, false, true), Status::Preserved);
    assert_eq!(sim.log, [(1000, 0)]);
    assert_eq!(sim.value, 400);
    assert_eq!(sim.run(A, true, true), Status::Active);
    sim.value = 900;
    assert_eq!(sim.run(A, true, true), Status::Active);
    assert_eq!(sim.run(A, false, true), Status::Restored);
    assert_eq!(sim.value, 900);
}

#[test]
fn stale_compare_does_not_replace_a_concurrent_change_in_either_direction() {
    let mut sim = Sim {
        value: 2000,
        change_outside: Some(750),
        ..Default::default()
    };
    assert_eq!(sim.run(A, true, true), Status::Changed);
    assert!(sim.log.is_empty());
    assert_eq!(sim.run(A, true, true), Status::Active);
    sim.change_outside = Some(350);
    assert_eq!(sim.run(A, false, true), Status::Preserved);
    assert_eq!(sim.log, [(750, 0)]);
    assert_eq!(sim.value, 350);
}

#[test]
fn pid_reuse_never_applies_an_old_restore() {
    let mut sim = Sim {
        value: 3000,
        ..Default::default()
    };
    assert_eq!(sim.run(A, true, true), Status::Active);
    assert_eq!(sim.run(B, false, true), Status::Expired);
    assert_eq!(sim.value, 0);
    assert!(sim.stored.is_none());
    sim.value = 3000;
    assert_eq!(sim.run(A, true, true), Status::Active);
    sim.value = 850;
    assert_eq!(sim.run(B, true, false), Status::Active);
    assert_eq!(sim.run(B, false, true), Status::Restored);
    assert_eq!(sim.value, 850);
}

#[test]
fn bad_configuration_or_no_read_never_writes() {
    for bad in [
        json!("2000"),
        json!({}),
        json!({"session":A,"original":-1}),
        json!({"session":A,"original":"0;quit"}),
        json!({"session":A,"original":i64::MAX}),
    ] {
        assert_eq!(saved(&json!({(UNDO):bad})), Err(Status::Storage));
    }
    let mut sim = Sim {
        value: 2000,
        unavailable: true,
        ..Default::default()
    };
    assert_eq!(sim.run(A, true, true), Status::Unable);
    sim.unavailable = false;
    sim.save_blocked = true;
    assert_eq!(sim.run(A, true, true), Status::Storage);
    assert!(sim.log.is_empty());
    assert!(sim.stored.is_none());
}

#[test]
fn readback_timeout_keeps_recovery_even_after_a_successful_send() {
    let mut sim = Sim {
        value: 750,
        readback_lost: true,
        ..Default::default()
    };
    assert_eq!(sim.run(A, true, true), Status::Unconfirmed);
    assert_eq!(sim.stored.unwrap().original, 750);
    assert_eq!(sim.run(A, false, true), Status::Unable);
    sim.readback_lost = false;
    assert_eq!(sim.run(A, false, false), Status::Restored);
    assert_eq!(sim.value, 750);
}

#[test]
fn a_silent_client_cannot_confirm_a_write_or_discard_a_restore() {
    let mut sim = Sim {
        value: 700,
        ignored: true,
        ..Default::default()
    };
    assert_eq!(sim.run(A, true, true), Status::Unconfirmed);
    sim.ignored = false;
    assert_eq!(sim.run(A, true, true), Status::Active);
    sim.ignored = true;
    assert_eq!(sim.run(A, false, true), Status::Unconfirmed);
    assert_eq!(sim.stored.unwrap().original, 700);
    sim.ignored = false;
    assert_eq!(sim.run(A, false, false), Status::Restored);
    assert!(sim.stored.is_none());
}

#[test]
fn idle_and_malformed_preference_do_not_contact_steam_and_pending_changes_coalesce() {
    let mut controller = Controller::default();
    controller.init(&json!({(ENABLED):"yes"}));
    assert!(!controller.enabled);
    assert!(!controller.tick());
    assert!(controller.job.is_none());
    controller.init(&json!({(ENABLED):false,(UNDO):{"session":A,"original":1234}}));
    assert_eq!(controller.queued, Some(false));
    controller.schedule(true);
    controller.schedule(false);
    assert_eq!(controller.queued, Some(true));
    assert!(!controller.confirmed());
}

#[test]
#[ignore = "explicit read-only query, existing Steam connection required"]
fn read_current_steam_interval_only() {
    assert_eq!(std::env::var("SISR_QA_READ_STEAM_RATE").as_deref(), Ok("1"));
    let session = Session::active().expect("Steam not running");
    let current = Live {
        session,
        enabled: false,
    }
    .read()
    .expect("Steam did not report controller_rate");
    println!("controller_rate = {current} us");
}

#[test]
fn rapid_offline_toggles_persist_only_the_decision_and_preserve_other_preferences() {
    let directory = std::env::temp_dir().join(format!(
        "sisr-rate-{}-{}",
        std::process::id(),
        crate::version()
    ));
    std::fs::create_dir(&directory).unwrap();
    let file = directory.join("settings.json");
    let mut control = Controller::default();
    control.toggle_in(&directory).unwrap();
    assert!(!file.exists(), "smoke and probe controls are inert");
    let prefs = json!({"Other":42, "Profile":"user game.vdf"});
    std::fs::write(&file, prefs.to_string()).unwrap();
    control.init(&prefs);
    for _ in 0..8 {
        control.toggle_in(&directory).unwrap();
        assert_eq!(control.queued, Some(true));
        control.toggle_in(&directory).unwrap();
        assert!(!control.tick());
        assert!(control.next.is_none());
        assert!(control.queued.is_none());
        assert!(!control.enabled);
    }
    let saved: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(
        saved,
        json!({"Other":42, "Profile":"user game.vdf", (ENABLED):false})
    );
    std::fs::write(&file, "broken").unwrap();
    assert!(control.toggle_in(&directory).is_err());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "broken");
    assert!(!control.enabled);
    assert!(control.queued.is_none());
    std::fs::remove_file(&file).unwrap();
    std::fs::remove_dir(&directory).unwrap();
}

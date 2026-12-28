//! Regression coverage for the neutral MS profile. Never toggle the process-wide
//! switch here, so these tests can run alongside the regular (direct-mode) suite.
use super::*;
use profiles::{SetAction, TriggerEdge};

fn tuned() -> MsGyroConfig {
    let mut c = MsGyroConfig {
        space: SpaceKind::PlayerTurn,
        sensitivity: 5.0,
        vertical_ratio: 1.31,
        invert_y: true,
        auto_calibrate: true,
        smoothing: SmoothingKind::OneEuro,
        hold_angles: [17., -30., 12.],
        noise_threshold: 0.5,
        stability_enabled: true,
        ..Default::default()
    };
    c.accel.curve = CurveKind::Bezier;
    c.accel.bezier_points = curves::legacy_bezier_points();
    c
}

#[test]
fn new_and_reloaded_defaults_have_unity_gain_at_every_speed() {
    let cfg = MsGyroConfig::default();
    assert_eq!(cfg, MsGyroConfig::from_json(&cfg.to_json()));
    for payload in [json!({}), json!({"enabled":true}), Value::Null] {
        assert_eq!(cfg, MsGyroConfig::from_json(&payload));
    }
    assert_eq!(
        (
            cfg.sensitivity,
            cfg.vertical_ratio,
            cfg.accel.fast_multiplier
        ),
        (1., 1., 1.)
    );
    assert!(!cfg.auto_calibrate && cfg.smoothing_ms == 0.);
    for i in 0..8 {
        let mut c = cfg.clone();
        c.accel.curve = CurveKind::from_i32(i);
        assert!(c.passes_through());
        for speed in [0., 12., 40., 55., 110., 180., 225., 710., 2048., 4000.] {
            assert!((eval_gain(&c.accel, speed) - 1.0).abs() < 0.00001);
        }
    }
}

#[test]
fn saved_profiles_still_use_their_configured_transforms() {
    let cfg = tuned();
    assert!(!cfg.passes_through());
    assert_eq!(cfg, MsGyroConfig::from_json(&cfg.to_json()));
    let old = MsGyroConfig::from_json(&json!({"sensitivity":5.0,"vertical_ratio":1.31}));
    assert_eq!(old.smoothing, SmoothingKind::OneEuro);
    assert!(old.auto_calibrate);
    assert_eq!(old.accel.fast_multiplier, 1.6);
    assert_eq!(old.accel.custom_points, curves::legacy_custom_points());
    assert!(!old.passes_through());
    let changes: &[fn(&mut MsGyroConfig)] = &[
        |c| c.sensitivity = 1.01,
        |c| c.vertical_ratio = 0.99,
        |c| c.invert_x = true,
        |c| c.invert_y = true,
        |c| c.space = SpaceKind::WorldTurn,
        |c| c.roll_contribution = 1.,
        |c| c.hold_angles[2] = 1.,
        |c| c.auto_calibrate = true,
        |c| c.smoothing_ms = 0.1,
        |c| c.smoothing = SmoothingKind::OneEuro,
        |c| c.noise_threshold = 0.1,
        |c| c.cutoff_dps = 0.1,
        |c| c.brake_strength = 0.1,
        |c| c.angle_snap = 1.,
        |c| c.stability_enabled = true,
        |c| c.accel.fast_multiplier = 1.01,
        |c| {
            c.accel.curve = CurveKind::Custom;
            c.accel.custom_points[2][1] = 2.;
        },
        |c| {
            c.accel.curve = CurveKind::Bezier;
            c.accel.bezier_points[3][1] = 0.9;
        },
    ];
    for (i, change) in changes.iter().enumerate() {
        let mut c = MsGyroConfig::default();
        change(&mut c);
        assert!(!c.passes_through(), "edit {i} must activate MS");
        assert!(!MsGyroConfig::from_json(&c.to_json()).passes_through());
    }
}

fn isolated_processor() -> Processor {
    let mut p = Processor::default();
    p.context_generation = u64::MAX; // never publish this synthetic tracker into the global UI
    p.set_tracker.reset("0");
    p.cached_rules.clear();
    p.cached_profile = VdfMsProfile::default();
    p.resolve_config();
    p
}

#[test]
fn neutral_ms_preserves_every_byte_even_at_signed_limits_and_with_prior_bias() {
    let mut p = isolated_processor();
    p.calibrator.bias_dps = [1.25, -2.6, 4.5];
    p.calibrator.locked = true;
    p.q_virt = Quat::from_rotation_x(1.0);
    let subs = [[-518, 31, 900, 4, -1024, 21]; 3];
    let mut f = [0; 64];
    for i in 0..4096_i32 {
        for (j, b) in f.iter_mut().enumerate() {
            *b = (i * 1337 + j as i32 * 73) as u8;
        }
        f[0] = 1;
        for (axis, value) in [i16::MIN, i16::MAX, -32767, 1, 0, -1].iter().enumerate() {
            let pos = 13 + ((axis + i as usize) % 6) * 2;
            f[pos..pos + 2].copy_from_slice(&value.to_le_bytes());
        }
        let dt = [None, Some(0.001), Some(0.004), Some(0.1)][i as usize % 4];
        assert_eq!(p.process_ms(&f, None, dt), f);
        assert_eq!(p.process_ms(&f, Some(&subs), dt), f);
    }
}

#[test]
fn switching_held_layers_keeps_button_edges_and_drops_old_orientation() {
    let mut p = isolated_processor();
    p.cached_profile.sets.insert(
        "7".into(),
        MsGyroConfig {
            sensitivity: 2.0,
            ..Default::default()
        },
    );
    p.cached_rules.push(SetSwitchRule {
        from_set_id: "0".into(),
        btn_bit: 1 << 4,
        edge: TriggerEdge::Press,
        action: SetAction::HoldLayer("7".into()),
    });
    let mut f = [0u8; 64];
    f[0] = 1;
    f[5] = 8;
    f[13..15].copy_from_slice(&1280i16.to_le_bytes());
    f[17..19].copy_from_slice(&(-1337i16).to_le_bytes());
    f[21..23].copy_from_slice(&(-3040i16).to_le_bytes());
    let mut first = None;
    for _ in 0..50 {
        assert_eq!(p.process_ms(&f, None, None), f);
        f[5] |= 0x20;
        let a = p.process_ms(&f, None, None);
        assert_eq!(p.set_tracker.active_set_id(), "7");
        assert_eq!(&a[13..15], &2560i16.to_le_bytes());
        assert_eq!(&a[17..19], &[0, 0]);
        assert_eq!(*first.get_or_insert(a), a);
        assert_ne!(p.process_ms(&f, None, None), a);
        // Reset while pressed and restore an active curve without dropping the held layer.
        let saved = p
            .cached_profile
            .sets
            .insert("7".into(), MsGyroConfig::default())
            .unwrap();
        p.resolve_config();
        assert_eq!(p.process_ms(&f, None, None), f);
        assert_eq!(p.set_tracker.active_set_id(), "7");
        p.cached_profile.sets.insert("7".into(), saved);
        p.resolve_config();
        assert_eq!(p.process_ms(&f, None, None), a);
        f[5] &= !0x20;
        assert_eq!(p.process_ms(&f, None, None), f);
        assert_eq!(p.set_tracker.active_set_id(), "0");
    }
}

#[test]
fn device_reconnect_cannot_keep_a_held_aim_layer_on_a_neutral_profile() {
    let mut p = isolated_processor();
    let original = config();
    p.cached_profile.sets.insert("7".into(), tuned());
    p.set_tracker.active_layers.push("7".into());
    p.set_tracker.prev_mask = 1 << 4;
    p.resolve_config();
    assert!(!p.passthrough);
    p.reset_device();
    p.sync_config();
    assert!(p.set_tracker.active_layers.is_empty());
    assert_eq!(p.set_tracker.prev_mask, 0);
    assert_eq!(p.cached_cfg, original);
    assert_eq!(p.passthrough, original.passes_through());
}

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "sisr-ms-reset-{}-{}",
            std::process::id(),
            crate::version()
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        // Only temporary files created by this test.
        for key in ["first", "other"] {
            let _ = fs::remove_file(profiles::sidecar_path_for(&self.0, key));
        }
        let _ = fs::remove_dir(profiles::profiles_dir(&self.0));
        let _ = fs::remove_file(self.0.join("Data/ms_gyro.json"));
        let _ = fs::remove_dir(self.0.join("Data"));
        let _ = fs::remove_dir(&self.0);
    }
}

fn state() -> ActiveMsState {
    let mut st = ActiveMsState::load_initial();
    st.editor_set_id = "0".into();
    st.global_default = tuned();
    st.profile = VdfMsProfile::from_default(tuned());
    st.profile.sets.insert(
        "2".into(),
        MsGyroConfig {
            sensitivity: 3.5,
            ..tuned()
        },
    );
    st.vdf_key = Some("first".into());
    st
}

#[test]
fn base_reset_preserves_global_preferences_other_files_and_independent_curves() {
    let root = Fixture::new();
    let mut st = state();
    let before = st.profile.clone();
    profiles::save_sidecar_at(&root.0, "other", &before).unwrap();
    write_global_default_json(&root.0, &st.global_default).unwrap();
    let shared = root.0.join("Data/ms_gyro.json");
    let prefs = fs::read(&shared).unwrap();
    st.reset_at(&st.reset_target(), &root.0).unwrap();
    let restored = profiles::load_sidecar_at(&root.0, "first").unwrap();
    assert_eq!(st.profile, restored);
    assert!(restored.resolve("0").passes_through());
    assert!(restored.resolve("1").passes_through());
    assert_eq!(restored.sets, before.sets);
    assert_eq!(st.global_default, tuned());
    assert_eq!(fs::read(&shared).unwrap(), prefs);
    assert_eq!(profiles::load_sidecar_at(&root.0, "other").unwrap(), before);
    st.vdf_key = None;
    st.reset_at(&st.reset_target(), &root.0).unwrap();
    let global: Value = serde_json::from_slice(&fs::read(shared).unwrap()).unwrap();
    assert_eq!(global["enabled"], enabled());
    assert_eq!(MsGyroConfig::from_json(&global), MsGyroConfig::default());
}

#[test]
fn restoring_an_inherited_or_separate_action_set_cannot_modify_siblings() {
    let root = Fixture::new();
    let mut st = state();
    let other = st.profile.resolve("2").clone();
    for (step, id) in ["1", "2", "1"].into_iter().enumerate() {
        st.editor_set_id = id.into();
        st.reset_at(&st.reset_target(), &root.0).unwrap();
        let stored = profiles::load_sidecar_at(&root.0, "first").unwrap();
        assert_eq!(st.profile, stored);
        assert_eq!(stored.resolve(id), &MsGyroConfig::default());
        assert!(stored.has_set_override(id));
        assert_eq!(stored.default, tuned());
        if step == 0 {
            assert_eq!(stored.resolve("2"), &other);
        } else {
            assert_eq!(stored.resolve("2"), &MsGyroConfig::default());
        }
        assert!(!root.0.join("Data/ms_gyro.json").exists());
    }
}

#[test]
fn stale_confirmations_and_failed_writes_do_not_change_the_live_profile() {
    let root = Fixture::new();
    let mut st = state();
    let old = st.profile.clone();
    let target = st.reset_target();
    st.vdf_key = Some("other".into());
    assert!(st.reset_at(&target, &root.0).is_err());
    st.vdf_key = target.key.clone();
    st.editor_set_id = "2".into();
    assert!(st.reset_at(&target, &root.0).is_err());
    st.editor_set_id = "0".into();
    let mut outdated = target.clone();
    outdated.generation = outdated.generation.wrapping_add(1);
    assert!(st.reset_at(&outdated, &root.0).is_err());
    assert!(fs::read_dir(&root.0).unwrap().next().is_none());
    fs::write(root.0.join("Data"), b"blocked").unwrap();
    assert!(st.reset_at(&target, &root.0).is_err());
    assert_eq!(st.profile, old);
    assert_eq!(st.global_default, tuned());
    assert_eq!(fs::read(root.0.join("Data")).unwrap(), b"blocked");
    fs::remove_file(root.0.join("Data")).unwrap();
}

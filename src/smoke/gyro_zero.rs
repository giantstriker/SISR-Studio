//! Offline pointer and report replay in the isolated curve QA fixture.
use super::*;
use crate::motion_ms::{self, CalibUiPhase, Processor};

pub(super) fn check(
    w: &Studio,
    act: &impl Fn(&str),
    tap: &impl Fn(&str),
    shot: &impl Fn(&str) -> Result<(), Box<dyn std::error::Error>>,
) -> Result<(), Box<dyn std::error::Error>> {
    assert!(!w.get_running() && !motion_ms::enabled());
    act("quickgyro");
    shot("zero-quick.png")?;
    tap("msbtn:open_calib");
    assert!(w.get_modal() && w.get_block_sync());
    shot("zero-wait.png")?;
    act("nav:3");
    assert_eq!(w.get_page(), 0);
    let mut p = Processor::default();
    let mut f = [0x45; 64];
    f[0] = 1;
    let write = |f: &mut [u8; 64], gyro: [i16; 3]| {
        for (chunk, val) in f[13..25]
            .chunks_exact_mut(2)
            .zip(gyro.into_iter().chain([0, 4037, 0]))
        {
            chunk.copy_from_slice(&val.to_le_bytes());
        }
    };
    let sample = |p: &mut Processor, f: &[u8; 64]| p.process(f, None, Some(0.001), true);
    write(&mut f, [-6, 9, 6]);
    for _ in 0..1000 {
        assert_eq!(sample(&mut p, &f), f);
    }
    write(&mut f, [100, 9, 6]);
    assert_eq!(sample(&mut p, &f), f);
    assert!(motion_ms::calib_snapshot().shake_resets > 0);
    for i in 0..2999 {
        write(&mut f, [-7 + i % 3, 9, 6]);
        assert_eq!(sample(&mut p, &f), f);
        if i == 1499 {
            shot("zero-shake.png")?;
        }
    }
    assert!(!motion_ms::output_bias_active());
    write(&mut f, [-6, 9, 6]);
    for _ in 0..3 {
        sample(&mut p, &f);
    }
    assert!(motion_ms::output_bias_active());
    assert_eq!(motion_ms::calib_snapshot().phase, CalibUiPhase::Completed);
    shot("zero-done.png")?;
    tap("msbtn:close_calib");
    assert!(!w.get_modal() && !w.get_block_sync());
    let mut rest = f;
    write(&mut rest, [0; 3]);
    assert_eq!(sample(&mut p, &f), rest);
    shot("zero-ready.png")?;
    act("nav:6");
    assert_eq!(w.get_page(), 6);
    w.window().set_size(slint::LogicalSize::new(1120., 720.));
    shot("zero-scope.png")?;
    tap("msbtn:open_calib");
    assert_eq!(motion_ms::calib_snapshot().phase, CalibUiPhase::Completed);
    tap("msbtn:start_calib");
    assert_eq!(motion_ms::calib_snapshot().phase, CalibUiPhase::Running);
    act("escape");
    assert_eq!(
        sample(&mut p, &f),
        rest,
        "cancel must retain the prior zero"
    );
    assert!(!w.get_modal() && motion_ms::output_bias_active());
    tap("msbtn:open_calib");
    tap("msbtn:clear_calib");
    assert_eq!(sample(&mut p, &f), f);
    assert!(!motion_ms::output_bias_active());
    shot("zero-cleared.png")?;
    tap("msbtn:close_calib");
    if std::env::var_os("SISR_QA_IDLE_TOGGLE").is_some() {
        // Only reached in the isolated SISR_QA_MS_RESET copy checked by
        // the caller. Do not start the motion monitor or a device reader.
        let before = crate::desktop::prefs();
        motion_ms::init_idle_calibration(&before);
        let was = motion_ms::idle_enabled();
        assert_eq!(
            was,
            before["IdleGyroCalibration"].as_bool().unwrap_or(false)
        );
        tap("idle_gyro");
        assert_eq!(w.get_page(), 6);
        assert_ne!(motion_ms::idle_enabled(), was);
        let mut expected = before;
        expected["IdleGyroCalibration"] = (!was).into();
        assert_eq!(crate::desktop::prefs(), expected);
        shot("zero-toggle.png")?;
    }
    act("nav:0");
    w.window().set_size(slint::LogicalSize::new(1400., 880.));
    assert_eq!(sample(&mut p, &f), f);
    p.reset_device();
    Ok(())
}

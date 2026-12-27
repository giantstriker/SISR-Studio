//! Presentation-only fixtures in --smoke. No callbacks, Steam writes, or
//! hardware actions are dispatched during the simulated connection.
use super::*;

pub(super) fn capture(
    w: &Studio,
    id: u8,
    hardware: i32,
    shot: impl FnOnce() -> Result<(), Box<dyn std::error::Error>>,
) -> Result<(), Box<dyn std::error::Error>> {
    assert!(!w.get_running() && !w.get_stopping());
    let saved = (
        w.get_game_mode(),
        w.get_mode(),
        w.get_status(),
        w.get_physical_model(),
        w.get_physical_count(),
        w.get_virtual_model(),
        w.get_virtual_readback(),
        w.get_output_active(),
        w.get_output_stage(),
    );
    let steam = id == 7;
    let gamepad = (1..=6).contains(&id);
    w.set_game_mode(steam);
    w.set_running(!steam);
    w.set_mode(if gamepad {
        signal_row::virtual_mode(id.into(), 0)
    } else {
        0
    });
    w.set_physical_model(["Xbox 360", "DualShock 4", "Switch Pro"][hardware as usize].into());
    w.set_physical_count(1);
    w.set_output_active(gamepad);
    w.set_output_stage(if gamepad {
        4
    } else if steam {
        0
    } else {
        3
    });
    w.set_virtual_model(if gamepad { id.into() } else { 0 });
    w.set_virtual_readback(false);
    w.set_status("离线回放 · 输出显示测试".into());
    let result = desktop::with_replay_model(id, || {
        if gamepad {
            assert_eq!(crate::ps::wanted(w.get_mode()) + 1, i32::from(id));
            signal_row::Monitor::replay(w, id, hardware);
        } else {
            signal_row::Monitor::replay_without_usb_pad(w, steam);
        }
        assert!(slint::Model::row_count(&w.get_signals()) > 0);
        assert!(slint::Model::row_count(&w.get_physical_signals()) > 0);
        shot()
    });
    signal_row::Monitor::end_replay(w);
    w.set_running(false);
    w.set_game_mode(saved.0);
    w.set_mode(saved.1);
    w.set_status(saved.2);
    w.set_physical_model(saved.3);
    w.set_physical_count(saved.4);
    w.set_virtual_model(saved.5);
    w.set_virtual_readback(saved.6);
    w.set_output_active(saved.7);
    w.set_output_stage(saved.8);
    result
}

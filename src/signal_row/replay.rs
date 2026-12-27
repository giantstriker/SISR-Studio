//! Offline UI replay for --smoke. Real inputs never enter this module.
use super::*;

impl Monitor {
    pub fn replay(w: &Studio, model: u8, physical_mode: i32) {
        let width = width(w);
        let now = Instant::now();
        let mut monitor = Monitor::default();
        let mut keys = [false; 18];
        keys[2] = true;
        if model == 2 && physical_mode == 1 {
            keys[..4].fill(true);
        }
        keys[9] = true;
        monitor
            .physical
            .update_physical(physical_mode, keys, [0., 0., 0.7, -0.7], width);
        monitor.physical.present(w, true);

        let extra = match model {
            // Include all four faces in the packaged font coverage check.
            2 => (1 << 17) | 0b1110,
            3 => 1 << 18,
            4 => 1 << 23,
            5 => 1 << 19,
            _ => 0,
        };
        let frames = Reports::replay(
            model,
            91,
            &[
                (1 << 9, [0; 4]),
                (0, [0; 4]),
                (1 | extra, [0, -20000, 0, 0]),
            ],
        )
        .unwrap();
        let route = Route {
            model: i32::from(model),
            game: false,
            local: false,
        };
        let obs = monitor.apply_pad(route, Some(&frames), None, width, now);
        assert_eq!(obs, (Evidence::Submitted, route.model));
        assert!(
            monitor
                .output
                .items
                .iter()
                .any(|i| i.key == 209 && !i.chip.held)
        );
        assert!(
            monitor
                .output
                .items
                .iter()
                .any(|i| i.key == 200 && i.chip.held)
        );
        assert!(
            monitor
                .output
                .items
                .iter()
                .any(|i| i.key == 280 && i.chip.held)
        );
        if !w.get_input_name().is_empty() {
            for vk in [0xa2, 0xa0, 0x20] {
                monitor
                    .output
                    .apply_kbm_event(KbmEvent::Key { vk, down: true }, now);
            }
            monitor.output.apply_kbm_event(
                KbmEvent::Key {
                    vk: 0x20,
                    down: false,
                },
                now,
            );
        }
        monitor
            .output
            .apply_kbm_event(KbmEvent::Key { vk: 87, down: true }, now);
        monitor.output.apply_kbm_event(
            KbmEvent::MouseBtn {
                button: MouseButton::Left,
                down: true,
            },
            now,
        );
        monitor
            .output
            .apply_kbm_event(KbmEvent::Wheel(WheelDir::Up), now);
        monitor.output.apply_mouse_delta(1, 0, now);
        monitor.origins[0] = Some(now);
        monitor.publish(w, obs, 7, true, now);
        let chips = w.get_signals();
        assert!(chips.iter().any(|c| c.held && c.keyboard));
        assert!(chips.iter().any(|c| c.held && c.mouse));
        let brand = virtual_brand_prefix(virtual_mode(route.model, -1));
        assert!(chips.iter().any(|c| c.held
            && !c.keyboard
            && !c.mouse
            && !c.preview
            && c.label.starts_with(brand)));
        assert!(
            chips
                .iter()
                .all(|c| c.offset >= START && c.offset + c.size <= width - 200)
        );
    }

    pub(crate) fn replay_without_usb_pad(w: &Studio, steam: bool) {
        let now = Instant::now();
        let width = width(w);
        let mut m = Self::default();
        let mut keys = [false; 18];
        keys[0] = true;
        m.physical.update_physical(0, keys, [0.; 4], width);
        m.physical.present(w, true);
        let route = Route {
            model: 1,
            game: steam,
            local: false,
        };
        let mut taps = Readback {
            id: 41,
            model: 1,
            keys: [false; 18],
            xy: [0.; 4],
            extra: 0,
            pulses: Default::default(),
        };
        taps.pulses.keys = 1 << 9;
        let observed = m.apply_pad(route, None, steam.then_some(taps), width, now);
        assert_eq!(
            observed.0,
            if steam {
                Evidence::Steam
            } else {
                Evidence::Idle
            }
        );
        if !steam {
            m.origins[0] = Some(now);
            m.output.apply_kbm_event(
                KbmEvent::Key {
                    vk: 0x20,
                    down: true,
                },
                now,
            );
            m.output.apply_kbm_event(
                KbmEvent::MouseBtn {
                    button: MouseButton::Right,
                    down: true,
                },
                now,
            );
            m.output.apply_mouse_delta(-1, 1, now);
        }
        m.publish(w, observed, 7, true, now);
        let chips = w.get_signals();
        if steam {
            assert_eq!(chips.row_count(), 1);
            assert!(chips.iter().all(|c| !c.held && !c.mouse && !c.keyboard));
        } else {
            assert!(chips.iter().all(|c| c.mouse || c.keyboard));
            assert!(chips.iter().any(|c| c.mouse) && chips.iter().any(|c| c.keyboard));
        }
    }

    pub fn end_replay(w: &Studio) {
        w.set_physical_signals(ModelRc::default());
        w.set_signals(ModelRc::default());
        w.set_signal_source("".into());
        w.set_signal_kbm("".into());
        w.set_signal_more(Default::default());
        w.set_physical_more(Default::default());
        w.set_output_seen(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame(model: i32) -> Readback {
        let mut keys = [false; 18];
        keys[0] = true;
        Readback {
            id: 1,
            model,
            pulses: Default::default(),
            extra: 0,
            keys,
            xy: [0.; 4],
        }
    }
    fn route(model: i32) -> Route {
        Route {
            model,
            game: false,
            local: false,
        }
    }

    #[test]
    fn all_six_reports_survive_absent_sdl_and_cross_brand_hot_switches() {
        let mut m = Monitor::default();
        let now = Instant::now();
        for id in 1..=120 {
            let model = [1, 2, 3, 4, 6, 5][(id as usize - 1) % 6];
            let r = route(model);
            let reports = Reports::replay(
                model as u8,
                id,
                &[(1 << 4, [0; 4]), (0, [0; 4]), (1, [0; 4])],
            )
            .unwrap();
            let mismatched = Some(frame(if model == 1 { 2 } else { 1 }));
            let label = match model {
                1 => "Xbox A",
                3 | 6 => "NS B",
                _ => "PS ×",
            };
            assert_eq!(
                m.apply_pad(r, Some(&reports), mismatched, 1120, now),
                (Evidence::Submitted, model)
            );
            assert_eq!(m.output.items.len(), 2);
            assert!(!m.output.items[0].chip.held);
            assert_eq!(m.output.items[1].chip.label, label);
            assert!(m.output.items[1].chip.held);
            assert_eq!(
                m.apply_pad(r, Some(&reports), Some(frame(model)), 1120, now),
                (Evidence::Submitted, model)
            );
            assert_eq!(m.output.items.len(), 2);
            assert_eq!(
                m.apply_pad(r, Some(&reports), None, 1120, now),
                (Evidence::Submitted, model)
            );
            assert_eq!(m.output.items.len(), 2);
        }
    }

    #[test]
    fn narrow_rows_expose_hidden_holds_and_releases_without_evicting_held_controls() {
        let mut h = History::default();
        let now = Instant::now();
        h.expire(1120 - 435, now);
        for vk in (0x41..=0x5a).chain(0x30..=0x39) {
            h.apply_kbm_event(KbmEvent::Key { vk, down: true }, now);
        }
        h.apply_kbm_event(
            KbmEvent::Key {
                vk: 0x39,
                down: false,
            },
            now,
        );
        let shown = h.render().row_count();
        let more = h.more(shown);
        assert_eq!(more.hidden_count + shown as i32, 36);
        assert!(more.held.contains("键盘 A") && more.held.contains("键盘 8"));
        assert!(more.recent.contains("键盘 9"));
        h.apply_kbm_event(KbmEvent::Wheel(WheelDir::Up), now);
        let shown = h.render().row_count();
        assert!(h.more(shown).recent.contains("滚轮↑"));
        assert!(h.items.iter().any(|i| i.chip.mouse && !i.chip.held));
        for vk in (0x41..=0x5a).chain(0x30..=0x38).rev() {
            h.apply_kbm_event(
                KbmEvent::Key { vk, down: false },
                now + Duration::from_millis(100 - u64::from(vk)),
            );
        }
        assert_eq!(h.items.len(), HISTORY_LIMIT);
        assert!(h.items.iter().all(|i| !i.chip.held));
        assert!(h.more(0).recent.contains("键盘 0"));
        h.clear_kbm();
        assert_eq!(h.more(0).hidden_count, 0);
    }

    #[test]
    fn xbox_native_share_taps_and_paddle_numbers_match_sdl_positions() {
        let mut h = History::default();
        let now = Instant::now();
        for mask in [1 << 12, 0] {
            h.update_physical(0, native_keys(0, [false; 18], mask), [0.; 4], 1120);
        }
        assert_eq!(h.items.len(), 1);
        assert_eq!(h.items[0].chip.label, "分享");
        assert!(!h.items[0].chip.held);
        assert!(!native_keys(1, [false; 18], 1 << 12)[17]);
        for (bit, identity) in [(6, 1), (8, 2), (5, 3), (7, 4)] {
            h.update_extensions(1 << bit, 0, true, now);
            assert_eq!(
                h.items.last().unwrap().chip.label.as_str(),
                format!("背键 P{identity}")
            );
        }
    }

    #[test]
    fn steam_taps_show_once_without_latching_or_simulating_a_held_button() {
        let r = Route {
            game: true,
            ..route(1)
        };
        let now = Instant::now();
        let mut m = Monitor::default();
        let mut back = frame(1);
        back.keys.fill(false);
        back.pulses.keys = 1;
        m.apply_pad(r, None, Some(back), 1120, now);
        back.pulses.keys = 0;
        m.apply_pad(r, None, Some(back), 1120, now);
        assert_eq!(m.output.items.len(), 1);
        assert_eq!(m.output.items[0].chip.label, "Xbox A");
        assert!(!m.output.items[0].chip.held);
    }

    #[test]
    fn reconnect_with_same_relay_resets_once_and_preserves_first_capture() {
        let mut m = Monitor::default();
        let layout = || Layout {
            game: false,
            mode: 0,
            file: "test.vdf".into(),
            local: false,
        };
        let now = Instant::now();
        m.reset_context(layout(), "old".into(), 1);
        m.physical.update_extensions(1 << 5, 1, true, now);
        assert_eq!(m.physical.items[0].chip.label, "背键 L4");
        m.reset_context(layout(), "old".into(), 2);
        assert!(m.physical.items.is_empty());
        m.physical.update_extensions(1 << 11 | 1 << 5, 2, true, now);
        m.physical.update_extensions(0, 2, true, now);
        m.reset_context(layout(), "Switch 2 Pro".into(), 2);
        assert_eq!(m.physical.items.len(), 2);
        assert_eq!(m.physical.items[0].chip.label, "GL");
        assert_eq!(m.physical.items[1].chip.label, "截图");
        assert!(!m.physical.items[1].chip.held);
        m.reset_context(layout(), "standby".into(), 0);
        assert!(m.physical.items.is_empty());
    }

    #[test]
    fn only_a_held_basic_control_can_be_confirmed_by_snapshot() {
        let mut m = Monitor::default();
        let now = Instant::now();
        for model in 1..=6 {
            let mut idle = frame(model);
            idle.keys.fill(false);
            let r = route(model);
            let submit = |id, keys: &[u32]| {
                Reports::replay(
                    model as u8,
                    id,
                    &keys.iter().map(|k| (*k, [0; 4])).collect::<Vec<_>>(),
                )
                .unwrap()
            };
            for (idx, (keys, back, want)) in [
                (&[1u32][..], frame(model), Evidence::Matched),
                (&[1, 0][..], idle, Evidence::Submitted),
                (&[1 << 18][..], idle, Evidence::Submitted),
                (&[1 | 1 << 18][..], frame(model), Evidence::Submitted),
                (&[0][..], idle, Evidence::Submitted),
            ]
            .into_iter()
            .enumerate()
            {
                if matches!(idx, 2 | 3) && !matches!(model, 3 | 5) {
                    continue;
                }
                let batch = submit(10 * model as u32 + idx as u32, keys);
                assert_eq!(m.apply_pad(r, Some(&batch), Some(back), 1120, now).0, want);
            }
        }
    }

    #[test]
    fn no_cross_label_or_invented_output_on_disconnect_and_rebind() {
        let mut m = Monitor::default();
        let t = Instant::now();
        let ps = Reports::replay(2, 13, &[(1, [0; 4])]).unwrap();
        assert_eq!(
            m.apply_pad(route(1), Some(&ps), Some(frame(2)), 1120, t),
            (Evidence::Idle, 0)
        );
        assert!(m.output.items.is_empty());
        assert_eq!(
            m.apply_pad(route(1), Some(&ps), Some(frame(1)), 1120, t),
            (Evidence::Device, 1)
        );
        assert_eq!(m.output.items[0].chip.label, "Xbox A");
        m.output
            .apply_kbm_event(KbmEvent::Key { vk: 32, down: true }, t);
        assert_eq!(
            m.apply_pad(route(1), None, None, 1120, t),
            (Evidence::Idle, 0)
        );
        assert_eq!(m.output.items.len(), 1);
        assert!(m.output.items[0].chip.keyboard);
        let mut idle = [0u8; 24];
        idle[0] = 1;
        idle[1] = 1;
        idle[4] = 2;
        idle[8] = 1;
        let waiting = Reports::from_pipe([&idle].into_iter()).unwrap();
        assert_eq!(
            m.apply_pad(route(1), Some(&waiting), None, 1120, t),
            (Evidence::Waiting, 1)
        );
        assert_eq!(m.output.items.len(), 1);
        m.output.clear_kbm();
        assert!(m.output.items.is_empty());
        let native = Route {
            game: true,
            ..route(2)
        };
        assert_eq!(
            m.apply_pad(native, Some(&ps), None, 1120, t),
            (Evidence::Idle, 0)
        );
        assert_eq!(
            m.apply_pad(native, None, Some(frame(3)), 1120, t),
            (Evidence::Steam, 3)
        );
        assert_eq!(m.output.items[0].chip.label, "NS B");
        let local = Route {
            local: true,
            ..route(2)
        };
        assert_eq!(
            m.apply_pad(local, Some(&ps), None, 1120, t),
            (Evidence::Local, 2)
        );
        assert_eq!(m.output.items[0].chip.label, "PS ×");
    }

    #[test]
    fn keyboard_mouse_surface_is_not_gated_on_gamepad_stage() {
        for (visible, live, source, standby, want) in [
            (true, true, true, false, true),
            (true, true, true, true, false),
            (true, true, false, false, false),
            (false, true, true, false, false),
            (true, false, true, false, false),
        ] {
            assert_eq!(output_enabled(visible, live, source, standby), want);
        }
        let now = Instant::now();
        let mut m = Monitor::default();
        for vk in [13, 0x10d, 0x5b, 0x5c] {
            m.output
                .apply_kbm_event(KbmEvent::Key { vk, down: true }, now);
        }
        m.output.apply_kbm_event(
            KbmEvent::Key {
                vk: 13,
                down: false,
            },
            now,
        );
        m.output.update_motion(0, 0, true, now);
        let _ = m.apply_pad(route(1), None, None, 1400, now);
        assert_eq!(
            m.output
                .items
                .iter()
                .filter(|v| v.chip.held)
                .map(|i| i.chip.label.as_str())
                .collect::<Vec<_>>(),
            ["小键盘回车", "左 Win", "右 Win", "鼠标移动"]
        );
        m.output.clear_kbm();
        assert!(!m.output.is_vk_held(0x10d));
        assert!(m.output.items.is_empty());
    }
}

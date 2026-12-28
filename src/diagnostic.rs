//! Opt-in Steam integration smoke test. Never sends synthetic input or writes to a layout.
use crate::{engine, root, ui::Studio};
use slint::{ComponentHandle, Model};
use std::{fs::OpenOptions, io::Write, time::Duration};
pub fn cycle(w: &Studio) -> Result<slint::Timer, std::io::Error> {
    let mut log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(root().join("cycle.log"))?;
    writeln!(log, "Begin test pid={}", std::process::id())?;
    let weak = w.as_weak();
    let timer = slint::Timer::default();
    let mut tick = 0;
    let mut step = 0;
    let mut next = 10;
    let mut ending = false;
    let mut sample = None::<std::thread::JoinHandle<String>>;
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_secs(1),
        move || {
            let Some(w) = weak.upgrade() else { return };
            tick += 1;
            if w.get_dirty() || w.get_timeline() {
                return;
            }
            if tick == 2 {
                w.window().set_minimized(true);
            }
            let info = if sample.as_ref().is_some_and(|t| t.is_finished()) {
                sample.take().unwrap().join().unwrap_or_default()
            } else {
                "pending".into()
            };
            if sample.is_none() && w.get_running() {
                sample = Some(std::thread::spawn(engine::summary));
            }
            let _ = writeln!(
                log,
                "{tick} not_minimized={} mode={} running={} buttons={} {} {} {}",
                !w.window().is_minimized(),
                w.get_mode(),
                w.get_running(),
                w.get_pressed().iter().filter(|p| *p).count(),
                w.get_device(),
                info,
                w.get_status()
            );
            if !w.get_running() && tick > 2 {
                let _ = writeln!(log, "End test");
                let _ = w.hide();
                return;
            }
            if tick >= next && !ending {
                if let Some(&mode) = [2, 1, 0, 2, 0, 1].get(step) {
                    w.invoke_change_mode(mode);
                    step += 1;
                    next += 11;
                } else {
                    w.invoke_toggle();
                    ending = true;
                }
            }
            if tick > 95 {
                let _ = w.hide();
            }
        },
    );
    Ok(timer)
}

// Logical coordinates are relative to the radius, with screen +Y pointing down.
fn dial(w: &Studio, i: usize) -> crate::ui::Tile {
    let center = if i >= crate::stick::FIRST {
        7 + (i - crate::stick::FIRST) / 4
    } else {
        i
    };
    w.get_tiles()
        .iter()
        .find(|t| t.kind == 9 && t.pad == center as i32)
        .expect("missing stick dial")
}
fn point(t: &crate::ui::Tile, x: f32, y: f32) -> slint::LogicalPosition {
    slint::LogicalPosition::new(
        t.x as f32 + t.w as f32 * (1. + x) / 2.,
        t.y as f32 + t.h as f32 * (1. + y) / 2.,
    )
}
fn pointer(w: &Studio, at: slint::LogicalPosition, to: slint::LogicalPosition) {
    use slint::platform::{PointerEventButton, WindowEvent};
    let button = PointerEventButton::Left;
    w.window()
        .dispatch_event(WindowEvent::PointerMoved { position: at });
    w.window().dispatch_event(WindowEvent::PointerPressed {
        position: at,
        button,
    });
    if at != to {
        w.window()
            .dispatch_event(WindowEvent::PointerMoved { position: to });
    }
    w.window().dispatch_event(WindowEvent::PointerReleased {
        position: to,
        button,
    });
}
pub fn click_stick(w: &Studio, i: usize, along: f32, across: f32) {
    let t = dial(w, i);
    let (x, y) = if i < crate::stick::FIRST {
        (across, 0.)
    } else {
        [
            (across, -along),
            (across, along),
            (-along, across),
            (along, across),
        ][(i - crate::stick::FIRST) % 4]
    };
    let p = point(&t, x, y);
    pointer(w, p, p);
    assert_eq!(
        w.get_input_name().as_str(),
        crate::pads::NAMES[i],
        "mode={} bit={i} hit={p:?}",
        w.get_mode()
    );
}

// Examine only the painted interiors of the four arcs and center. A lit
// neighboring sector cannot satisfy these checks. The central label goes
// away during travel, leaving the movable cyan cap and an independent L3/R3.
fn verify_dial(
    w: &Studio,
    snap: &slint::SharedPixelBuffer<slint::Rgba8Pixel>,
    side: usize,
    pressed: &crate::stick::State,
    expected: [f32; 4],
) -> f32 {
    let t = dial(w, 7 + side);
    let scale = w.window().scale_factor();
    let cx = (t.x as f32 + t.w as f32 / 2.) * scale;
    let cy = (t.y as f32 + t.h as f32 / 2.) * scale;
    let r = t.w as f32 * scale / 2.;
    let pixels = snap.as_bytes();
    let mut center = (0f32, 0f32, 0usize);
    let mut blue = [0usize; 5];
    let mut gap_blue = 0;
    for y in (cy - r).floor() as usize..(cy + r).ceil() as usize {
        for x in (cx - r).floor() as usize..(cx + r).ceil() as usize {
            let px = x as f32 + 0.5 - cx;
            let py = y as f32 + 0.5 - cy;
            let d = px.hypot(py) / r;
            let start = (y * snap.width() as usize + x) * 4;
            let rgb = &pixels[start..start + 3];
            if d < 0.55 && rgb == [121, 255, 242] {
                center.0 += px;
                center.1 += py;
                center.2 += 1
            }
            if rgb != [18, 167, 251] {
                continue;
            }
            if d < 0.46 {
                blue[0] += 1;
            }
            if (0.67..0.89).contains(&d) {
                let diff = (px.abs() - py.abs()).abs() / r;
                if diff < 0.02 {
                    gap_blue += 1
                }
                if diff > 0.18 {
                    let part = if py.abs() > px.abs() {
                        if py < 0. { 1 } else { 2 }
                    } else if px < 0. {
                        3
                    } else {
                        4
                    };
                    blue[part] += 1;
                }
            }
        }
    }
    for (part, n) in blue.into_iter().enumerate() {
        let index = if part == 0 {
            7 + side
        } else {
            crate::stick::FIRST + 4 * side + part - 1
        };
        assert_eq!(
            n > 0,
            pressed[index],
            "mode={} side={side} zone={part} filled pixels={n}",
            w.get_mode()
        );
    }
    assert_eq!(gap_blue, 0, "seams must stay dark");
    let (dx, dy) = (expected[side * 2], expected[side * 2 + 1]);
    if dx == 0. && dy == 0. {
        assert_eq!(center.2, 0, "cap should return to L3/R3 label");
        return 0.;
    }
    assert!(center.2 > 0, "missing analog marker");
    let x = center.0 / center.2 as f32;
    let y = center.1 / center.2 as f32;
    assert!(
        (x - dx * r * 0.312).abs() < 2. && (y - dy * r * 0.312).abs() < 2.,
        "cap displacement x={x}, y={y}, dx={dx}, dy={dy}, r={r}"
    );
    x.hypot(y)
}
fn capture(
    snap: &slint::SharedPixelBuffer<slint::Rgba8Pixel>,
    file: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut enc = png::Encoder::new(
        std::fs::File::create(root().join(file))?,
        snap.width(),
        snap.height(),
    );
    enc.set_color(png::ColorType::Rgba);
    enc.write_header()?.write_image_data(snap.as_bytes())?;
    Ok(())
}

pub fn verify_sticks(
    w: &Studio,
    redraw: impl Fn(),
    log: &mut String,
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::{pads, stick};
    let act = |id: &str| w.invoke_operate(id.into(), 0);
    let previous_game = w.get_game_mode();
    let skin = w.get_mode();
    let was_dirty = w.get_dirty();
    let previous_pressed = w.get_pressed();
    let axes = [
        w.get_left_x(),
        w.get_left_y(),
        w.get_right_x(),
        w.get_right_y(),
    ];
    let previous_gyro = w.get_gyro_available();
    for mode in 0..3 {
        w.set_mode(mode);
        for game in [false, true] {
            w.set_game_mode(game);
            pads::display_axes(w, [0; 4]);
            w.set_pressed(slint::ModelRc::from([false; stick::COUNT].as_slice()));
            for open in [false, true] {
                for i in (stick::FIRST..stick::COUNT).chain([7, 8]) {
                    for across in [0., -0.40, 0.40] {
                        if open {
                            w.invoke_hot("下方键".into())
                        } else {
                            act("closequick")
                        }
                        redraw();
                        click_stick(w, i, if across == 0. { 0.78 } else { 0.65 }, across);
                        assert_eq!(w.get_dirty(), was_dirty);
                    }
                }
                for i in [7, 8] {
                    if open {
                        w.invoke_hot("下方键".into())
                    } else {
                        act("closequick")
                    }
                    redraw();
                    let t = dial(w, i);
                    let input = w.get_input_name();
                    for (x, y) in [
                        (-0.9, 0.9),
                        (0.9, -0.9),
                        (0.55, 0.55),
                        (-0.55, -0.55),
                        (0.55, -0.55),
                        (-0.55, 0.55),
                    ] {
                        let p = point(&t, x, y);
                        pointer(w, p, p);
                        assert_eq!(w.get_input_name(), input, "dead area at {x},{y}");
                    }
                    pointer(w, point(&t, 0., -0.8), point(&t, 0., 0.));
                    assert_eq!(
                        w.get_input_name(),
                        input,
                        "crossing the center must cancel a click"
                    );
                }
            }
            act("closequick");
            redraw();
            w.window()
                .dispatch_event(slint::platform::WindowEvent::PointerMoved {
                    position: slint::LogicalPosition::new(204., 114.),
                });
            for raw in [
                [-26000, -27000, 26000, 27000],
                [26000, 27000, -26000, -27000],
                [0; 4],
            ] {
                let mut pressed = [false; stick::COUNT];
                stick::preview(raw, &[false; stick::COUNT], &mut pressed);
                w.set_pressed(slint::ModelRc::from(pressed.as_slice()));
                let snap = w.window().take_snapshot()?;
                for side in 0..2 {
                    verify_dial(w, &snap, side, &pressed, [0.; 4]);
                }
                if mode == 1 && !game && raw[0] < 0 && w.get_frame_w() == 1400 && !was_dirty {
                    capture(&snap, "stick-test.png")?;
                }
            }
            log.push_str(&format!("{}x{} scale={} skin={} game={} draft={} clicks=60 rejected=28 highlight_samples=30 PASS\n",
                w.get_frame_w(),w.get_frame_h(),w.window().scale_factor(),mode,game,was_dirty));
            let mut first_radius = [0.; 2];
            for (frame, raw) in [
                [9200, -4600, -9100, 7600],
                [27600, -13800, -27300, 22800],
                [-15100, -30200, 22400, 8100],
                [1400, -1200, -800, 900],
                [0; 4],
            ]
            .into_iter()
            .enumerate()
            {
                let mut pressed = [false; stick::COUNT];
                stick::preview(raw, &[false; stick::COUNT], &mut pressed);
                pressed[7] = frame == 1;
                pressed[8] = frame == 1;
                w.set_pressed(slint::ModelRc::from(pressed.as_slice()));
                pads::display_axes(w, raw);
                let snap = w.window().take_snapshot()?;
                for side in 0..2 {
                    let d = verify_dial(w, &snap, side, &pressed, stick::positions(raw));
                    if frame == 0 {
                        first_radius[side] = d;
                    }
                    if frame == 1 {
                        assert!(d > first_radius[side] + 2., "fixed stick cap radius")
                    }
                }
                if frame == 2 && mode == 1 && !game && w.get_frame_w() == 1400 && !was_dirty {
                    capture(&snap, "stick-analog.png")?;
                }
            }
            log.push_str("analog_samples=10 angles + travel + L3/R3 + recenter PASS\n");
        }
    }
    // Simulate availability independently of the gyro mapping and check
    // the actual face color. MS keeps the editor accessible even on an
    // Xbox skin without a sensor. Only actual sensor availability lights it.
    for mode in [0, 1, 2] {
        w.set_mode(mode);
        for available in [false, true, false] {
            w.set_gyro_available(available);
            redraw();
            let icon = w.get_tiles().iter().find(|t| t.action == "quickgyro");
            if mode == 0 && !available && !crate::motion_ms::enabled() {
                assert!(icon.is_none());
                continue;
            }
            let t = icon.expect("gyro control");
            let snap = w.window().take_snapshot()?;
            let px = |v: i32| (v as f32 * w.window().scale_factor()).round() as usize;
            let mut lit = 0;
            for y in px(t.y)..px(t.y + t.h) {
                for x in px(t.x)..px(t.x + t.w) {
                    let offset = (y * snap.width() as usize + x) * 4;
                    if snap.as_bytes()[offset..offset + 3] == [0, 127, 191] {
                        lit += 1
                    }
                }
            }
            assert_eq!(
                lit > 10,
                available,
                "gyro skin={mode} available={available} lit={lit}"
            );
            if mode == 1 && available && w.get_frame_w() == 1400 && !was_dirty {
                capture(&snap, "stick-ready.png")?;
            }
        }
    }
    log.push_str("gyro unavailable -> available -> disconnected: 3 skins PASS\n");
    w.set_gyro_available(previous_gyro);
    w.set_game_mode(previous_game);
    w.set_mode(skin);
    w.set_pressed(previous_pressed);
    w.set_left_x(axes[0]);
    w.set_left_y(axes[1]);
    w.set_right_x(axes[2]);
    w.set_right_y(axes[3]);
    w.invoke_hot("下方键".into());
    redraw();
    Ok(())
}

pub fn verify_pointer_cancel(w: &Studio) {
    use slint::platform::{PointerEventButton, WindowEvent};
    for button in [PointerEventButton::Left, PointerEventButton::Right] {
        let before = w.get_input_name();
        let position = point(&dial(w, 7), 0., 0.);
        w.window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        w.window()
            .dispatch_event(WindowEvent::PointerPressed { position, button });
        assert_ne!(w.get_pointer_owner(), 0);
        crate::desktop::cancel_pointer(w);
        assert_eq!(w.get_pointer_owner(), 0);
        assert_eq!(w.get_input_name(), before);
        click_stick(w, 8, 0., 0.);
        click_stick(w, 7, 0., 0.);
    }
}

// Opt in to installed Steam fixtures on a developer machine. Never write them.
#[test]
fn steam_template_behavior_roundtrip() {
    use crate::{advanced, profile::Profile, vdf::read};
    let Some(dir) = std::env::var_os("STUDIO_TEST_TEMPLATES") else {
        return;
    };
    let base = std::path::PathBuf::from(dir);
    for model in ["ps4", "switch_pro", "xbox360"] {
        let file = base.join(format!("controller_{model}_gamepad_joystick.vdf"));
        let original = std::fs::read_to_string(&file).unwrap();
        let mut p = Profile::parse(original.clone()).unwrap();
        for (name, source, click) in [
            ("左摇杆", "joystick", "左摇杆按下"),
            ("右摇杆", "right_joystick", "右摇杆按下"),
            ("左触控板", "left_trackpad", ""),
            ("中触控板", "center_trackpad", ""),
            ("触控板", "right_trackpad", ""),
        ] {
            if click.is_empty() && model != "ps4" {
                continue;
            }
            if !click.is_empty() {
                p = p.add(0, click, 0, "key_press Q").unwrap();
            }
            for &(mode, _) in advanced::quick_modes(name) {
                p = p
                    .set_quick_mode(0, name, mode)
                    .unwrap_or_else(|e| panic!("{model} {source} {mode}: {e}"));
                p = Profile::parse(p.text).unwrap();
                assert_eq!(
                    p.quick_mode(0, name).as_deref(),
                    Some(mode),
                    "{model} {source}"
                );
                let root = read(&p.text).unwrap();
                let links = root
                    .all("preset")
                    .find(|g| g.text("id") == p.sets[0].id)
                    .unwrap()
                    .get("group_source_bindings")
                    .unwrap();
                let active = links
                    .children
                    .iter()
                    .filter(|l| l.value.as_deref() == Some(&format!("{source} active")))
                    .collect::<Vec<_>>();
                if mode == "disabled" && active.is_empty() {
                    continue;
                }
                assert_eq!(active.len(), 1, "{model} {source} {mode}");
                let group = root
                    .all("group")
                    .find(|g| g.text("id") == active[0].name)
                    .unwrap();
                assert_eq!(group.text("mode"), mode);
                if !click.is_empty() && mode != "disabled" {
                    let input = group
                        .get("inputs")
                        .and_then(|g| g.get("click"))
                        .expect("missing joystick click");
                    assert!(
                        p.text[input.span.clone()].contains("key_press Q"),
                        "{model} {source} {mode} lost click"
                    );
                }
            }
        }
        assert_eq!(std::fs::read_to_string(file).unwrap(), original);
    }
}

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

// Render the real Slint tiles and click them locally. No OS input or device output.
pub fn verify_sticks(
    w: &Studio,
    redraw: impl Fn(),
    log: &mut String,
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::{pads, stick};
    use slint::platform::{PointerEventButton, WindowEvent};
    let act = |id: &str| w.invoke_operate(id.into(), 0);
    let tile = |i: usize| {
        w.get_tiles()
            .iter()
            .find(|t| t.pad == i as i32 && t.action == format!("pad:{i}").as_str())
            .expect("missing stick hit region")
    };
    let previous_game = w.get_game_mode();
    let skin = w.get_mode();
    let was_dirty = w.get_dirty();
    for mode in 0..3 {
        w.set_mode(mode);
        for game in [false, true] {
            w.set_game_mode(game);
            for open in [false, true] {
                for i in (stick::FIRST..stick::COUNT).chain([7, 8]) {
                    if open {
                        w.invoke_hot("下方键".into());
                    } else {
                        act("closequick");
                    }
                    redraw();
                    let t = tile(i);
                    let position =
                        slint::LogicalPosition::new((t.x + t.w / 2) as f32, (t.y + t.h / 2) as f32);
                    w.window()
                        .dispatch_event(WindowEvent::PointerMoved { position });
                    w.window().dispatch_event(WindowEvent::PointerPressed {
                        position,
                        button: PointerEventButton::Left,
                    });
                    w.window().dispatch_event(WindowEvent::PointerReleased {
                        position,
                        button: PointerEventButton::Left,
                    });
                    assert_eq!(
                        w.get_input_name().as_str(),
                        pads::NAMES[i],
                        "mode={mode} game={game} quick={open} bit={i} hit={position:?}"
                    );
                    assert_eq!(w.get_dirty(), was_dirty);
                }
            }
            act("closequick");
            redraw();
            for axes in [
                [-26000, -27000, 26000, 27000],
                [26000, 27000, -26000, -27000],
                [0; 4],
            ] {
                let mut pressed = [false; stick::COUNT];
                stick::preview(axes, &[false; stick::COUNT], &mut pressed);
                w.set_pressed(slint::ModelRc::from(pressed.as_slice()));
                let snap = w.window().take_snapshot()?;
                let scale = w.window().scale_factor();
                for i in (stick::FIRST..stick::COUNT).chain([7, 8]) {
                    let t = tile(i);
                    let px = |x: i32| (x as f32 * scale).round() as usize;
                    let pixels = snap.as_bytes();
                    let mut blue = 0;
                    for y in px(t.y + 1)..px(t.y + t.h - 1) {
                        for x in px(t.x + 1)..px(t.x + t.w - 1) {
                            let p = (y * snap.width() as usize + x) * 4;
                            if pixels[p..p + 3] == [18, 167, 251] {
                                blue += 1;
                            }
                        }
                    }
                    assert_eq!(
                        blue > 0,
                        pressed[i],
                        "mode={mode} game={game} bit={i} unexpected held color count {blue}"
                    );
                }
                if mode == 1 && !game && axes[0] < 0 && w.get_frame_w() == 1400 {
                    let mut enc = png::Encoder::new(
                        std::fs::File::create(root().join("stick-test.png"))?,
                        snap.width(),
                        snap.height(),
                    );
                    enc.set_color(png::ColorType::Rgba);
                    enc.write_header()?.write_image_data(snap.as_bytes())?;
                }
            }
            log.push_str(&format!(
                "{}x{} scale={} skin={} game={} draft={} clicks=20 highlight_samples=30 PASS\n",
                w.get_frame_w(),
                w.get_frame_h(),
                w.window().scale_factor(),
                mode,
                game,
                was_dirty
            ));
        }
    }
    w.set_game_mode(previous_game);
    w.set_mode(skin);
    w.invoke_hot("下方键".into());
    redraw();
    Ok(())
}

//! Exercise the production Slint pointer handlers, layout and timeline together.
//! No desktop window, controller, Steam session or user profile is required.
use super::*;
use slint::platform::{
    Platform, PlatformError, PointerEventButton, WindowAdapter, WindowEvent,
    software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
};
use std::cell::Cell;
use std::time::Duration;

struct Offscreen(Rc<MinimalSoftwareWindow>, Rc<Cell<u64>>);
impl Platform for Offscreen {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
    fn duration_since_start(&self) -> Duration {
        Duration::from_millis(self.1.get())
    }
}

fn geometry(w: &Studio) -> Vec<(i32, i32, i32, String)> {
    let mut items: Vec<_> = w
        .get_tiles()
        .iter()
        .filter(|t| t.kind == 6)
        .map(|t| {
            (
                t.y - w.get_macro_top(),
                t.x - w.get_macro_left(),
                t.w,
                t.label.to_string(),
            )
        })
        .collect();
    items.sort();
    items
}

fn preview(w: &Studio) -> Vec<(i32, i32, i32, String)> {
    let mut items: Vec<_> = w
        .get_macro_pieces()
        .iter()
        .map(|p| {
            assert_eq!(p.w, block_width(&p.label));
            assert_eq!(p.clock, p.label.ends_with("ms"));
            let left = p.x.max(0);
            let width = (p.x + p.w).min(w.get_macro_width()) - left;
            (
                p.y,
                left,
                width,
                if width < 28 {
                    String::new()
                } else {
                    p.label.to_string()
                },
            )
        })
        .collect();
    items.sort();
    for pair in items.windows(2) {
        if pair[0].0 == pair[1].0 {
            assert_eq!(pair[0].1 + pair[0].2 + GAP, pair[1].1);
        }
    }
    items
}

#[test]
fn pointer_drag_keeps_native_widths_and_commits_the_visible_slots() {
    let surface = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    let time = Rc::new(Cell::new(0));
    slint::platform::set_platform(Box::new(Offscreen(surface.clone(), time.clone()))).unwrap();
    let w = Studio::new().unwrap();
    w.show().unwrap();
    w.window().set_size(slint::PhysicalSize::new(1400, 880));
    w.set_timeline(true);
    w.set_input_name("下方键".into());
    w.set_delay("100".into());
    let desk = Rc::new(RefCell::new(Desk {
        flags: vec![false; 4],
        art: vec![Image::default(); 3],
        ..Default::default()
    }));
    let state = Rc::new(RefCell::new(
        Editor::load(Path::new("examples/demo.vdf")).unwrap(),
    ));
    wire_gestures(&w, desk.clone(), state.clone());
    let reset = |rows, groups, scroll| {
        let mut d = desk.borrow_mut();
        *d.timeline.borrow_mut() = timeline::Timeline::drag_fixture(rows, groups);
        d.timeline.borrow().draw(&w);
        d.scroll = scroll;
        d.paint(&w, &state.borrow().profile);
    };
    let point = |x, y| {
        slint::LogicalPosition::new(
            (w.get_macro_left() + x) as f32,
            (w.get_macro_top() + y) as f32,
        )
    };
    let motion = |x, y| {
        w.window().dispatch_event(WindowEvent::PointerMoved {
            position: point(x, y),
        })
    };
    let press = |x, y| {
        time.set(time.get() + 600);
        slint::platform::update_timers_and_animations();
        motion(x, y);
        w.window().dispatch_event(WindowEvent::PointerPressed {
            position: point(x, y),
            button: PointerEventButton::Left,
        });
        assert_eq!(w.get_pointer_owner(), 1);
    };
    let release = |x, y| {
        w.window().dispatch_event(WindowEvent::PointerReleased {
            position: point(x, y),
            button: PointerEventButton::Left,
        });
        assert_eq!(w.get_pointer_owner(), 0);
        assert_eq!(w.get_macro_pieces().row_count(), 0);
        assert_eq!(w.get_macro_target(), -1);
        assert!(w.get_macro_rejection().is_empty());
    };
    // Optional diagnostic images are emitted only for an explicit test run.
    let frame = |name: &str, ms| {
        time.set(time.get() + ms);
        slint::platform::update_timers_and_animations();
        let path = std::env::var_os("SISR_MACRO_QA_DIR");
        if path.is_none() && !matches!(name, "02-grab" | "03-swap" | "04-middle") {
            return;
        }
        let size = w.window().size();
        let mut pixels = vec![slint::Rgb8Pixel::default(); (size.width * size.height) as usize];
        w.window().request_redraw();
        assert!(surface.draw_if_needed(|renderer| {
            renderer.render(&mut pixels, size.width as usize);
        }));
        // Sample both ends of each painted key in the first and intermediate
        // frames too. Model-only checks miss neighbours interpolating beneath
        // the moving tile, temporarily covering the clock or half a label.
        for p in w.get_macro_pieces().iter() {
            let y = w.get_macro_top() + p.y + 5;
            for x in [p.x + 6, p.x + p.w - 7] {
                if (0..w.get_macro_width()).contains(&x) {
                    let pixel = pixels[(y * size.width as i32 + w.get_macro_left() + x) as usize];
                    assert_eq!(
                        [pixel.r, pixel.g, pixel.b],
                        [p.bg.red(), p.bg.green(), p.bg.blue()],
                        "covered {} in {name} at {x},{y}",
                        p.label
                    );
                }
            }
        }
        let Some(path) = path else { return };
        let file = std::fs::File::create(Path::new(&path).join(format!("{name}.png"))).unwrap();
        let mut png = png::Encoder::new(file, size.width, size.height);
        png.set_color(png::ColorType::Rgb);
        let bytes: Vec<_> = pixels.into_iter().flat_map(|p| [p.r, p.g, p.b]).collect();
        png.write_header()
            .unwrap()
            .write_image_data(&bytes)
            .unwrap();
    };
    let y = BLOCK_TOP + 17;
    reset(1, 4, 0);
    let original = geometry(&w);
    assert_eq!(original.len(), 12);
    assert_eq!(original[5].2, 47);
    let x = original[5].1 + 6;
    frame("01-before", 100);
    press(x, y);
    motion(x - 3, y);
    assert_eq!(w.get_macro_pieces().row_count(), 0);
    motion(x - 12, y);
    assert_eq!(preview(&w), original);
    frame("02-grab", 1);
    motion(x - 56, y);
    let proposal = preview(&w);
    assert_eq!(proposal.len(), 12);
    assert_eq!(proposal[4].3, "空格 ↑");
    assert_eq!(proposal[4].2, 47);
    assert_eq!(proposal[5].3, "2000 ms");
    assert_eq!(proposal[5].2, 81);
    assert_eq!(geometry(&w), original);
    frame("03-swap", 1);
    frame("04-middle", 40);
    frame("05-target", 100);
    for delta in [54, 53, 59, 50, 47, 46, 45, 47, 51] {
        motion(x - delta, y);
        assert_eq!(preview(&w), proposal);
    }
    release(x - 51, y);
    assert_eq!(geometry(&w), proposal);
    frame("06-dropped", 100);

    // Invalid ordering and Escape must leave the original timeline intact.
    reset(1, 4, 0);
    press(x, y);
    motion(4, y);
    assert!(!w.get_macro_rejection().is_empty());
    assert!(preview(&w).is_empty());
    frame("07-invalid", 100);
    release(4, y);
    assert_eq!(geometry(&w), original);
    press(x, y);
    motion(x - 56, y);
    assert_eq!(preview(&w), proposal);
    w.window().dispatch_event(WindowEvent::KeyPressed {
        text: slint::platform::Key::Escape.into(),
    });
    assert_eq!(w.get_pointer_owner(), 0);
    release(x - 56, y);
    assert_eq!(geometry(&w), original);

    // A tight marquee around a press automatically selects its release,
    // leaving a delay in between. A small drag must not collapse that delay.
    reset(1, 4, 0);
    let first = original[3].1;
    press(first - 3, y - 20);
    motion(first + 42, y + 20);
    release(first + 42, y + 20);
    assert_eq!(desk.borrow().timeline.borrow().selected_count(), 2);
    press(first + 16, y);
    motion(first + 24, y);
    assert_eq!(preview(&w), original);
    release(first + 24, y);
    assert_eq!(geometry(&w), original);

    // Release outside the track and lost capture both cancel the edit.
    for cancel in [false, true] {
        reset(1, 4, 0);
        press(x, y);
        motion(x - 60, y);
        assert_eq!(preview(&w), proposal);
        if cancel {
            w.invoke_cancel_interaction();
        } else {
            motion(-5, y);
        }
        assert!(preview(&w).is_empty());
        release(if cancel { x - 60 } else { -5 }, y);
        assert_eq!(geometry(&w), original);
    }

    // A single release moved across rows carries its matching press.
    reset(3, 4, 0);
    press(x, y);
    motion(144, y + ROW_HEIGHT);
    assert_eq!(w.get_macro_pieces().iter().filter(|p| p.moving).count(), 2);
    let pair = preview(&w);
    frame("08-pair", 100);
    release(144, y + ROW_HEIGHT);
    assert_eq!(geometry(&w), pair);
    assert_eq!(w.get_lane(), 1);

    // Clicking the exposed edge of a scrolled piece must use its natural
    // width and the same grab displacement as an unclipped piece.
    reset(3, 10, 44);
    assert_eq!(geometry(&w)[0].2, 23);
    press(5, y);
    motion(61, y);
    let clipped = preview(&w);
    assert!(w.get_macro_pieces().iter().any(|p| p.moving && p.w == 67));
    assert!(w.get_macro_pieces().iter().any(|p| p.clock && p.w == 96));
    frame("09-clipped", 100);
    release(61, y);
    assert_eq!(geometry(&w), clipped);
    w.hide().unwrap();
}

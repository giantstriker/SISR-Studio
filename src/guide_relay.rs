//! Studio stores a logical Guide input. Only the confirmed GIH source
//! mirror borrows a free Edge Fn button. Never modify the game-facing report.
use crate::{controller::Controller, vdf};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

static ROUTE: AtomicU64 = AtomicU64::new(0);
pub fn confirm(generation: u64, slot: u8) {
    ROUTE.store((generation << 8) | u64::from(slot), SeqCst);
}
pub fn route(generation: u64) -> u8 {
    let r = ROUTE.load(SeqCst);
    if r >> 8 == generation { r as u8 } else { 0 }
}

pub fn eligible(kind: u8) -> bool {
    matches!(kind, 1 | 2 | 3 | 4 | 6 | 9)
}

pub fn mirror(text: String, enabled: bool) -> Result<(String, u8), String> {
    render(text, enabled, false)
}

// Only for byte-for-byte verification of an older generated mirror.
pub fn previous_mirror(text: String) -> Result<(String, u8), String> {
    render(text, true, true)
}

fn render(mut text: String, enabled: bool, previous: bool) -> Result<(String, u8), String> {
    if !enabled || !text.contains("button_guide") {
        return Ok((text, 0));
    }
    let root = vdf::read(&text)?;
    let mut ranges = vec![];
    let mut occupied = 0;
    for inputs in root.all("group").flat_map(|g| g.all("inputs")) {
        for entry in &inputs.children {
            match entry.name.as_str() {
                "button_fn_left" => occupied |= 1,
                "button_fn_right" => occupied |= 2,
                "button_back_left_upper" if !previous => occupied |= 1,
                "button_back_right_upper" if !previous => occupied |= 2,
                "button_guide" => ranges.push(entry.key_start..entry.span.start),
                _ => {}
            }
        }
    }
    if ranges.is_empty() {
        return Ok((text, 0));
    }
    let (slot, name) = match occupied {
        // Steam's Edge layout routes HID Fn bits through the upper switches.
        0 | 2 if !previous => (1, "button_back_left_upper"),
        1 if !previous => (2, "button_back_right_upper"),
        0 | 2 => (1, "button_fn_left"),
        1 => (2, "button_fn_right"),
        _ => return Ok((text, 0)),
    };
    for r in ranges.into_iter().rev() {
        text.replace_range(r, &format!("{} ", vdf::quote(name)));
    }
    vdf::read(&text)?;
    Ok((text, slot))
}

#[derive(Default)]
pub struct Held(Option<u8>);
impl Held {
    pub fn translate(&mut self, model: Controller, mut frame: [u8; 64], slot: u8) -> [u8; 64] {
        if frame[7] & 1 == 0 {
            self.0 = None;
            return frame;
        }
        // Latch until release, even if Steam reloads the layout mid-press.
        let mask = (*self.0.get_or_insert(slot)) << 2;
        if model == Controller::Edge && matches!(mask, 4 | 8) && frame[63] & mask == 0 {
            frame[7] &= !1;
            frame[63] |= mask;
        }
        frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reserves_existing_fn_keys_across_groups() {
        for (used, want) in [
            ("", 1),
            ("button_back_left_upper {} button_back_right_upper {}", 0),
            ("button_back_left_upper {}", 2),
            ("button_back_right_upper {}", 1),
            ("button_back_left_upper {} button_fn_right {}", 0),
            ("button_back_left {} button_back_right {}", 1),
            ("button_fn_left {}", 2),
            ("button_fn_right {}", 1),
            ("button_fn_left {} button_fn_right {}", 0),
        ] {
            let src = format!(
                "controller_mappings {{ group {{ inputs {{ {used} }} }} group {{ inputs {{ button_guide {{ binding abc }} }} }} }}"
            );
            assert_eq!(mirror(src.clone(), false).unwrap(), (src.clone(), 0));
            let (output, slot) = mirror(src.clone(), true).unwrap();
            assert_eq!(slot, want);
            assert_eq!(output.contains("button_guide"), want == 0);
            assert!(output.contains("binding abc"));
            if slot != 0 {
                let key = if slot == 1 { "button_back_left_upper" } else { "button_back_right_upper" };
                assert!(output.contains(&format!("\"{key}\" {{ binding abc }}")));
            }
        }
    }
    #[test]
    fn held_home_never_changes_slot_mid_press() {
        let mut h = Held::default();
        let mut f = [0; 64];
        f[7] = 3;
        f[63] = 16;
        for mask in [1, 2, 0] {
            let r = h.translate(Controller::Edge, f, mask);
            assert_eq!((r[7], r[63]), (2, 20));
        }
        h.translate(Controller::Edge, [0; 64], 0);
        assert_eq!(h.translate(Controller::Edge, f, 2)[63], 24);
        assert_eq!(h.translate(Controller::Ds4, f, 1), f);
        assert!(!eligible(7) && !eligible(8) && !eligible(10));
    }
}

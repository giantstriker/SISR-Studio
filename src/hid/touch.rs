//! One complete touchpad frame per physical device. A click is a separate
//! mechanical button; neither an idle coordinate nor a second API is a finger.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Touch {
    pub fingers: [Option<(f32, f32)>; 2],
    pub click: bool,
}

impl Touch {
    pub fn add(&mut self, x: f32, y: f32) {
        if x.is_finite()
            && y.is_finite()
            && let Some(slot) = self.fingers.iter_mut().find(|point| point.is_none())
        {
            *slot = Some((x.clamp(0., 1.), y.clamp(0., 1.)));
        }
    }

    pub fn halves(self) -> [bool; 2] {
        let mut active = [false; 2];
        for (x, _) in self.fingers.into_iter().flatten() {
            active[usize::from(x >= 0.5)] = true;
        }
        active
    }

    pub fn consider(&mut self, next: Self) {
        // Never combine contacts or button states from different controllers.
        let rank = |s: &Self| (s.click, s.fingers[0].is_some(), s.fingers[1].is_some());
        if rank(&next) > rank(self) {
            *self = next;
        }
    }

    /// SDL_hidapi_ps4.c / SDL_hidapi_ps5.c use the two latest contact
    /// records, each an active-low ID and two packed 12-bit coordinates.
    pub(super) fn decode(records: &[u8; 8], ps5: bool, click: bool) -> Self {
        let mut frame = Self {
            click,
            ..Self::default()
        };
        if *records == [0; 8] {
            // Some incomplete or padded reports would otherwise assert two
            // identical contacts in the top-left corner.
            return frame;
        }
        for p in records.chunks_exact(4) {
            if p[0] & 0x80 != 0 {
                continue;
            }
            let x = u16::from(p[1]) | (u16::from(p[2] & 0x0f) << 8);
            let y = u16::from(p[2] >> 4) | (u16::from(p[3]) << 4);
            frame.add(x as f32 / 1920., y as f32 / if ps5 { 1070. } else { 920. });
        }
        frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_fingers_are_independent_of_the_click_and_keep_their_halves() {
        // (480,460), (1440,920)
        let bytes = [1, 0xe0, 0xc1, 0x1c, 2, 0xa0, 0x85, 0x39];
        let frame = Touch::decode(&bytes, false, false);
        assert_eq!(frame.fingers, [Some((0.25, 0.5)), Some((0.75, 1.))]);
        assert_eq!(frame.halves(), [true, true]);
        assert!(!frame.click);
        let mut release = bytes;
        release[0] |= 0x80;
        let frame = Touch::decode(&release, false, true);
        assert_eq!(frame.fingers, [Some((0.75, 1.)), None]);
        assert_eq!(frame.halves(), [false, true]);
        assert!(frame.click);
        release[4] |= 0x80;
        let frame = Touch::decode(&release, false, true);
        assert!(frame.click);
        assert_eq!(frame.halves(), [false; 2]);
        assert_eq!(Touch::decode(&[0; 8], true, false), Touch::default());
    }

    #[test]
    fn sdl_contacts_are_bounded_and_never_combined_between_devices() {
        let mut a = Touch::default();
        a.add(f32::NAN, 0.);
        a.add(0.499, -0.1);
        assert_eq!(a.fingers, [Some((0.499, 0.)), None]);
        let mut b = Touch::default();
        b.add(0.5, 1.1);
        assert_eq!(b.halves(), [false, true]);
        a.consider(b);
        assert_eq!(a.halves(), [true, false]);
        b.click = true;
        a.consider(b);
        assert_eq!(a.fingers, [Some((0.5, 1.)), None]);
        assert!(a.click);
        assert_eq!(a.halves(), [false, true]);
    }
}

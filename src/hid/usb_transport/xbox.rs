//! Additional Microsoft USB GIP controls. The guide button is a separate
//! event. Series share and unmapped Elite paddles depend on the payload
//! length, not the size of the interrupt transfer or its zero padding.
//! See the pinned SDL_hidapi_xboxone.c HandleStatePacket and
//! HandleUnmappedStatePacket. No profile or firmware commands are sent.
const ELITE: u16 = 0x02e3;
const ELITE_2: u16 = 0x0b00;
const SERIES: u16 = 0x0b12;
const SHARE: u32 = 1 << 12;

#[derive(Default)]
pub(super) struct Controls {
    product: u16,
    state: Option<[u8; 14]>,
    separate: bool,
    guide: bool,
    extra: u32,
}

// Bit assignments follow Studio's native SDL layout, left before right.
// P1 = upper right, P2 = lower right, P3 = upper left, P4 = lower left.
fn paddles(b: u8, masks: [u8; 4]) -> u32 {
    masks
        .into_iter()
        .zip([6, 8, 5, 7])
        .fold(0, |bits, (m, index)| {
            bits | (u32::from(b & m != 0) << index)
        })
}

impl Controls {
    pub(super) fn new(product: u16) -> Self {
        Self {
            product,
            ..Default::default()
        }
    }

    pub(super) fn elite(&self) -> bool { matches!(self.product, ELITE | ELITE_2) }
    pub(super) fn guide(&self) -> bool {
        self.guide
    }
    pub(super) fn buttons(&self) -> u32 {
        self.extra
    }

    // Validate the short, unfragmented GIP header before parsing auxiliary
    // fields. The caller continues to translate the original 14 standard
    // input bytes for old controllers that omit a valid extension length.
    pub(super) fn update(&mut self, data: &[u8]) -> bool {
        let &[cmd, flags, _, length, ref rest @ ..] = data else {
            return false;
        };
        if flags & 0xcf != 0 {
            return false;
        } // client zero, unfragmented
        let Some(b) = rest.get(..usize::from(length)) else {
            return false;
        };
        match (cmd, b.len()) {
            (0x07, 1 | 2) if flags & 0x20 != 0 => {
                self.guide = b[0] & 1 != 0;
            }
            (0x0c, 17) if self.product == ELITE_2 => {
                // Never duplicate an on-device profile's mapped action.
                self.separate = true;
                self.extra = if b[15] == 0 || self.state.as_ref().is_some_and(|s| s[..] == b[..14])
                {
                    paddles(b[14], [1, 2, 4, 8])
                } else {
                    0
                };
            }
            (0x20, 14..) => {
                self.state = b[..14].try_into().ok();
                self.extra = match (self.product, b.len()) {
                    (SERIES, 32 | 40) if b[14] & 1 != 0 => SHARE,
                    (SERIES, 44) if b[18] & 1 != 0 => SHARE,
                    (ELITE, 29) if b[..2] == b[14..16] => paddles(b[28], [2, 8, 1, 4]),
                    (ELITE_2, _) if self.separate => self.extra,
                    (ELITE_2, 34) if b[15] == 0 => paddles(b[14], [1, 2, 4, 8]),
                    (ELITE_2, 46) if b[19] == 0 => paddles(b[18], [1, 2, 4, 8]),
                    (ELITE_2, 47) if b[20] == 0 => paddles(b[14], [1, 2, 4, 8]),
                    _ => 0,
                };
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn report(cmd: u8, size: u8) -> [u8; 64] {
        let mut r = [0; 64];
        r[0] = cmd;
        r[1] = if cmd == 7 { 0x30 } else { 0 };
        r[3] = size;
        r
    }

    #[test]
    fn share_follows_declared_firmware_size_and_guide_is_independent() {
        let mut x = Controls::new(SERIES);
        for (size, idx) in [(32, 14), (40, 14), (44, 18)] {
            let mut r = report(0x20, size);
            r[4 + idx] = 1;
            for n in 0..4 + usize::from(size) {
                assert!(!x.update(&r[..n]));
            }
            assert!(x.update(&r));
            assert_eq!(x.buttons(), SHARE);
            let mut guide = report(7, 2);
            guide[4] = 1;
            assert!(x.update(&guide));
            assert!(x.guide());
            assert_eq!(x.buttons(), SHARE);
            r[4 + idx] = 0;
            assert!(x.update(&r));
            assert!(x.guide());
            assert_eq!(x.buttons(), 0);
            guide[4] = 0;
            x.update(&guide);
            assert!(!x.guide());
        }
        let mut r = report(0x20, 32);
        r[18] = 1;
        let mut old = Controls::new(0x02ea);
        old.update(&r);
        assert_eq!(old.buttons(), 0);
        r[1] = 0x80;
        assert!(!x.update(&r));
        assert_eq!(x.buttons(), 0);
    }

    #[test]
    fn elite_paddle_ids_and_profile_suppression_follow_firmware() {
        for (pid, size, idx, profile, masks) in [
            (ELITE, 29, 28, 14, [2, 8, 1, 4]),
            (ELITE_2, 34, 14, 15, [1, 2, 4, 8]),
            (ELITE_2, 46, 18, 19, [1, 2, 4, 8]),
            (ELITE_2, 47, 14, 20, [1, 2, 4, 8]),
        ] {
            let mut x = Controls::new(pid);
            let mut r = report(0x20, size);
            for (mask, bit) in masks.into_iter().zip([6, 8, 5, 7]) {
                r[4 + idx] = mask;
                assert!(x.update(&r));
                assert_eq!(x.buttons(), 1 << bit);
                r[4 + profile] = 1;
                x.update(&r);
                assert_eq!(x.buttons(), 0);
                r[4 + profile] = 0;
            }
        }
    }

    #[test]
    fn elite_unmapped_report_survives_standard_frames_until_release() {
        let mut x = Controls::new(ELITE_2);
        let mut raw = report(0x0c, 17);
        raw[18] = 0xf;
        raw[19] = 1;
        x.update(&raw);
        assert_eq!(x.buttons(), 0); // no state to verify against the active profile
        let main = report(0x20, 46);
        x.update(&main);
        x.update(&raw);
        assert_eq!(x.buttons(), 15 << 5);
        x.update(&main);
        assert_eq!(x.buttons(), 15 << 5);
        raw[18] = 0;
        x.update(&raw);
        assert_eq!(x.buttons(), 0);
        for cmd in [7, 0x0c, 0x20] {
            for len in 0..=u8::MAX {
                let b = report(cmd, len);
                for end in 0..=64 {
                    x.update(&b[..end]);
                }
            }
        }
    }
}

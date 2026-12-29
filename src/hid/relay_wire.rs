//! The DS4-shaped body is an internal representation shared with preview
//! and motion processing. Only non-DS4 readers own these spare bytes. The
//! mapped helper converts them to the selected model's native USB report.
fn store(frame: &mut [u8; 64], kind: u8, values: [u16; 4]) {
    for (dst, v) in frame[48..56].chunks_exact_mut(2).zip(values) {
        dst.copy_from_slice(&v.to_le_bytes());
    }
    frame[56] = kind;
}

pub(super) fn xbox(frame: &mut [u8; 64], axes: [i16; 4]) {
    store(frame, 1, axes.map(|v| v as u16));
}

pub(super) fn sticks(frame: &mut [u8; 64], axes: [i32; 4]) {
    store(frame, 2, axes.map(|v| v.clamp(0, 4095) as u16));
}

pub(super) fn touch(frame: &mut [u8; 64], raw: &[u8; 64]) {
    let y = |i: usize| (u16::from(raw[i + 2]) >> 4) | (u16::from(raw[i + 3]) << 4);
    store(frame, 3, [y(33), y(37), 0, 0]);
}

pub(super) fn packet(mut frame: [u8; 64], native_buttons: u32) -> [u8; 64] {
    frame[59..63].copy_from_slice(b"SISR");
    // L4 R4 LFn RFn Mic C Capture. Keep the original DS4 bytes untouched.
    frame[63] = ((native_buttons >> 5) & 0x7f) as u8;
    frame
}

// HID XInput presents Y positive down. Normalize the full logical range
// once without using the 8-bit preview or overflowing at signed extremes.
pub(super) fn hid_axis((raw, lo, hi): (u32, i32, i32), invert: bool) -> i16 {
    if hi <= lo {
        return 0;
    }
    let (lo, hi) = (i64::from(lo), i64::from(hi));
    let val = if lo < 0 {
        let bits = (64 - (!lo).max(hi).leading_zeros() + 1).min(32);
        i64::from(((raw << (32 - bits)) as i32) >> (32 - bits))
    } else {
        i64::from(raw)
    };
    let val = val.clamp(lo, hi);
    let position = if invert { hi - val } else { val - lo };
    ((position * 65535 + (hi - lo) / 2) / (hi - lo) - 32768) as i16
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_axes_and_extra_keys_survive_the_internal_report() {
        let mut frame = [0u8; 64];
        frame[..43].fill(12);
        xbox(&mut frame, [-32768, -1, 1, 32767]);
        let out = packet(frame, 0b1010101 << 5);
        assert_eq!(out[..43], [12; 43]);
        assert_eq!(out[48..57], [0, 128, 255, 255, 1, 0, 255, 127, 1]);
        assert_eq!(&out[59..], b"SISR\x55");
        sticks(&mut frame, [0, 2047, 2049, 4095]);
        assert_eq!(&frame[48..57], &[0, 0, 255, 7, 1, 8, 255, 15, 2]);
        let mut raw = [0u8; 64];
        raw[35..37].copy_from_slice(&[0x7f, 0x43]);
        raw[39..41].copy_from_slice(&[0xb0, 0x21]);
        touch(&mut frame, &raw);
        assert_eq!(&frame[48..52], &[0x37, 4, 0x1b, 2]);
        assert_eq!(frame[56], 3);
    }
    #[test]
    fn hid_axis_preserves_one_count_and_both_limits() {
        assert_eq!(hid_axis((0, 0, 65535), false), -32768);
        assert_eq!(hid_axis((65535, 0, 65535), true), -32768);
        assert_eq!(hid_axis((32769, 0, 65535), false), 1);
        assert_eq!(hid_axis((32767, 0, 65535), true), 0);
        assert_eq!(hid_axis((65535, -32768, 32767), false), -1);
        assert_eq!(hid_axis((0x80, -128, 127), false), -32768);
        assert_eq!(hid_axis((0x80000000, i32::MIN, i32::MAX), false), -32768);
        assert_eq!(hid_axis((0, 0, 0), false), 0);
    }
}

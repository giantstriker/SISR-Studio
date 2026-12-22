//! The two stick clicks are buttons 7 and 8. Directional sources occupy
//! their own range so that a hat, a stick and a click can all be held together.
pub const FIRST: usize = 18;
pub const COUNT: usize = FIRST + 8;
pub type State = [bool; COUNT];
/// Signed SDL units in LX, LY, RX, RY order. Positive Y points down on both devices.
pub type Axes = [i16; 4];
pub const DIRECTIONS: [&str; 8] = [
    "左摇杆上",
    "左摇杆下",
    "左摇杆左",
    "左摇杆右",
    "右摇杆上",
    "右摇杆下",
    "右摇杆左",
    "右摇杆右",
];
pub const KEYS: [&str; 4] = ["dpad_north", "dpad_south", "dpad_west", "dpad_east"];
pub const SOURCES: [&str; 2] = ["joystick", "right_joystick"];
pub fn index(name: &str) -> Option<usize> {
    DIRECTIONS.iter().position(|s| *s == name)
}
pub fn name(group: &str, key: &str) -> Option<&'static str> {
    let n = SOURCES.iter().position(|s| *s == group)?;
    let k = KEYS.iter().position(|s| *s == key)?;
    Some(DIRECTIONS[n * 4 + k])
}
pub fn source(name: &str) -> Option<&'static str> {
    index(name).map(|i| SOURCES[i / 4])
}
pub fn from_bytes(raw: &[u8]) -> Axes {
    std::array::from_fn(|n| (raw[n] as i16 - 128) * 256)
}
/// Keep each stick as a pair. Taking X and Y independently could invent a diagonal
/// when two controllers are connected. Two i16::MIN axes exceed i32::MAX squared.
pub fn strongest(current: &mut Axes, incoming: Axes) {
    let magnitude_sq = |pair: &[i16]| i64::from(pair[0]).pow(2) + i64::from(pair[1]).pow(2);
    for (dst, src) in current.chunks_exact_mut(2).zip(incoming.chunks_exact(2)) {
        if magnitude_sq(src) > magnitude_sq(dst) {
            dst.copy_from_slice(src);
        }
    }
}
/// Visual dead zone only. Remap the remaining travel continuously onto a unit disc
/// and preserve angles even when both axes reach a square gate's corners.
pub fn positions(axes: Axes) -> [f32; 4] {
    const DEAD: f32 = 0.08;
    let mut result = [0.0; 4];
    for (pair, xy) in axes.chunks_exact(2).zip(result.chunks_exact_mut(2)) {
        let x = f32::from(pair[0]) / 32768.0;
        let y = f32::from(pair[1]) / 32768.0;
        let radius = x.hypot(y);
        if radius > DEAD {
            let scale = (radius.min(1.0) - DEAD) / ((1.0 - DEAD) * radius);
            xy[0] = x * scale;
            xy[1] = y * scale;
        }
    }
    result
}
// Axis thresholds affect preview only. Avoid abs(i16::MIN) and allow diagonals.
pub fn preview(axes: Axes, previous: &State, state: &mut State) {
    for stick in 0..2 {
        let x = i32::from(axes[stick * 2]);
        let y = i32::from(axes[stick * 2 + 1]);
        for (n, travel) in [-y, y, -x, x].into_iter().enumerate() {
            let bit = FIRST + 4 * stick + n;
            state[bit] |= travel >= if previous[bit] { 9830 } else { 13763 };
        }
    }
}
#[test]
fn analog_preview_preserves_angle_and_travel() {
    assert_eq!(positions(from_bytes(&[128, 127, 129, 128])), [0.; 4]);
    assert_eq!(positions([1800, -1800, 0, 0]), [0.; 4]);
    let [x, y, rx, ry] = positions([9000, 3000, -27000, 9000]);
    assert!((x - 3. * y).abs() < 0.0001 && (rx + 3. * ry).abs() < 0.0001);
    assert!(x > 0.0 && y > 0.0 && rx < -x && ry > y);
    assert!(positions([2622, 0, 0, 0])[0] < 0.0001);
    let [x, y, rx, ry] = positions([i16::MIN, i16::MIN, i16::MAX, 0]);
    assert!(x == y && x < 0.0 && (x.hypot(y) - 1.).abs() < 0.0001);
    assert!(rx > 0.999 && ry == 0.0);
    assert_eq!(positions([0; 4]), [0.; 4]);
}
#[test]
fn analog_preview_selects_complete_vectors() {
    let mut axes = [0, 20000, 20000, 0];
    strongest(&mut axes, [11000, -1000, i16::MIN, i16::MIN]);
    assert_eq!(axes, [0, 20000, i16::MIN, i16::MIN]);
}
#[test]
fn thresholds_diagonals_and_center() {
    let blank = [false; COUNT];
    let mut s = blank;
    preview([i16::MIN, 32767, 32767, i16::MIN], &blank, &mut s);
    assert_eq!(
        s[18..],
        [false, true, true, false, true, false, false, true]
    );
    let mut t = blank;
    preview([-11000, 0, 0, 11000], &s, &mut t);
    assert!(t[20] && !t[23] && t.iter().filter(|p| **p).count() == 1);
    let mut v = blank;
    preview(from_bytes(&[127, 128, 129, 128]), &t, &mut v);
    assert_eq!(v, blank);
}
#[test]
fn independent_axes() {
    for n in 0..8 {
        let mut b = [false; COUNT];
        let mut v = [0i16; 4];
        v[n / 4 * 2 + if n % 4 < 2 { 1 } else { 0 }] = if n % 2 == 0 { i16::MIN } else { i16::MAX };
        preview(v, &[false; COUNT], &mut b);
        assert!(b[FIRST + n]);
        assert_eq!(b.iter().filter(|x| **x).count(), 1);
    }
}

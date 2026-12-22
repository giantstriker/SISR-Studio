//! The two stick clicks are buttons 7 and 8. Directional sources occupy
//! their own range so that a hat, a stick and a click can all be held together.
pub const FIRST: usize = 18;
pub const COUNT: usize = FIRST + 8;
pub type State = [bool; COUNT];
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
pub fn from_bytes(raw: &[u8]) -> [i16; 4] {
    std::array::from_fn(|n| (raw[n] as i16 - 128) * 256)
}
// Axis thresholds affect preview only. Avoid abs(i16::MIN) and allow diagonals.
pub fn preview(axes: [i16; 4], previous: &State, state: &mut State) {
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

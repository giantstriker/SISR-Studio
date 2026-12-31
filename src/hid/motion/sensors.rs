//! Read-only decoding. Sensor axes follow the existing Studio / DS4 frame.
//! One host report may contain three samples, but only counts once towards Hz.
use super::super::{
    usb_transport::{
        DS4_COUNTS_PER_DPS, DS5_NS2_COUNTS_PER_DPS, NS1_COUNTS_PER_DPS, PhysicalPacket,
        SonyImuCalib, has_motion,
    },
    valid_bt,
};
use crate::motion_ms::math::Vec3;
use std::time::Instant;

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Axes {
    pub gyro: Vec3,
    pub accel: Vec3,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Packet {
    pub at: Instant,
    pub points: [Axes; 3],
    pub count: usize,
    pub dt: Option<f32>,
}

fn words(data: &[u8]) -> [i16; 6] {
    std::array::from_fn(|i| i16::from_le_bytes([data[i * 2], data[i * 2 + 1]]))
}

// Inverse of the scales in the VIIPER DS4 / DualSense encoders and
// sensorupdated.updateSwitchMotion. Sony factory correction already returns 16.
const DS4_DPS: f32 = 1.0 / DS4_COUNTS_PER_DPS;
const DS5_NS2_DPS: f32 = 1.0 / DS5_NS2_COUNTS_PER_DPS;
const NS1_DPS: f32 = 1.0 / NS1_COUNTS_PER_DPS;
impl Axes {
    fn normalized(s: [i16; 6], gyro_factor: f32) -> Self {
        let [x, y, z, a, b, c] = s.map(f32::from);
        Self {
            gyro: Vec3::new(x, y, z) * gyro_factor,
            accel: Vec3::new(a, b, c) / 8192.0,
        }
    }
    fn sony(data: &[u8], cal: Option<&SonyImuCalib>, raw_scale: f32) -> Self {
        if let Some(cal) = cal {
            let mut block = [0u8; 64];
            block[13..25].copy_from_slice(data);
            cal.apply(&mut block);
            Self::normalized(words(&block[13..25]), DS4_DPS)
        } else {
            Self::normalized(words(data), raw_scale)
        }
    }
    fn present(self) -> bool {
        self.accel != Vec3::ZERO || self.gyro != Vec3::ZERO
    }
}

impl Packet {
    fn single(at: Instant, s: Axes, dt: Option<f32>) -> Self {
        Self {
            at,
            points: [s; 3],
            count: 1,
            dt,
        }
    }
    pub(super) fn bridge(
        at: Instant,
        packet: &PhysicalPacket,
        relay: Option<&[u8; 64]>,
    ) -> Option<Self> {
        if !packet.has_imu {
            return None;
        }
        let dt = packet.dt_sec;
        if relay.is_none()
            && let Some(frames) = packet.ns1_subframes
        {
            let points = frames.map(|p| Axes::normalized(p, DS4_DPS));
            return points.iter().any(|s| s.present()).then_some(Self {
                at,
                points,
                count: 3,
                dt,
            });
        }
        let imu = &relay.unwrap_or(&packet.frame)[13..25];
        // The bridge has already rotated and scaled the source to DS4 units.
        // Show the actual pre/post samples, never apply a second conversion.
        let s = Axes::normalized(words(imu), DS4_DPS);
        (s.present() && imu != [0xff; 12]).then(|| Self::single(at, s, dt))
    }
}

#[derive(Default)]
pub(super) struct Decoder {
    pub calibration: Option<SonyImuCalib>,
    previous: Option<u32>,
}
impl Decoder {
    fn step(&mut self, t: u32, mask: u32, scale: f32) -> Option<f32> {
        let last = self.previous.replace(t)?;
        let dt = (t.wrapping_sub(last) & mask) as f32 * scale;
        (0.0001..=0.050).contains(&dt).then_some(dt)
    }
    pub fn decode(&mut self, model: i32, data: &[u8], at: Instant) -> Option<Packet> {
        let id = *data.first()?;
        let mut dt = None;
        let s = match (model, id, data.len()) {
            (7, 0, 65) | (7, 1, 64) => {
                // ValveControllerStatePacket_t: signed accel XYZ followed
                // by gyro XYZ. Exclude link/heartbeat and quaternion bytes.
                let raw = if id == 0 { &data[1..] } else { data };
                if raw[..4] != [1, 0, 1, 60] || blank(&raw[28..40]) {
                    return None;
                }
                let seq = u32::from_le_bytes(raw[4..8].try_into().ok()?);
                if self.previous.replace(seq) == Some(seq) {
                    return None;
                }
                // Same controller coordinates as SDL's Steam HID driver.
                // The sequence is not a timestamp. Trace uses host spacing.
                let [ax, ay, az, gx, gy, gz] = words(&raw[28..40]).map(f32::from);
                Axes {
                    gyro: Vec3::new(gx, gz, gy) * (2000. / 32768.),
                    accel: Vec3::new(ax, az, -ay) / 16384.,
                }
            }
            (2, 1, 64 | 128) | (2, 0x11, 78..) => {
                let body = if id == 1 {
                    if data[31] & 4 != 0 {
                        return None;
                    }
                    &data[1..]
                } else {
                    if data[1] & 0x80 == 0 || !valid_bt(data) {
                        return None;
                    }
                    &data[3..]
                };
                let b = &body[12..24];
                if blank(b) {
                    return None;
                }
                dt = self.step(
                    u16::from_le_bytes([body[9], body[10]]) as u32,
                    0xffff,
                    16e-6 / 3.0,
                );
                Axes::sony(b, self.calibration.as_ref(), DS4_DPS)
            }
            (4 | 5, 1, 64 | 128) | (4 | 5, 0x31, 78..) => {
                let body = if id == 1 {
                    &data[1..]
                } else {
                    if !valid_bt(data) {
                        return None;
                    }
                    &data[2..]
                };
                let b = &body[15..27];
                if blank(b) {
                    return None;
                }
                dt = self.step(
                    u32::from_le_bytes(body[27..31].try_into().ok()?),
                    u32::MAX,
                    1e-6 / 3.0,
                );
                Axes::sony(b, self.calibration.as_ref(), DS5_NS2_DPS)
            }
            (3, 0x05, 61..) => {
                let b = &data[0x31..0x3d];
                if blank(b) {
                    return None;
                }
                let [ax, ay, az, gx, gy, gz] = words(b).map(f32::from);
                dt = self.step(
                    u32::from_le_bytes(data[0x2b..0x2f].try_into().ok()?),
                    u32::MAX,
                    1e-6,
                );
                Axes {
                    gyro: Vec3::new(gx, gz, -gy) * DS5_NS2_DPS,
                    accel: Vec3::new(ax, az, -ay) / 4096.0,
                }
            }
            (6, 0x30, 49..) => {
                if blank(&data[13..49]) {
                    return None;
                }
                let points = std::array::from_fn(|i| {
                    let start = 13 + i * 12;
                    let [ax, ay, az, gx, gy, gz] = words(&data[start..start + 12]).map(f32::from);
                    Axes {
                        gyro: Vec3::new(-gy, gz, -gx) * NS1_DPS,
                        accel: Vec3::new(-ay, az, -ax) / 4096.0,
                    }
                });
                return Some(Packet {
                    at,
                    points,
                    count: 3,
                    dt,
                });
            }
            _ => return None,
        };
        Some(Packet::single(at, s, dt))
    }
}

fn blank(bytes: &[u8]) -> bool {
    !has_motion(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn values(b: &mut [u8], at: usize, s: [i16; 6]) {
        for (i, v) in s.iter().enumerate() {
            b[at + i * 2..at + i * 2 + 2].copy_from_slice(&v.to_le_bytes());
        }
    }
    #[test]
    fn gordon_decodes_all_axes_without_mistaking_status_or_quaternions_for_imu() {
        let now = Instant::now();
        let mut raw = [0u8; 65];
        raw[1..5].copy_from_slice(&[1, 0, 1, 60]);
        raw[41] = 1;
        let mut decoder = Decoder::default();
        assert!(decoder.decode(7, &raw, now).is_none());
        values(&mut raw, 29, [8192, -4096, 16384, 16384, 8192, -4096]);
        let p = decoder.decode(7, &raw, now).unwrap();
        assert_eq!(p.count, 1);
        assert_eq!(p.points[0].accel, Vec3::new(0.5, 1., 0.25));
        assert_eq!(p.points[0].gyro, Vec3::new(1000., -250., 500.));
        assert!(decoder.decode(7, &raw, now).is_none());
        raw[5] = 1;
        assert!(decoder.decode(7, &raw[1..], now).is_some());
        raw[5] = 2;
        raw[3] = 4;
        assert!(decoder.decode(7, &raw, now).is_none());
        raw[3] = 1;
        assert!(decoder.decode(7, &raw[..42], now).is_none());
    }

    #[test]
    fn sony_reports_bt_crc_disconnected_receiver_and_wrap() {
        for model in [2, 4, 5] {
            let mut d = Decoder::default();
            let now = Instant::now();
            let mut b = [0u8; 64];
            b[0] = 1;
            let ps4 = model == 2;
            let start = if ps4 { 13 } else { 16 };
            values(&mut b, start, [160, -32, 8, 2048, 8192, -1024]);
            b[10..12].copy_from_slice(&65530u16.to_le_bytes());
            let s = d.decode(model, &b, now).unwrap().points[0];
            assert_eq!(s.accel, Vec3::new(0.25, 1., -0.125));
            let scale = if ps4 { 16.0 } else { 16.384 };
            assert!((s.gyro - Vec3::new(160., -32., 8.) / scale).length() < 0.00001);
            let mut bt = [0u8; 78];
            bt[0] = if ps4 { 0x11 } else { 0x31 };
            bt[1] = 0x80;
            b[10..12].copy_from_slice(&182u16.to_le_bytes());
            let j = if ps4 { 3 } else { 2 };
            bt[j..j + 63].copy_from_slice(&b[1..]);
            let crc = super::super::super::ds4_input_crc(&bt[..74]);
            bt[74..78].copy_from_slice(&crc.to_le_bytes());
            let p = d.decode(model, &bt, now).unwrap();
            if ps4 {
                assert!((p.dt.unwrap() - 0.00100267).abs() < 0.000001);
            }
            assert_eq!(p.points[0].gyro, s.gyro);
            bt[20] ^= 1;
            assert!(d.decode(model, &bt, now).is_none());
            if ps4 {
                b[31] = 4;
                assert!(d.decode(model, &b, now).is_none());
            }
        }
    }
    #[test]
    fn switch_handedness_scale_and_subframes() {
        let mut b = [0; 64];
        b[0] = 0x30;
        for i in 0..3 {
            values(&mut b, 13 + 12 * i, [0, 0, 4096, 100, -200, 300 + i as i16]);
        }
        let mut d = Decoder::default();
        let now = Instant::now();
        let p = d.decode(6, &b, now).unwrap();
        assert_eq!(p.count, 3);
        assert_eq!(p.points[2].accel, Vec3::new(0., 1., 0.));
        assert!(
            p.points[0].gyro.x > 0.
                && p.points[2].gyro.y > p.points[1].gyro.y
                && p.points[0].gyro.z < 0.
        );
        b[0] = 5;
        values(&mut b, 49, [0, 0, 4096, 100, -200, -300]);
        let p = d.decode(3, &b, now).unwrap();
        assert_eq!(p.points[0].accel, Vec3::new(0., 1., 0.));
        assert!(p.points[0].gyro.y < 0. && p.points[0].gyro.z > 0.);
    }
    #[test]
    fn empty_or_truncated_reports_never_invent_motion() {
        let mut d = Decoder::default();
        let now = Instant::now();
        for (model, id, min) in [
            (1, 1, 128),
            (2, 1, 64),
            (2, 0x11, 78),
            (4, 1, 64),
            (5, 0x31, 78),
            (3, 5, 61),
            (6, 0x30, 49),
        ] {
            let mut b = [0; 128];
            b[0] = id;
            assert!(d.decode(model, &b[..min], now).is_none());
            b[1..].fill(1);
            for n in 0..min {
                assert!(d.decode(model, &b[..n], now).is_none());
            }
        }
    }
}

#[cfg(test)]
#[test]
fn encoder_counts_round_trip_to_the_same_degrees_per_second() {
    let at = Instant::now();
    let mut decoder = Decoder::default();
    // Raw counts at 125 dps, using the exact USB encoders.
    for (model, id, off, counts) in [
        (2, 1, 13, 2000i16),
        (4, 1, 16, 2048),
        (5, 1, 16, 2048),
        (3, 5, 55, 2048),
        (6, 0x30, 21, -1786),
    ] {
        let mut bytes = [0; 64];
        bytes[0] = id;
        bytes[off..off + 2].copy_from_slice(&counts.to_le_bytes());
        let sample = decoder.decode(model, &bytes, at).unwrap().points[0];
        assert!((sample.gyro.x - 125.).abs() < 0.04, "{model}: {sample:?}");
    }
}

#[cfg(test)]
#[test]
fn physical_wire_to_actual_relay_round_trip() {
    use super::super::usb_transport::{
        normalize_sony_imu, translate_dualsense, translate_switch_pro_with_subframes,
        translate_switch2_pro,
    };
    let now = Instant::now();
    let mut ms = crate::motion_ms::Processor::default();
    for (model, id, start, wire) in [
        (2, 1, 13, [2000i16, -1000, 500, 1024, 8192, -4096]),
        (4, 1, 16, [2048, -1024, 512, 1024, 8192, -4096]),
        (5, 1, 16, [2048, -1024, 512, 1024, 8192, -4096]),
        (3, 5, 49, [512, 2048, 4096, 2048, -512, -1024]),
        (6, 0x30, 13, [2048, -512, 4096, -446, -1786, -893]),
    ] {
        let mut raw = [0; 64];
        raw[0] = id;
        for i in 0..if model == 6 { 3 } else { 1 } {
            for (j, value) in wire.into_iter().enumerate() {
                let k = start + 12 * i + 2 * j;
                raw[k..k + 2].copy_from_slice(&value.to_le_bytes());
            }
        }
        let physical = Decoder::default().decode(model, &raw, now).unwrap().points[0];
        let (frame, ns1_subframes) = match model {
            2 => {
                let mut b = raw;
                assert!(normalize_sony_imu(&mut b, None, false));
                (b, None)
            }
            4 | 5 => (translate_dualsense(&raw, None), None),
            3 => (translate_switch2_pro(&raw, 64).unwrap(), None),
            _ => {
                let (b, sub) = translate_switch_pro_with_subframes(&raw, 0);
                (b, Some(sub))
            }
        };
        let pkt = PhysicalPacket {
            frame,
            native_buttons: 0,
            ns1_subframes,
            dt_sec: Some(0.001),
            has_imu: true,
        };
        let post = ms.process(
            &pkt.frame,
            pkt.ns1_subframes.as_ref(),
            pkt.dt_sec,
            pkt.has_imu,
        );
        assert_eq!(post, frame);
        let a = Packet::bridge(now, &pkt, None).unwrap().points[0];
        let b = Packet::bridge(now, &pkt, Some(&post)).unwrap().points[0];
        let c = Decoder::default().decode(2, &post, now).unwrap().points[0];
        for sample in [a, b, c] {
            assert!(
                (physical.gyro - sample.gyro).length() <= 0.055,
                "model {model}"
            );
            assert!((sample.gyro - Vec3::new(125., -62.5, 31.25)).length() < 0.08);
            assert_eq!(sample.accel, Vec3::new(0.125, 1., -0.5));
        }
        assert_eq!(a.gyro, b.gyro);
        assert_eq!(b.gyro, c.gyro);
    }
}

#[cfg(test)]
mod replay;

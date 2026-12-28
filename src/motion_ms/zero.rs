//! Session-local manual gyro zero. Never derived from elapsed play or a VDF.
//! All rates are expressed in degrees per second after device normalization.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Zero {
    pub bias: [f32; 3],
    band: [f32; 3],
}

impl Zero {
    pub fn measured(bias: [f32; 3], lo: [f32; 3], hi: [f32; 3]) -> Self {
        // Include the measured rest noise and two DS4 quantization steps.
        // Cap the band even if there was a bump during the capture.
        let band = std::array::from_fn(|i| {
            let jitter = (bias[i] - lo[i]).max(hi[i] - bias[i]);
            (jitter + 2.0 / 16.0).clamp(2.0 / 16.0, 0.5)
        });
        Self { bias, band }
    }

    pub fn apply(self, frame: &[u8; 64]) -> [u8; 64] {
        let raw =
            [13, 15, 17].map(|i| f32::from(i16::from_le_bytes([frame[i], frame[i + 1]])) / 16.0);
        Self::encode(frame, self.correct(raw))
    }

    pub fn encode(frame: &[u8; 64], rate: [f32; 3]) -> [u8; 64] {
        let mut out = *frame;
        for (bytes, v) in out[13..19].chunks_exact_mut(2).zip(rate) {
            bytes.copy_from_slice(&((v * 16.0).round() as i16).to_le_bytes());
        }
        out
    }

    pub fn correct(self, raw: [f32; 3]) -> [f32; 3] {
        let rate: [f32; 3] = std::array::from_fn(|i| raw[i] - self.bias[i]);
        // Only zero a whole resting sample. Once one axis moves, retain
        // small contributions from the other axes and the original gain.
        if (0..3).all(|i| rate[i].abs() <= self.band[i]) {
            [0.0; 3]
        } else {
            rate
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Update {
    Lock(Zero),
    Clear,
}

// Compare gravity vectors, not distance from exactly 1 g. Some compatible
// controllers report a stable 0.5 g at rest. No rescaling is applied.
#[derive(Default, Clone, Debug)]
pub(super) struct Stillness {
    start: Option<[f32; 3]>,
    times: Option<(std::time::Instant, std::time::Instant)>,
}

impl Stillness {
    // A captured DS4 advances ~200 ticks per 1 ms instead of 187.5.
    // Use continuous host time for the user's countdown. Device ticks still
    // drive normal sensor integration, including multi-sample Switch reports.
    pub fn elapsed(&mut self, now: std::time::Instant) -> Option<f32> {
        let (start, previous) = self.times.get_or_insert((now, now));
        let gap = now.checked_duration_since(*previous)?;
        *previous = now;
        (gap <= std::time::Duration::from_millis(100))
            .then(|| now.duration_since(*start).as_secs_f32())
    }

    pub fn moving(&mut self, accel: [f32; 3], gyro: [f32; 3]) -> bool {
        let norm2 = accel.iter().map(|v| v * v).sum::<f32>();
        let base = self.start.get_or_insert(accel);
        !(0.09..=2.56).contains(&norm2)
            || (0..3).any(|i| {
                !gyro[i].is_finite() || gyro[i].abs() > 3.0 || (accel[i] - base[i]).abs() > 0.08
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measured_noise_is_quiet_but_motion_retains_all_components_at_unity() {
        let bias = [-6., 9., 6.].map(|v| v / 16.);
        let zero = Zero::measured(bias, bias.map(|v| v - 0.125), bias.map(|v| v + 0.125));
        for v in [-0.1875, 0., 0.0625, 0.25] {
            assert_eq!(zero.correct(bias.map(|g| g + v)), [0.; 3]);
        }
        for v in [0.3125, -0.3125, 1., -1., 90., -1000.] {
            let input = [v, 0.0625, -0.125];
            assert_eq!(
                zero.correct(std::array::from_fn(|i| bias[i] + input[i])),
                input
            );
        }
    }

    #[test]
    fn correction_saturates_at_both_i16_limits_and_only_writes_six_bytes() {
        let b = [-1., 1., -1.];
        let z = Zero::measured(b, b, b);
        let mut f = [203; 64];
        f[13..15].copy_from_slice(&i16::MAX.to_le_bytes());
        f[15..17].copy_from_slice(&i16::MIN.to_le_bytes());
        f[17..19].copy_from_slice(&(-5i16).to_le_bytes());
        let out = z.apply(&f);
        f[17..19].copy_from_slice(&11i16.to_le_bytes());
        assert_eq!(out, f);
    }

    #[test]
    fn countdown_uses_continuous_host_time_even_for_batched_subframes() {
        use std::time::{Duration, Instant};
        let mut clock = Stillness::default();
        let start = Instant::now();
        for i in 0..=3000 {
            let at = start + Duration::from_millis(i);
            for _ in 0..3 {
                let measured = clock.elapsed(at).unwrap();
                // Duration and the integer-millisecond reference round to
                // f32 via different paths. Keep both the boundary and 1 us.
                assert!((measured as f64 - i as f64 / 1000.).abs() < 1e-6);
                assert_eq!(measured >= 3.0, i == 3000);
            }
        }
        assert_eq!(clock.elapsed(start + Duration::from_millis(3101)), None);
    }

    #[test]
    fn reject_moving_or_absent_gravity_and_accept_a_stable_half_g_signal() {
        let mut motion = Stillness::default();
        assert!(!motion.moving([0., 0.493, 0.], [-0.4, 0.58, 0.36]));
        assert!(!motion.moving([0.01, 0.512, -0.01], [-0.4, 0.58, 0.36]));
        assert!(motion.moving([0., 0.49, 0.], [0., 4., 0.]));
        assert!(motion.moving([0.493, 0., 0.], [0.; 3]));
        assert!(Stillness::default().moving([0.; 3], [0.; 3]));
        assert!(Stillness::default().moving([f32::NAN; 3], [0.; 3]));
        assert!(Stillness::default().moving([0., 1., 0.], [f32::NAN; 3]));
    }
}

//! All analysis state belongs to one optional preview. No changes to mapping,
//! to the global MotionStudio processor or to the controller calibration.
use crate::hid::motion::{Axes, Packet};
use crate::motion_ms::math::{Quat, Vec3};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const UP: Vec3 = Vec3::new(0., 1., 0.);
const CAP: usize = 32_768;
const GAP: Duration = Duration::from_millis(120);
const RETAIN: Duration = Duration::from_secs(12);

#[derive(Debug, Clone, Copy)]
pub(super) struct Point {
    pub at: Instant,
    pub axes: Axes,
    pub start: bool,
    end_of_report: bool,
}

#[derive(Default)]
struct Pose {
    q: Quat,
    reference: Quat,
    steady: f32,
    gravity: f32,
    candidate: f32,
    quiet: f32,
    ready: bool,
}
fn align_up(v: Vec3) -> Quat {
    let axis = v.cross(UP);
    if v.y < -0.99999 {
        Quat::from_rotation_x(std::f32::consts::PI)
    } else {
        Quat::from_xyzw(axis.x, axis.y, axis.z, 1. + v.y).normalize()
    }
}
impl Pose {
    fn push(&mut self, s: Axes, dt: f32, auto: bool) {
        let g = s.accel.length();
        let speed = s.gyro.length();
        if !self.ready {
            if (0.2..=2.0).contains(&g) {
                self.q = align_up(s.accel / g);
            }
            self.ready = true;
        }
        if speed > 0.001 {
            let delta = Quat::from_axis_angle(s.gyro / speed, speed.to_radians() * dt);
            self.q = (self.q * delta).normalize();
        }
        // Some third-party DS4 interfaces report about 0.5 g at rest.
        // Learn the static norm for the orientation filter only. Preserve the
        // actual acceleration on both the chart and the numeric readout.
        if speed < 1.8 && (0.2..=1.6).contains(&g) {
            if (g - self.candidate).abs() > 0.04 {
                self.candidate = g;
                self.quiet = 0.;
            }
            self.quiet += dt;
            if self.quiet >= 0.4 {
                self.gravity = self.candidate;
            }
        } else {
            self.quiet = 0.;
        }
        let expected = if self.gravity > 0. { self.gravity } else { 1. };
        let stable = (g - expected).abs() < 0.22 * expected;
        // Accelerometers correct tilt but cannot observe absolute yaw.
        // Avoid treating strong linear acceleration as a new down vector.
        if auto && stable {
            let error = (self.q * (s.accel / g)).cross(UP);
            let gain = if speed < 4. { 2.5 } else { 0.45 };
            let small = error * (0.5 * dt * gain);
            self.q =
                (Quat::from_xyzw(small.x, small.y, small.z, 1.).normalize() * self.q).normalize();
        }
        self.steady = if speed < 1.8 && stable && self.quiet > 0.4 {
            self.steady + dt
        } else {
            0.
        };
        if auto && self.steady > 2. {
            let d = self.relative() * Vec3::Z;
            if d.x * d.x + d.z * d.z > 0.05 {
                let angle = d.x.atan2(d.z);
                self.q = (Quat::from_rotation_y(-angle * (dt * 0.9).min(1.0)) * self.q).normalize();
            }
        }
    }
    fn relative(&self) -> Quat {
        (self.reference * self.q).normalize()
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Calibration {
    #[default]
    Idle,
    Measuring,
    Moved,
    Done,
    Missing,
}
struct Average {
    begin: Instant,
    origin: Axes,
    sum: Vec3,
    count: u32,
}
#[derive(Default)]
pub(super) struct Trace {
    pub series: VecDeque<Point>,
    pose: Pose,
    last: Option<Instant>,
    resumed_at: Option<Instant>,
    requested: Option<Instant>,
    average: Option<Average>,
    pub status: Calibration,
    pub output_initial: bool,
    bias: Vec3,
}
impl Trace {
    pub fn pose(&self) -> Quat {
        self.pose.relative()
    }
    pub fn recently_resumed(&self, now: Instant) -> bool {
        self.resumed_at.is_some_and(|at| {
            now >= at && now.saturating_duration_since(at) < Duration::from_secs(4)
        })
    }
    pub fn center(&mut self) {
        self.pose.reference = self.pose.q.conjugate();
        self.pose.steady = 0.;
    }
    pub fn calibrate(&mut self, now: Instant) {
        self.average = None;
        self.status = Calibration::Measuring;
        self.requested = Some(now);
    }
    fn end_calibration(&mut self, state: Calibration) {
        self.average = None;
        self.requested = None;
        self.status = state;
    }
    fn measure(&mut self, s: Axes, at: Instant, gap: bool) {
        let Some(requested) = self.requested else {
            return;
        };
        if at < requested {
            return;
        }
        let a = self.average.get_or_insert(Average {
            begin: at,
            origin: s,
            sum: Vec3::ZERO,
            count: 0,
        });
        if gap && a.count > 0 {
            self.end_calibration(Calibration::Missing);
            return;
        }
        if s.gyro.length() > 8.0
            || !(0.2..=1.6).contains(&s.accel.length())
            || (s.accel - a.origin.accel).length() > 0.09
            || (s.gyro - a.origin.gyro).length() > 3.
        {
            self.end_calibration(Calibration::Moved);
            return;
        }
        a.sum += s.gyro;
        a.count += 1;
        if at.saturating_duration_since(a.begin) >= Duration::from_secs(2) && a.count >= 40 {
            self.bias = a.sum / a.count as f32;
            self.end_calibration(Calibration::Done);
            self.pose = Pose::default();
            self.series.clear();
        }
    }
    pub fn push(&mut self, p: Packet, auto: bool) {
        self.ingest(p, auto, None);
    }
    pub fn push_output(&mut self, p: Packet, model: i32, auto: bool) {
        self.ingest(p, auto, Some(model));
    }
    fn ingest(&mut self, p: Packet, auto: bool, output: Option<i32>) {
        if self.last.is_some_and(|t| p.at < t) {
            return;
        }
        let span = self.last.map(|t| p.at.saturating_duration_since(t));
        let interrupted = span.is_some_and(|t| t > GAP);
        if interrupted && !self.output_initial {
            self.resumed_at = Some(p.at);
        }
        let gap = span.is_none() || interrupted;
        // Before the first sensor update the virtual Sony endpoints emit
        // exactly [0, 0, 0, 0, 0, -8192]. Keep the readings on the chart, but
        // don't infer gravity or bias from this prefix. Once live, that same
        // vector is valid motion until the next capture or report gap.
        let waiting = self.output_initial;
        let sony_output = matches!(output, Some(2 | 4 | 5));
        self.output_initial = (gap || waiting)
            && sony_output
            && p.count == 1
            && p.points[0].gyro == Vec3::ZERO
            && p.points[0].accel == -Vec3::Z;
        let gap = gap || (waiting && !self.output_initial);
        if gap {
            self.pose = Pose::default();
        }
        if self.output_initial && self.status == Calibration::Measuring {
            self.end_calibration(Calibration::Missing);
        }
        let host = span.filter(|_| !gap).map_or(0., |d| d.as_secs_f32());
        // The first single sample defines the new pose. Its dt may refer
        // to a previous capture, the WinUSB wall-clock fallback or a wrapped
        // device counter. Never integrate that time on any source. Keep the
        // sensor clock for Nintendo reports containing several subframes.
        let seconds = if gap && p.count == 1 {
            0.
        } else {
            p.dt.filter(|t| t.is_finite() && *t > 0. && *t <= 0.050)
                .unwrap_or(host)
        };
        // Space the three Nintendo readings over the measured host interval.
        // Use sensor time, where available, for angular integration only.
        let count = p.count.clamp(1, p.points.len());
        for (i, mut axes) in p.points.into_iter().take(count).enumerate() {
            let at =
                p.at.checked_sub(Duration::from_secs_f32(
                    host * (count - i - 1) as f32 / count as f32,
                ))
                .unwrap_or(p.at);
            if !self.output_initial {
                self.measure(axes, at, gap && i == 0);
                axes.gyro = axes.gyro - self.bias;
                self.pose.push(axes, seconds / count as f32, auto);
            }
            if self.series.len() == CAP {
                self.series.pop_front();
            }
            self.series.push_back(Point {
                at,
                axes,
                start: (gap && i == 0) || self.series.is_empty(),
                end_of_report: i + 1 == count,
            });
        }
        self.last = Some(p.at);
        self.evict(p.at);
    }
    fn evict(&mut self, now: Instant) {
        while self
            .series
            .front()
            .is_some_and(|s| now.saturating_duration_since(s.at) > RETAIN)
        {
            self.series.pop_front();
        }
    }
    pub fn tick(&mut self, now: Instant) {
        self.evict(now);
        if self
            .requested
            .is_some_and(|start| now.saturating_duration_since(start) > Duration::from_secs(4))
        {
            self.end_calibration(Calibration::Missing);
        }
    }
    pub fn latest(&self, now: Instant) -> Option<Axes> {
        self.series
            .back()
            .filter(|s| now.saturating_duration_since(s.at) < Duration::from_millis(500))
            .map(|s| s.axes)
    }
    pub fn rate(&self, now: Instant) -> Option<u32> {
        self.latest(now)?;
        let mut reports = self
            .series
            .iter()
            .rev()
            .take_while(|s| now.saturating_duration_since(s.at) <= Duration::from_secs(1))
            .filter(|s| s.end_of_report);
        let end = reports.next()?.at;
        let mut first = end;
        let mut n = 0;
        for p in reports {
            first = p.at;
            n += 1;
        }
        let seconds = end.saturating_duration_since(first).as_secs_f32();
        (seconds >= 0.25).then(|| (n as f32 / seconds).round() as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn input(at: Instant, gyro: Vec3, accel: Vec3) -> Packet {
        Packet {
            at,
            points: [Axes { gyro, accel }; 3],
            dt: None,
            count: 1,
        }
    }
    #[test]
    fn sony_output_prefix_stays_visible_without_defining_gravity_or_bias() {
        for model in [2, 4, 5] {
            let mut tr = Trace::default();
            let start = Instant::now();
            tr.calibrate(start);
            for i in 0..=250 {
                let at = start + Duration::from_millis(i * 10);
                tr.push_output(input(at, Vec3::ZERO, -Vec3::Z), model, true);
                assert!(tr.output_initial);
                assert_eq!(tr.latest(at).unwrap().accel, -Vec3::Z);
                assert_eq!(tr.pose(), Quat::IDENTITY);
                assert!(!tr.pose.ready);
            }
            assert_eq!(tr.status, Calibration::Missing);
            assert_eq!(tr.series.len(), 251);
            assert_eq!(tr.rate(start + Duration::from_millis(2500)), Some(100));
        }
    }
    #[test]
    fn first_real_output_pose_matches_a_fresh_capture_with_or_without_auto() {
        for auto in [false, true] {
            let mut tr = Trace::default();
            let mut raw = Trace::default();
            let t = Instant::now();
            tr.push_output(input(t, Vec3::ZERO, -Vec3::Z), 2, auto);
            for i in 1..=3000 {
                let at = t + Duration::from_millis(i);
                let mut p = input(at, UP * 12., UP * 0.49);
                raw.push(p, auto);
                if i == 1 {
                    // The decoder has a previous timestamp, the pose does not.
                    p.dt = Some(0.048);
                }
                tr.push_output(p, 2, auto);
                assert!(!tr.output_initial);
                assert_eq!(tr.series.back().unwrap().start, i == 1);
                assert_eq!(tr.pose(), raw.pose());
            }
        }
    }
    #[test]
    fn exact_startup_vector_is_valid_on_other_routes_and_after_live_output() {
        let t = Instant::now();
        let first = input(t, Vec3::ZERO, -Vec3::Z);
        let mut raw = Trace::default();
        raw.push(first, false);
        assert!((raw.pose() * (-Vec3::Z) - UP).length() < 0.001);
        for model in [3, 6] {
            let mut tr = Trace::default();
            tr.push_output(first, model, false);
            assert!(!tr.output_initial);
            assert_eq!(tr.pose(), raw.pose());
        }
        for (gyro, accel) in [(UP / 16., -Vec3::Z), (Vec3::ZERO, -Vec3::Z + UP / 8192.)] {
            let mut tr = Trace::default();
            tr.push_output(input(t, gyro, accel), 2, false);
            assert!(!tr.output_initial);
            assert!(tr.pose.ready);
            tr.push_output(
                input(t + Duration::from_millis(1), Vec3::ZERO, -Vec3::Z),
                2,
                false,
            );
            assert!(!tr.output_initial);
            assert!(!tr.series.back().unwrap().start);
            assert_eq!(tr.series.len(), 2);
        }
    }
    #[test]
    fn switch_output_keeps_all_subframes_and_the_original_clock() {
        for model in [3, 6] {
            let mut output = Trace::default();
            let mut raw = Trace::default();
            let mut p = input(Instant::now(), UP * 30., -Vec3::Z);
            p.count = if model == 6 { 3 } else { 1 };
            p.dt = Some(0.012);
            raw.push(p, false);
            output.push_output(p, model, false);
            assert_eq!(output.pose(), raw.pose());
            assert_eq!(output.series.len(), p.count);
            assert!(!output.output_initial);
        }
    }
    #[test]
    fn new_report_gap_rearms_initial_check_and_late_samples_cannot_end_it() {
        let t = Instant::now();
        let mut tr = Trace::default();
        tr.push_output(input(t, UP, UP), 4, true);
        tr.calibrate(t);
        let after = t + GAP + Duration::from_millis(1);
        tr.push_output(input(after, Vec3::ZERO, -Vec3::Z), 4, true);
        tr.push_output(input(t, UP, UP), 4, true);
        assert!(tr.output_initial);
        assert_eq!(tr.series.len(), 2);
        assert_eq!(tr.status, Calibration::Missing);
        tr.push_output(
            input(after + Duration::from_millis(1), Vec3::ZERO, UP),
            4,
            true,
        );
        assert!(!tr.output_initial);
        assert!(tr.series.back().unwrap().start);
        assert_eq!(tr.pose(), Quat::IDENTITY);
    }
    #[test]
    fn pre_capture_time_and_windows_fallback_are_not_rotation() {
        let start = Instant::now();
        for output in [None, Some(2), Some(3), Some(4), Some(5)] {
            for auto in [true, false] {
                let mut tr = Trace::default();
                let mut p = input(start, UP * 100., UP);
                p.dt = Some(0.004);
                tr.ingest(p, auto, output);
                assert_eq!(tr.pose(), Quat::IDENTITY);
                assert!(!tr.recently_resumed(start));
                p.at += Duration::from_millis(4);
                tr.ingest(p, auto, output);
                assert!(((tr.pose() * Vec3::Z).x - 0.4f32.to_radians().sin()).abs() < 0.00001);
                p.at += Duration::from_micros(141410);
                p.dt = Some(0.050);
                tr.ingest(p, auto, output);
                assert_eq!(tr.pose(), Quat::IDENTITY);
                assert!(tr.series.back().unwrap().start);
                assert_eq!(tr.latest(p.at).unwrap().gyro, UP * 100.);
                assert!(tr.recently_resumed(p.at));
                assert!(!tr.recently_resumed(p.at + Duration::from_secs(4)));
            }
        }
    }
    #[test]
    fn wrapped_counter_on_a_gap_does_not_add_rotation_or_reset_bias() {
        let t = Instant::now();
        let mut tr = Trace {
            bias: UP,
            ..Trace::default()
        };
        tr.push(input(t, UP, UP), false);
        let mut p = input(t + Duration::from_millis(375), UP * 361., UP);
        p.dt = Some(0.025472);
        tr.push(p, false);
        assert_eq!(tr.pose(), Quat::IDENTITY);
        assert_eq!(tr.latest(p.at).unwrap().gyro, UP * 360.);
        let resume = p.at;
        p.at += GAP;
        p.dt = Some(0.004);
        tr.push(p, false);
        assert!(!tr.series.back().unwrap().start);
        assert_eq!(tr.resumed_at, Some(resume));
        assert!((tr.pose() * Vec3::Z).x > 0.02);
        assert!(!Trace::default().recently_resumed(p.at));
    }
    #[test]
    fn sony_prefix_and_late_frames_do_not_raise_false_interruption_notices() {
        let t = Instant::now();
        let mut tr = Trace::default();
        tr.push_output(input(t, Vec3::ZERO, -Vec3::Z), 2, false);
        let at = t + Duration::from_secs(1);
        tr.push_output(input(at, UP, UP), 2, false);
        tr.push_output(input(t, UP, UP), 2, false);
        assert!(!tr.recently_resumed(at));
        assert_eq!(tr.series.len(), 2);
        let after = at + GAP + Duration::from_micros(1);
        tr.push_output(input(after, UP, UP), 2, false);
        assert!(tr.recently_resumed(after));
        assert!(!tr.recently_resumed(after + Duration::from_secs(5)));
    }
    #[test]
    fn first_multi_sample_report_preserves_its_sensor_interval() {
        let mut tr = Trace::default();
        let mut p = input(Instant::now(), UP * 100., UP);
        p.dt = Some(0.012);
        p.count = 3;
        tr.push_output(p, 6, false);
        assert_eq!(tr.series.len(), 3);
        assert!(((tr.pose() * Vec3::Z).x - 1.2f32.to_radians().sin()).abs() < 0.00001);
    }
    #[test]
    fn host_rate_is_report_rate_even_for_batched_samples() {
        let mut trace = Trace::default();
        let start = Instant::now();
        for i in 0..=100 {
            let mut p = input(start + Duration::from_millis(i * 10), Vec3::ZERO, UP);
            p.count = 3;
            trace.push(p, true);
        }
        assert_eq!(trace.series.len(), 303);
        assert_eq!(trace.rate(start + Duration::from_secs(1)), Some(100));
        assert!(trace.rate(start + Duration::from_secs(2)).is_none());
        assert!(trace.latest(start + Duration::from_secs(2)).is_none());
        trace.tick(start + Duration::from_secs(14));
        assert!(trace.series.is_empty());
    }
    #[test]
    fn integrates_one_turn_and_recenters_without_touching_signals() {
        let mut tr = Trace::default();
        let start = Instant::now();
        for i in 0..=1000 {
            tr.push(input(start + Duration::from_millis(i), UP * 90., UP), false);
        }
        let fwd = tr.pose() * Vec3::Z;
        assert!((fwd.x - 1.).abs() < 0.001);
        tr.center();
        assert!((tr.pose() * Vec3::Z - Vec3::Z).length() < 0.001);
        assert_eq!(tr.series.back().unwrap().axes.gyro.y, 90.);
        tr.push(input(start + Duration::from_secs(2), UP * 90., UP), true);
        assert!(tr.series.back().unwrap().start);
        assert_eq!(tr.pose(), Quat::IDENTITY);
    }
    #[test]
    fn bias_is_local_and_requires_two_contiguous_still_seconds() {
        let mut tr = Trace::default();
        let t = Instant::now();
        tr.calibrate(t);
        for i in 0..=201 {
            tr.push(input(t + Duration::from_millis(i * 10), UP * 1.5, UP), true);
        }
        assert_eq!(tr.status, Calibration::Done);
        assert!(tr.series.back().unwrap().axes.gyro.length() < 0.01);
        let t = t + Duration::from_millis(2020);
        tr.calibrate(t);
        tr.push(input(t, UP * 25., UP), true);
        assert_eq!(tr.status, Calibration::Moved);
        assert_eq!(tr.bias.y, 1.5);
        tr.calibrate(t);
        tr.tick(t + Duration::from_secs(5));
        assert_eq!(tr.status, Calibration::Missing);
        assert_eq!(Trace::default().bias, Vec3::ZERO);
    }
    #[test]
    fn stationary_half_g_corrects_pose_without_rescaling_the_measured_trace() {
        let start = Instant::now();
        let mut raw = Trace::default();
        let mut auto = Trace::default();
        for i in 0..=10_000 {
            let p = input(start + Duration::from_millis(i), UP * 0.9, UP * 0.49);
            raw.push(p, false);
            auto.push(p, true);
        }
        assert_eq!(auto.series.back().unwrap().axes.accel, UP * 0.49);
        assert_eq!(auto.series.back().unwrap().axes.gyro, UP * 0.9);
        assert!((raw.pose() * Vec3::Z).x > 0.13);
        assert!((auto.pose() * Vec3::Z).x < 0.025);
    }
    #[test]
    fn bounded_even_at_excessive_rates_and_inverted_gravity() {
        let mut tr = Trace::default();
        let t = Instant::now();
        for i in 0..=CAP {
            tr.push(
                input(t + Duration::from_micros(i as u64), Vec3::ZERO, -UP),
                true,
            );
        }
        assert_eq!(tr.series.len(), CAP);
        assert!((tr.pose() * (-UP) - UP).length() < 0.001);
    }
}

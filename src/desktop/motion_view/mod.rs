//! Opt-in controller motion oscilloscope. Nothing is opened by navigation.
//! Stop keeps the rasterized frame for inspection but drops the session.
mod layout;
mod plot;
mod pose;
mod trace;

use super::{Desk, Studio};
use crate::hid::motion::{Capture, Notice, Source};
use crate::i18n::tr;
use crate::motion_ms::math::Quat;
use slint::{ComponentHandle, Image, ModelRc, SharedString, Timer, TimerMode};
use std::{
    cell::RefCell,
    rc::Weak,
    time::{Duration, Instant},
};
use trace::{Calibration, Trace};

pub(super) const PAGE: i32 = 6;
const TEXTS: usize = 21;
type Labels = [String; TEXTS];

#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct Sizes {
    gyro: (i32, i32),
    accel: (i32, i32),
    pose: (i32, i32),
}

#[derive(Default)]
struct Live {
    timer: Timer,
    pending_open: Timer,
    capture: Capture,
    trace: Trace,
    generation: u64,
    bias_generation: u64,
    mesh: Option<(bool, pose::Mesh)>,
    replay: bool,
    ready: bool,
    reset_at: Option<Instant>,
}
pub(super) struct Monitor {
    live: Option<Box<Live>>,
    source: Source,
    seconds: i32,
    view: usize,
    auto: bool,
    frozen: bool,
    invalid: bool,
    sizes: Sizes,
    labels: Labels,
    pose: Quat,
    ns: bool,
    last_pose: Option<(Quat, usize, bool, (i32, i32))>,
}

impl Default for Monitor {
    fn default() -> Self {
        Self {
            live: None,
            source: Source::Physical,
            seconds: 3,
            view: 0,
            auto: true,
            frozen: false,
            invalid: true,
            sizes: Sizes::default(),
            labels: Default::default(),
            pose: Quat::IDENTITY,
            ns: false,
            last_pose: None,
        }
    }
}

impl Desk {
    pub(crate) fn leave_motion(&mut self, u: &Studio) {
        if self.scope.take().is_some() {
            u.set_scope_gyro(Image::default());
            u.set_scope_accel(Image::default());
            u.set_scope_pose(Image::default());
            u.set_scope_text(ModelRc::default());
        }
    }
    pub(crate) fn motion_running(&self) -> bool {
        self.scope.as_ref().is_some_and(|s| s.live.is_some())
    }
    // Called only by the explicit render smoke test. The timer never polls
    // hardware during the fixture and the UI identifies the test recording.
    pub(crate) fn motion_fixture(&mut self, u: &Studio) {
        use crate::hid::motion::{Axes, Packet};
        use crate::motion_ms::math::Vec3;
        let Some(m) = &mut self.scope else {
            return;
        };
        let Some(l) = &mut m.live else {
            return;
        };
        l.timer.stop();
        l.replay = true;
        l.ready = true;
        l.capture.notice = Notice::Live;
        l.capture.model = 4;
        let now = Instant::now();
        for i in 0..=3000 {
            let t = i as f32 / 1000.;
            let wave = |delay: f32, amp: f32| {
                ((t - delay) * amp).sin() * (-((t - delay) * 3.8).powi(2)).exp()
            };
            let pitch = wave(0.82, 10.);
            let yaw = wave(1.77, 14.);
            let roll = wave(2.61, 18.);
            let a = Axes {
                gyro: Vec3::new(
                    217. * pitch + 12. * roll,
                    131. * yaw - 21. * roll,
                    46. * pitch - 157. * roll + 47. * yaw,
                ),
                accel: Vec3::new(
                    0.55 * yaw - 0.31 * roll,
                    0.97 - 0.43 * pitch + 0.2 * yaw,
                    0.87 * pitch + 0.32 * roll,
                ),
            };
            l.trace.push(
                Packet {
                    at: now - Duration::from_millis(3000 - i),
                    points: [a; 3],
                    count: 1,
                    dt: Some(0.001),
                },
                true,
            );
        }
        m.redraw(u, now, true);
    }
}

fn send_labels(u: &Studio, labels: &Labels) {
    let text = labels.each_ref().map(|v| SharedString::from(v.as_str()));
    u.set_scope_text(ModelRc::from(text.as_slice()));
}
fn title(l: &Live, now: Instant) -> String {
    let cap = &l.capture;
    let state = if l.replay {
        "测试回放"
    } else if cap.notice == Notice::Live && l.trace.output_initial {
        "读数与虚拟手柄初始值相同，等待变化"
    } else if cap.notice == Notice::Live
        && matches!(l.trace.status, Calibration::Idle | Calibration::Done)
        && l.trace.recently_resumed(now)
    {
        "采样已恢复，姿态已重置"
    } else {
        match l.trace.status {
            Calibration::Measuring => "请平放手柄，保持静止 2 秒",
            Calibration::Missing => "校准已取消，未收到连续数据",
            Calibration::Moved => "检测到移动，请平放后重新校准",
            Calibration::Done if cap.notice == Notice::Live => "零偏已校准，仅用于本次检测",
            _ => match cap.notice {
                Notice::Searching => "正在等待体感报告…",
                Notice::NoPad => "等待连接支持体感的实体手柄",
                Notice::Unsupported => "当前手柄接口不提供体感数据",
                Notice::NoRelay => "中转手柄未连接，请先开启屏蔽模式",
                Notice::NoOutput => "未找到可读取的虚拟输出手柄",
                Notice::Ambiguous => "检测到多个同型号输出，无法区分",
                Notice::Unavailable => "暂时无法读取手柄，正在重试…",
                Notice::Quiet => "未收到体感数据，请检查连接或手柄模式",
                Notice::Live => "正在采样",
            },
        }
    };
    let label = tr(state);
    let name = crate::pads::model_name(cap.model);
    if name.is_empty() {
        label
    } else if cap.devices > 1 {
        format!(
            "{} / {}  ·  {name}  ·  {label}",
            cap.index() + 1,
            cap.devices
        )
    } else {
        format!("{name}  ·  {label}")
    }
}
fn format_value(v: f32, precision: usize) -> String {
    let n = if v.abs() < (if precision == 2 { 0.005 } else { 0.0005 }) {
        0.
    } else {
        v
    };
    format!("{n:.precision$}")
}
fn ticks(text: &mut Labels, index: usize, limit: f32) {
    for i in 0..5 {
        let v = limit * (2. - i as f32) * 0.5;
        text[i + index] = if v.fract() == 0. {
            format!("{v:.0}")
        } else {
            format!("{v:.3}").trim_end_matches('0').to_owned()
        };
    }
}
impl Live {
    /// All selections within one event-loop turn share one pending open.
    /// An existing bridge can send its first sample during that turn.
    fn prime_source(&mut self, source: Source, u: &Studio, owner: Weak<RefCell<Desk>>) {
        self.pending_open.stop();
        if self.capture.subscribe_bridge(source) {
            return;
        }
        let window = u.as_weak();
        self.pending_open
            .start(TimerMode::SingleShot, Duration::ZERO, move || {
                let (Some(u), Some(desk)) = (window.upgrade(), owner.upgrade()) else {
                    return;
                };
                if u.get_page() != PAGE || !u.window().is_visible() || u.window().is_minimized() {
                    return;
                }
                if let Ok(mut d) = desk.try_borrow_mut()
                    && let Some(m) = &mut d.scope
                    && let Some(l) = &mut m.live
                    && !l.replay
                {
                    l.capture.prime(m.source, u.get_virtual_model());
                }
            });
    }
}

impl Monitor {
    fn begin(&mut self, u: &Studio, owner: Weak<RefCell<Desk>>) {
        let live = self.live.insert(Box::default());
        live.prime_source(self.source, u, owner.clone());
        let window = u.as_weak();
        live.timer
            .start(TimerMode::Repeated, Duration::from_millis(33), move || {
                let (Some(u), Some(desk)) = (window.upgrade(), owner.upgrade()) else {
                    return;
                };
                let Ok(mut d) = desk.try_borrow_mut() else {
                    return;
                };
                if u.get_page() != PAGE {
                    d.leave_motion(&u);
                    return;
                }
                if let Some(m) = &mut d.scope {
                    if u.window().is_minimized() || !u.window().is_visible() {
                        m.stop(&u);
                        d.last.clear();
                    } else if m.tick(&u, Instant::now()) {
                        d.last.clear();
                    }
                }
            });
        self.frozen = false;
    }
    pub(super) fn stop(&mut self, u: &Studio) {
        if let Some(l) = self.live.take() {
            l.timer.stop();
            self.frozen = !l.trace.series.is_empty();
            if self.frozen {
                self.labels[0] = tr("采样已停止，已保留最后一帧");
                send_labels(u, &self.labels);
            }
            self.invalid = true;
        }
    }
    pub(super) fn action(&mut self, u: &Studio, id: &str, owner: Weak<RefCell<Desk>>) {
        match id {
            "start" if self.live.is_none() => self.begin(u, owner),
            "stop" => self.stop(u),
            "relay" if !crate::hid::mapped::source_bridge() => return,
            "physical" | "relay" | "output" => {
                let src = match id {
                    "relay" => Source::Relay,
                    "output" => Source::Output,
                    _ => Source::Physical,
                };
                if self.source == src {
                    return;
                }
                self.source = src;
                self.frozen = false;
                if let Some(l) = &mut self.live {
                    l.capture = Capture::default();
                    l.prime_source(self.source, u, owner);
                    l.ready = false;
                    l.trace = Trace::default();
                    l.generation = 0;
                }
            }
            "next" => {
                if let Some(l) = &mut self.live {
                    l.capture.next_device();
                    l.prime_source(self.source, u, owner);
                    l.ready = false;
                    l.trace = Trace::default();
                }
            }
            "reset" => {
                self.frozen = false;
                if let Some(l) = &mut self.live {
                    l.ready = false;
                    l.reset_at = Some(Instant::now());
                    l.trace = Trace::default();
                }
            }
            "calibrate" => {
                if let Some(l) = &mut self.live
                    && l.ready
                {
                    l.ready = false;
                    l.trace.calibrate(Instant::now());
                }
            }
            "center" => {
                if let Some(l) = &mut self.live {
                    l.trace.center();
                }
            }
            "auto" => self.auto = !self.auto,
            "3" | "6" | "12" if !self.frozen => self.seconds = id.parse().unwrap_or(3),
            "front" => self.view = 0,
            "top" => self.view = 1,
            "side" => self.view = 2,
            _ => return,
        }
        self.invalid = true;
    }

    fn tick(&mut self, u: &Studio, now: Instant) -> bool {
        let Some(l) = &mut self.live else {
            return false;
        };
        if l.replay {
            return false;
        }
        // Never subtract the former preview-only zero a second time after
        // changing the real output bias. The physical tap is unaffected.
        let bias_generation = crate::motion_ms::bias_generation();
        if self.source != Source::Physical && l.bias_generation != bias_generation {
            if l.bias_generation != 0 || !l.trace.series.is_empty() {
                l.trace = Trace::default();
                l.reset_at = Some(now);
                self.invalid = true;
            }
            l.bias_generation = bias_generation;
        }
        let multiple = l.capture.devices > 1;
        let old_generation = l.generation;
        let old_state = l.capture.notice;
        let previous = l.trace.status;
        let had_series = !l.trace.series.is_empty();
        let output = u.get_virtual_model();
        let virtual_output = self.source == Source::Output;
        l.capture.poll(self.source, output, now, |generation, p| {
            if generation != l.generation {
                l.generation = generation;
                l.trace = Trace::default();
            }
            if l.reset_at.is_none_or(|t| p.at >= t) {
                if virtual_output {
                    l.trace.push_output(p, output, self.auto);
                } else {
                    l.trace.push(p, self.auto);
                }
            }
        });
        if l.generation != l.capture.generation {
            l.generation = l.capture.generation;
            l.trace = Trace::default();
        }
        l.trace.tick(now);
        let ready = !l.trace.output_initial
            && l.trace.latest(now).is_some()
            && l.trace.status != Calibration::Measuring;
        let layout = multiple != (l.capture.devices > 1) || ready != l.ready;
        l.ready = ready;
        if layout
            || had_series
            || !l.trace.series.is_empty()
            || old_state != l.capture.notice
            || old_generation != l.generation
            || l.trace.status != previous
            || self.invalid
        {
            self.redraw(u, now, false);
        }
        layout
    }

    fn redraw(&mut self, u: &Studio, now: Instant, force: bool) {
        self.invalid = false;
        if !self.frozen {
            let mut text = Labels::default();
            for label in &mut text[2..=8] {
                *label = "—".into();
            }
            let empty = Trace::default();
            let trace = self.live.as_ref().map_or(&empty, |l| &l.trace);
            let data = trace.latest(now);
            self.ns = false;
            if let Some(l) = self.live.as_ref() {
                text[0] = title(l, now);
                self.ns = matches!(l.capture.model, 3 | 6);
                if let Some(rate) = trace.rate(now) {
                    text[2] = rate.to_string();
                }
                if let Some(a) = data {
                    for (i, val) in [a.gyro.x, a.gyro.y, a.gyro.z].into_iter().enumerate() {
                        text[i + 3] = format_value(val, 2);
                    }
                    for (i, val) in [a.accel.x, a.accel.y, a.accel.z].into_iter().enumerate() {
                        text[i + 6] = format_value(val, 3);
                    }
                    text[19] = if l.capture.lost > 0 {
                        format!("{} {}", tr("预览丢包"), l.capture.lost)
                    } else {
                        tr("最近 1 秒")
                    };
                } else {
                    text[1] = tr("等待体感数据");
                    text[20] = text[1].clone();
                }
            } else {
                text[0] = tr("默认关闭，离开页面或最小化时停止采样");
                text[1] = tr("点击「开始采样」查看实时波形");
                text[20] = tr("等待采样");
            }
            // Explain an absent sensor without faking data or starting a capture.
            if data.is_none() && self.source == Source::Output {
                let active = u.get_virtual_model();
                if active == 1 || (active == 0 && !u.get_game_mode() && super::selected_output(u) == 1) {
                    text[1] = tr("虚拟 Xbox 360 没有六轴传感器");
                    text[20] = tr("不支持体感");
                } else if active == 0 && u.get_game_mode() {
                    text[1] = tr("游戏模式使用实体手柄，请选择实体手柄");
                    text[20] = tr("未启用虚拟输出");
                }
            }
            self.pose = if data.is_some() {
                trace.pose()
            } else {
                Quat::IDENTITY
            };
            let (gyro, scale_g) =
                plot::draw(trace, now, self.seconds as f32, self.sizes.gyro, true);
            let (accel, scale_a) =
                plot::draw(trace, now, self.seconds as f32, self.sizes.accel, false);
            u.set_scope_gyro(gyro);
            u.set_scope_accel(accel);
            ticks(&mut text, 9, scale_g);
            ticks(&mut text, 14, scale_a);
            if self.labels != text || force {
                self.labels = text;
                send_labels(u, &self.labels);
            }
        }
        let stamp = (self.pose, self.view, self.ns, self.sizes.pose);
        let changed = self.last_pose.is_none_or(|(q, v, n, z)| {
            let d = q.x * self.pose.x + q.y * self.pose.y + q.z * self.pose.z + q.w * self.pose.w;
            v != self.view || n != self.ns || z != self.sizes.pose || d.abs() < 0.999999
        });
        if changed {
            let img = if let Some(l) = &mut self.live {
                if l.mesh.as_ref().is_some_and(|(ns, _)| *ns != self.ns) {
                    l.mesh = None;
                }
                let model = l
                    .mesh
                    .get_or_insert_with(|| (self.ns, pose::Mesh::new(self.ns)));
                model.1.render(self.pose, self.view, self.sizes.pose)
            } else {
                pose::Mesh::new(self.ns).render(self.pose, self.view, self.sizes.pose)
            };
            u.set_scope_pose(img);
            self.last_pose = Some(stamp);
        }
    }
}

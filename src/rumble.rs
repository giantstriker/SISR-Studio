mod physical;
mod readiness;

use crate::{
    desktop, engine,
    pads::Pads,
    signal_row::{Buttons, physical_buttons, source},
    ui::Studio,
};
use slint::Model;
use std::{
    cell::{Cell, RefCell},
    time::{Duration, Instant},
};
#[derive(Clone, Copy)]
pub struct Settings {
    pub game: bool,
    pub sets: bool,
    pub buttons: bool,
    pub left: u16,
    pub right: u16,
}
pub const MAX_GAIN: u16 = 800;
fn parse(v: &serde_json::Value) -> Settings {
    let gain = |k: &str| v[k].as_u64().unwrap_or(100).min(u64::from(MAX_GAIN)) as u16;
    Settings {
        game: v["game"].as_bool().unwrap_or(true),
        sets: v["sets"].as_bool().unwrap_or(true),
        buttons: v["buttons"].as_bool().unwrap_or(false),
        left: gain("left"),
        right: gain("right"),
    }
}
thread_local! {
 static CFG:Cell<Settings>=Cell::new(parse(&desktop::prefs()["Rumble"]));
 static TEST: Cell<Option<readiness::Request>> = const { Cell::new(None) };
 static STATUS:RefCell<String>=RefCell::new("等待实体手柄".into());
}
pub fn settings() -> Settings {
    CFG.get()
}
pub fn save(c: Settings) -> Result<(), String> {
    desktop::save_rumble(
        serde_json::json!({"game":c.game,"sets":c.sets,"buttons":c.buttons,"left":c.left,"right":c.right}),
    )?;
    CFG.set(c);
    Ok(())
}
pub fn test(w: &Studio, button: u8) {
    TEST.set(Some(readiness::Request {
        at: Instant::now(),
        button,
        model: (!w.get_game_mode()).then(|| crate::ps::active(w.get_mode())),
    }));
}
pub fn status() -> String {
    STATUS.with(|s| s.borrow().clone())
}
fn report(s: &str) {
    STATUS.with(|v| {
        if v.borrow().as_str() != s {
            v.replace(s.into());
        }
    })
}
type Pair = (u16, u16);
fn mix(c: Settings, game: u64, cue: Pair) -> Pair {
    let scale = |a: u16, g: u16| ((a as u32 * g as u32 + 50) / 100).min(65535) as u16;
    let game = if c.game { game } else { 0 };
    (
        scale((game as u8 as u16 * 257).max(cue.0), c.left),
        scale(((game >> 8) as u8 as u16 * 257).max(cue.1), c.right),
    )
}
#[derive(Debug, PartialEq)]
enum TestPlan {
    Physical(Pair),
    Virtual((u8, u8)),
}

fn test_plan(native: bool, active: bool, c: Settings, brand: u8) -> Result<TestPlan, &'static str> {
    let pattern: (u8, u8) = match brand {
        1 => (130, 0),
        2 => (0, 102),
        _ => (130, 102),
    };
    if !native && !active {
        return Err("请在全局模式启动虚拟输出并开启游戏振动");
    }
    let pair = mix(c, 0, (u16::from(pattern.0) * 257, u16::from(pattern.1) * 257));
    if pair == (0, 0) {
        return Err("测试马达强度为零，请调高强度");
    }
    Ok(if native {
        TestPlan::Physical(pair)
    } else {
        // The unscaled pattern must come back through the engine. Apply
        // user gain once, on delivery to the physical device.
        TestPlan::Virtual(pattern)
    })
}

struct Probe {
    start: Instant,
    baseline: u64,
    pattern: (u8, u8),
    done: std::sync::mpsc::Receiver<Result<(), &'static str>>,
    stopped: bool,
    stop_write: Option<u64>,
    stop_confirmed: bool,
    returned: bool,
    signal: std::sync::Arc<std::sync::atomic::AtomicBool>,
    written: bool,
    rejected: bool,
    writes: Vec<u64>,
}
impl Probe {
    fn matches(&self, packet: u64) -> bool {
        packet >> 16 > self.baseline
            && (packet as u8).abs_diff(self.pattern.0) <= 2
            && ((packet >> 8) as u8).abs_diff(self.pattern.1) <= 2
    }

    // Direct writes complete synchronously. A successful API call only
    // confirms submission, not that the user felt the motors.
    fn direct_write(&mut self, packet: u64) {
        if self.returned && self.matches(packet) {
            self.written = true;
        }
    }

    fn track(&mut self, seq: u64, packet: u64) {
        // An earlier pulse may still be writing when the 120 ms refresh is
        // submitted. Only a completion belonging to this probe can confirm it.
        if !self.written && self.matches(packet) {
            self.writes.push(seq);
        }
    }

    fn needs_stop(&self, packet: u64) -> bool {
        self.returned && !self.stop_confirmed && self.stop_write.is_none()
            && packet >> 16 > self.baseline && packet & 0xffff == 0
    }

    fn track_stop(&mut self, seq: Option<u64>, packet: u64) {
        // A locally generated zero, an old idle sample or an orphan stop
        // cannot complete a virtual feedback test.
        if self.needs_stop(packet) {
            self.stop_write = seq;
            self.stop_confirmed = seq.is_none();
        }
    }

    fn complete(&self) -> bool {
        self.returned && self.stopped && self.written && self.stop_confirmed
    }

    fn check_writes(&mut self, written: impl Fn(u64) -> Option<bool>) {
        if let Some(seq) = self.stop_write
            && written(seq) == Some(true) {
            self.stop_confirmed = true;
            self.stop_write = None;
        }
        for &seq in &self.writes {
            match written(seq) {
                Some(true) => { self.written = true; break; }
                Some(false) => self.rejected = true,
                None => {}
            }
        }
        if self.written { self.writes.clear(); }
    }

    fn timeout(&self) -> &'static str {
        if !self.returned {
            "未收到匹配的虚拟手柄反馈"
        } else if self.written {
            "已写入实体手柄，停振未确认"
        } else if self.rejected {
            "已收到振动，实体手柄写入失败"
        } else if self.writes.is_empty() {
            "没有可用的实体手柄振动通道"
        } else {
            "实体手柄写入未确认"
        }
    }
}
// Output refreshes can replace an older queued pulse before it reaches a
// rate-limited controller. Check the actual nonzero submissions in this
// window. An unrelated receipt (in particular, a stop) cannot satisfy it.
#[derive(Default)]
struct PendingWrites {
    start: Option<Instant>,
    ids: std::collections::VecDeque<u64>,
}

impl PendingWrites {
    fn clear(&mut self) {
        self.start = None;
        self.ids.clear();
    }

    fn push(&mut self, seq: u64, now: Instant) {
        self.start.get_or_insert(now);
        if self.ids.len() == 16 { self.ids.pop_front(); }
        self.ids.push_back(seq);
    }

    fn poll(&mut self, now: Instant, written: impl Fn(u64) -> Option<bool>) -> Option<&'static str> {
        let start = self.start?;
        let state = match self.ids.iter().rev().find_map(|&seq| written(seq)) {
            Some(true) => "振动已写入实体手柄",
            Some(false) => "已收到振动，实体手柄写入失败",
            None if now.saturating_duration_since(start) > Duration::from_millis(600) => "实体手柄写入未确认",
            None => return None,
        };
        self.clear();
        Some(state)
    }
}

#[derive(Default)]
pub struct Mixer {
    session: Option<(u32, bool, i32, bool, u64)>,
    file: slint::SharedString,
    set: i32,
    down: Buttons,
    cue: Option<(Instant, Pair, u32)>,
    probe: Option<Probe>,
    gate: readiness::Gate,
    motor_test: Option<(physical::MotorTest, Pair)>,
    pending: PendingWrites,
    sent: Pair,
    last: Option<Instant>,
    packet: u64,
    received: Option<Instant>,
}
impl Mixer {
    fn feedback(&mut self, now: Instant, packet: u64) -> u64 {
        if packet == 0 {
            // Loss of the producer carries no sequence. Do not allow its
            // unchanged cached pulse to reappear when the route returns.
            self.received = None;
            return 0;
        }
        if self.packet != packet {
            self.packet = packet;
            self.received = Some(now);
        }
        if self
            .received
            .is_some_and(|t| now.duration_since(t) < Duration::from_secs(5))
        {
            packet
        } else {
            0
        }
    }
    fn test_report(&self, message: &str) {
        report(message);
        let Some((id, native, model, relay, _)) = self.session else { return };
        let route = if relay { "relay" } else if id == 0 { "direct" } else { "SDL" };
        let test = if native { "physical" } else { "virtual" };
        crate::runtime_log::append(
            &crate::root().join("Data/rumble-test.log"),
            &format!("test={test} route={route} mode={model} {message}"),
        );
    }

    pub fn tick(&mut self, w: &Studio, p: &mut Pads) {
        let request = TEST.take();
        let Some((id, relay_route, epoch)) = p.rumble_session() else {
            if self.session.is_some() {
                *self = Self::default();
            }
            report("未找到可振动的实体手柄，请仅连接一只手柄并检查手柄访问权限");
            return;
        };
        let native = w.get_game_mode();
        let model = crate::ps::active(w.get_mode());
        let session = Some((id, native, model, relay_route, epoch));
        let now = Instant::now();
        let c = settings();
        let pressed = w.get_pressed();
        let down = physical_buttons(
            std::array::from_fn(|i| pressed.row_data(i).unwrap_or(false)),
            [
                w.get_touch_left_click(),
                w.get_touch_right_click(),
                w.get_touch_left(),
                w.get_touch_down() || w.get_touch_down2(),
                w.get_touch_right(),
            ],
        );
        let running = !native
            && w.get_running()
            && !w.get_stopping()
            && !w.get_paused()
            && w.get_target_mode() < 0;
        let set = w.get_set_index();
        if self.session != session {
            *self = Self {
                session,
                // The neutral bridge can stay alive when the cable is
                // unplugged. Only new USB events belong to this attachment.
                packet: if running { engine::rumble() } else { 0 },
                ..Default::default()
            };
            report(if native {
                "实体手柄已连接 · 游戏原生振动由 Steam 或游戏控制"
            } else {
                "实体手柄已连接 · 全局模式"
            });
        } else if self.file == w.get_file() {
            if self.set != set && c.sets {
                self.cue = Some((now, (26000, 17000), 85));
            } else if c.buttons
                && down != self.down
                && down.iter().enumerate().any(|(i, &b)| {
                    b && !self.down[i]
                        && w.get_rows().iter().any(|r| {
                            r.source.as_str() == source(i)
                                && !r.output.is_empty()
                                && r.output != "未绑定"
                        })
                })
            {
                self.cue = Some((now, (9000, 21000), 42));
            }
        }
        self.set = set;
        self.file = w.get_file();
        self.down = down;

        let active = running && c.game;
        if !active && self.probe.take().is_some() {
            self.test_report("测试中断，请检查全局输出与游戏振动开关");
        }
        // The USB/IP controller can be present before the engine accepts
        // feedback. A legal keyboard-only layout has no preview reports, so
        // rely on the feedback stage, not on input or preview activity.
        let state = if w.get_page() != 5 {
            readiness::State::Hidden
        } else if native {
            readiness::State::Physical
        } else if !active {
            readiness::State::Offline
        } else if w.get_output_stage() == 4 && w.get_output_active() {
            readiness::State::Ready
        } else {
            readiness::State::Connecting
        };
        let request = request.filter(|r| {
            r.model == (!native).then_some(model) && self.probe.is_none() && self.motor_test.is_none()
        });
        let action = self.gate.poll(now, state, request);
        if action == readiness::Action::Waiting && request.is_some() {
            report("正在等待虚拟手柄连接，准备测试振动");
        } else if action == readiness::Action::Expired {
            self.test_report("测试已取消，请在手柄就绪后重试");
        }
        if let readiness::Action::Start(brand) = action {
            match test_plan(native, active, c, brand) {
                Err(message) => self.test_report(message),
                Ok(TestPlan::Physical((left, right))) => {
                    self.pending.clear();
                    self.cue = None;
                    self.sent = (0, 0);
                    match p.rumble_physical(left, right, physical::LENGTH_MS) {
                        Ok(pulse) => {
                            self.motor_test = Some((physical::MotorTest::new(now, pulse), (left, right)));
                            self.test_report("正在测试实体手柄振动");
                        }
                        Err(e) => self.test_report(&e),
                    }
                }
                Ok(TestPlan::Virtual(pattern)) => {
                    self.pending.clear();
                    self.cue = None;
                    let signal = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                    self.probe = Some(Probe {
                        start: now,
                        baseline: engine::rumble() >> 16,
                        pattern,
                        done: crate::hid::motors::probe(model, pattern, signal.clone()),
                        stopped: false,
                        stop_write: None,
                        stop_confirmed: false,
                        signal,
                        returned: false,
                        written: false,
                        rejected: false,
                        writes: Vec::new(),
                    });
                    self.test_report("正在测试虚拟手柄 → 引擎 → 实体手柄");
                }
            }
        }
        if let Some((t, (left, right))) = &mut self.motor_test {
            self.cue = None;
            if let Some(state) = t.poll(now, crate::hid::mapped::written, |seq| p.stop_motor_test(seq)) {
                if !relay_route && t.retry_rejected(now, |seq| {
                    p.retry_motor_test(seq, *left, *right, physical::LENGTH_MS)
                }) {
                    self.test_report("正在通过 SDL 测试实体手柄振动");
                    return;
                }
                self.motor_test = None;
                self.test_report(state);
            }
            return;
        }
        let packet = if running { engine::rumble() } else { 0 };
        let relay = active && matches!(model, 3 | 4);
        let ok = p.triggers(if relay { engine::effects() } else { [0; 32] });
        if let Some(state) = self.pending.poll(now, crate::hid::mapped::written)
            && self.probe.is_none() {
            report(state);
        }
        if let Some(t) = &mut self.probe {
            t.check_writes(crate::hid::mapped::written);
            if !t.returned && t.matches(packet) {
                t.returned = true;
                t.signal.store(true, std::sync::atomic::Ordering::Release);
                self.last = None;
                self.pending.clear();
                report("收到虚拟手柄反馈，等待实体写入确认");
            }
            let result = match t.done.try_recv() {
                Ok(Err(e)) => Some(e),
                _ if t.start.elapsed().as_millis() > 1600 => Some(t.timeout()),
                Ok(Ok(())) => {
                    t.stopped = true;
                    None
                }
                _ => None,
            };
            if let Some(msg) = result.or_else(|| {
                t.complete().then_some("虚拟反馈已返回，已写入实体手柄，请确认振感")
            }) {
                self.probe = None;
                self.test_report(msg);
            }
        }
        self.dispatch(p, native, now, c, packet);
        if !ok {
            report("自适应扳机反馈发送失败，请检查实体手柄连接");
        }
    }
    fn dispatch(&mut self, p: &mut Pads, native: bool, now: Instant, c: Settings, packet: u64) {
        let game = self.feedback(now, if native { 0 } else { packet });
        let (cue, ms) = self
            .cue
            .take()
            .map(|(t, pair, ms)| {
                let remaining = ms.saturating_sub(now.duration_since(t).as_millis() as u32);
                if remaining > 0 {
                    self.cue = Some((t, pair, ms));
                    (pair, remaining)
                } else {
                    ((0, 0), 0)
                }
            })
            .unwrap_or_default();
        let cue = if self.probe.is_some() { (0, 0) } else { cue };
        let out = mix(c, game, cue);
        if out == self.sent
            // A transient missing sample can have sent a local zero before
            // the genuine virtual stop arrived. Only the latter counts.
            && !self.probe.as_ref().is_some_and(|t| t.needs_stop(game))
            && !self.cue.is_some_and(|(t, _, _)| t == now)
            && (out == (0, 0)
                || native
                || self
                    .last
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(if p.direct_motors() { 12 } else { 120 })))
        {
            return;
        }
        self.sent = out;
        self.last = Some(now);
        // Never send a zero over the native game's motor stream.
        if native && out == (0, 0) {
            return;
        }
        let duration = if c.game && game & 65535 != 0 { 250 } else { ms };
        match p.rumble_physical(out.0, out.1, duration) {
            Ok(seq) if out == (0, 0) => {
                if let Some(t) = &mut self.probe {
                    t.track_stop(seq, game);
                }
            }
            Ok(Some(seq)) if out != (0, 0) => {
                if let Some(t) = &mut self.probe {
                    t.track(seq, game);
                } else {
                    self.pending.push(seq, now);
                }
            }
            Ok(None) if out != (0, 0) && self.probe.is_some() => {
                if let Some(t) = &mut self.probe {
                    t.direct_write(game);
                }
            }
            Ok(None) if out != (0, 0) => report(if native {
                "已发送实体手柄提示振动"
            } else if game & 65535 != 0 {
                "已回传游戏振动"
            } else {
                "已发送实体手柄提示振动"
            }),
            Err(e) => report(&e),
            _ => {}
        }
    }
}
// Exercise the same manual game-mode check without starting a virtual
// controller or changing the saved mode. Send exactly one bounded pulse.
pub fn check(w: &Studio, p: &mut Pads) -> String {
    w.set_game_mode(true);
    w.set_page(5);
    let mut mixer = Mixer::default();
    let start = Instant::now();
    let mut requested = false;
    loop {
        p.poll(w);
        let elapsed = start.elapsed();
        let session = p.rumble_session();
        if !requested && session.is_some() && elapsed >= Duration::from_millis(600) {
            test(w, 0);
            requested = true;
        }
        mixer.tick(w, p);
        if (requested && mixer.motor_test.is_none())
            || (!requested && elapsed >= Duration::from_millis(2500))
            || elapsed >= Duration::from_secs(5)
        {
            return format!("native=true requested={requested} session={session:?} {}", status());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_plan_separates_physical_checks_from_real_virtual_roundtrips() {
        for enabled in [false, true] {
            let c = parse(&serde_json::json!({"game":enabled,"left":800,"right":50}));
            for (button, raw, scaled) in [
                (0, (130, 102), (65535, 13107)),
                (1, (130, 0), (65535, 0)),
                (2, (0, 102), (0, 13107)),
                (3, (130, 102), (65535, 13107)),
            ] {
                assert_eq!(test_plan(true, false, c, button), Ok(TestPlan::Physical(scaled)));
                assert!(test_plan(false, false, c, button).is_err());
                if enabled {
                    assert_eq!(test_plan(false, true, c, button), Ok(TestPlan::Virtual(raw)));
                }
            }
        }
        for native in [false, true] {
            let mut c = parse(&serde_json::json!({"left":0,"right":100}));
            assert!(test_plan(native, !native, c, 1).is_err());
            assert!(test_plan(native, !native, c, 2).is_ok());
            c.right = 0;
            assert!(test_plan(native, !native, c, 0).is_err());
        }
    }

    #[test]
    fn gain_and_local_cues() {
        let mut c = parse(&serde_json::json!({"left":200,"right":50}));
        assert_eq!(mix(c, 0x140ff, (0, 0)), (65535, 8224));
        c.game = false;
        assert_eq!(mix(c, 0x1ffff, (100, 200)), (200, 100));
    }
    #[test]
    fn weak_feedback_reaches_both_motor_bytes_at_eight_times_gain() {
        let c = parse(&serde_json::json!({"left":800,"right":800}));
        for raw in 0..=255u64 {
            let packet = (1 << 16) | raw | (raw << 8);
            let (l,r) = mix(c, packet, (0,0));
            let expected = (raw * 8).min(255) as u16;
            assert_eq!((l,r), (expected * 257, expected * 257));
            assert_eq!((l >> 8, r >> 8), (expected,expected));
        }
        assert_eq!(mix(c, 1 << 16, (0,0)),(0,0));
    }

    #[test]
    fn stored_gain_preserves_per_motor_levels_and_clamps_invalid_values() {
        for gain in 0..=MAX_GAIN {
            let c = parse(&serde_json::json!({"left":gain,"right":100}));
            assert_eq!((c.left,c.right),(gain,100));
            assert_eq!(mix(c,0x10101,(0,0)),(((257 * u32::from(gain) + 50)/100) as u16,257));
        }
        let c = parse(&serde_json::json!({"left":9999,"right":0}));
        assert_eq!(mix(c, 0x1ff01, (0,0)),(2056,0));
        assert_eq!(parse(&serde_json::Value::Null).left,100);
    }

    #[test]
    fn reconnect_ignores_cached_feedback_and_accepts_new_identical_magnitudes() {
        let now = Instant::now();
        let pulse = 47 << 16 | 102 << 8 | 130;
        let mut m = Mixer { packet: pulse, ..Default::default() };
        assert_eq!(m.feedback(now, pulse), 0);
        let fresh = pulse + (1 << 16);
        assert_eq!(m.feedback(now, fresh), fresh);
        assert_eq!(m.feedback(now, 0), 0);
        assert_eq!(m.feedback(now, fresh), 0);
        assert_eq!(m.feedback(now, 49 << 16), 49 << 16);
    }

    #[test]
    fn expiry_and_zero() {
        let mut m = Mixer::default();
        let t = Instant::now();
        assert_eq!(m.feedback(t, 65537), 65537);
        assert_eq!(m.feedback(t + Duration::from_secs(6), 65537), 0);
        assert_eq!(m.feedback(t + Duration::from_secs(7), 131073), 131073);
        assert_eq!(m.feedback(t + Duration::from_secs(8), 0), 0);
    }
}

#[cfg(test)]
#[test]
#[ignore = "Requires one physical controller and a running VIIPER probe feeding stdin"]
fn physical_feedback_probe() {
    use std::io::BufRead;
    let w = Studio::new().unwrap();
    let mut p = Pads::new().unwrap();
    let mut m = Mixer::default();
    let mut modes = std::collections::HashSet::new();
    let c = parse(&serde_json::Value::Null);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut packet = 0;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) {
        p.poll(&w);
        let now = Instant::now();
        let line = match rx.recv_timeout(Duration::from_millis(16)) {
            Ok(line) => line,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                m.dispatch(&mut p, false, now, c, packet);
                continue;
            }
            Err(_) => break,
        };
        let parts: Vec<_> = line.split_whitespace().collect();
        if parts.len() != 4 || !parts[1].starts_with("event=") {
            continue;
        }
        let parse = |i: usize| parts[i].split_once('=').unwrap().1.parse::<u64>().unwrap();
        packet = (parse(1) << 16) | (parse(3) << 8) | parse(2);
        let id = p.rumble_id();
        report("ready");
        m.pending.clear();
        m.last = None;
        m.dispatch(&mut p, false, Instant::now(), c, packet);
        while m.pending.start.is_some() {
            if let Some(state) = m.pending.poll(Instant::now(), crate::hid::mapped::written) {
                report(state);
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        println!("{} id={id:?} {:?} {}", line, m.sent, status());
        if m.sent != (0, 0) && matches!(status().as_str(), "已回传游戏振动" | "振动已写入实体手柄") {
            modes.insert(parts[0].to_owned());
        }
    }
    let _ = p.rumble_physical(0, 0, 0);
    assert_eq!(modes.len(), 6);
}

#[cfg(test)]
fn test_probe() -> Probe {
    Probe {
        start: Instant::now(),
        baseline: 13,
        pattern: (130, 102),
        done: std::sync::mpsc::channel().1,
        stopped: false,
        stop_write: None,
        stop_confirmed: false,
        signal: Default::default(),
        returned: false,
        written: false,
        rejected: false,
        writes: Vec::new(),
    }
}

#[test]
fn direct_probe_needs_matching_feedback_and_an_accepted_pulse() {
    for pattern in [(130, 0), (0, 102), (130, 102)] {
        let mut t = test_probe();
        t.pattern = pattern;
        let packet = 14u64 << 16 | (pattern.1 as u64) << 8 | pattern.0 as u64;
        t.direct_write(packet);
        assert!(!t.written);
        t.returned = true;
        for invalid in [packet - (1 << 16), 15 << 16, packet ^ 64] {
            t.direct_write(invalid);
            assert!(!t.written);
        }
        t.direct_write(packet);
        assert!(t.written);
        assert!(t.writes.is_empty());
    }
}

#[test]
fn probe_rejects_old_stop_and_unrelated_feedback() {
    let probe = test_probe();
    assert!(!probe.matches(13 << 16 | 102 << 8 | 130));
    assert!(!probe.matches(14 << 16));
    assert!(!probe.matches(14 << 16 | 130 << 8 | 102));
    assert!(probe.matches(14 << 16 | 102 << 8 | 130));
}

#[test]
fn probe_accepts_a_slow_matched_write_after_later_refreshes_and_stop() {
    let mut probe = test_probe();
    let packet = 14 << 16 | 102 << 8 | 130;
    probe.track(10, packet);
    probe.track(11, packet);
    probe.track(12, packet);
    probe.track(13, 15 << 16 | 130); // unrelated game output
    probe.track(14, 16 << 16); // stop
    probe.check_writes(|seq| match seq {
        11 => Some(false),
        13 | 14 => Some(true),
        _ => None,
    });
    assert!(!probe.written);
    probe.check_writes(|seq| (seq == 10).then_some(true));
    assert!(probe.written);
    probe.track(15, packet);
    assert!(probe.writes.is_empty());
}

#[test]
fn probe_distinguishes_missing_writer_rejection_and_delayed_receipt() {
    let mut t = test_probe();
    assert_eq!(t.timeout(), "未收到匹配的虚拟手柄反馈");
    t.returned = true;
    assert_eq!(t.timeout(), "没有可用的实体手柄振动通道");
    t.track(21, 14 << 16 | 102 << 8 | 130);
    t.check_writes(|_| None);
    assert_eq!(t.timeout(), "实体手柄写入未确认");
    t.check_writes(|_| Some(false));
    assert_eq!(t.timeout(), "已收到振动，实体手柄写入失败");
    t.track(22, 14 << 16 | 102 << 8 | 130);
    t.check_writes(|s| Some(s == 22));
    assert!(t.written);
    assert_eq!(t.timeout(), "已写入实体手柄，停振未确认");
}

#[test]
fn probe_needs_separate_physical_pulse_and_stop_receipts() {
    let mut t = test_probe();
    t.returned = true;
    t.stopped = true;
    t.track(72, 14 << 16 | 102 << 8 | 130);
    t.track_stop(Some(73), 13 << 16);
    t.check_writes(|_| Some(true));
    assert!(!t.complete());
    t.track_stop(None, 0);
    assert!(t.needs_stop(15 << 16));
    t.track_stop(Some(74), 15 << 16);
    assert!(!t.needs_stop(15 << 16));
    t.check_writes(|seq| Some(seq == 73));
    assert!(!t.complete());
    t.check_writes(|seq| (seq == 74).then_some(true));
    assert!(t.complete());

    let mut direct = test_probe();
    direct.returned = true;
    direct.stopped = true;
    direct.direct_write(14 << 16 | 102 << 8 | 130);
    direct.track_stop(None, 0);
    assert!(!direct.complete());
    direct.track_stop(None, 15 << 16);
    assert!(direct.complete());
}

#[test]
fn feedback_status_accepts_a_newer_coalesced_pulse_but_not_its_stop() {
    let mut pending = PendingWrites::default();
    let now = Instant::now();
    for seq in 1..=100 {
        pending.push(seq, now);
    }
    assert_eq!(pending.ids.len(), 16);
    assert_eq!(pending.poll(now, |seq| (seq == 101).then_some(true)), None);
    assert_eq!(pending.poll(now, |seq| (seq == 99).then_some(true)), Some("振动已写入实体手柄"));
    assert!(pending.ids.is_empty());
    pending.push(111, now);
    assert_eq!(pending.poll(now + Duration::from_secs(1), |_| None), Some("实体手柄写入未确认"));
}

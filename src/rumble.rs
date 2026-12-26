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
    pub left: u8,
    pub right: u8,
}
fn parse(v: &serde_json::Value) -> Settings {
    let gain = |k: &str| v[k].as_u64().unwrap_or(100).min(200) as u8;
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
 static TEST:Cell<bool>=const{Cell::new(false)};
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
thread_local! {
    static BRAND_TEST: Cell<u8> = const { Cell::new(0) };
}
pub fn test() {
    TEST.set(true)
}
pub fn test_brand(kind: u8) {
    BRAND_TEST.set(kind)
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
    let scale = |a: u16, g: u8| ((a as u32 * g as u32 + 50) / 100).min(65535) as u16;
    let game = if c.game { game } else { 0 };
    (
        scale((game as u8 as u16 * 257).max(cue.0), c.left),
        scale(((game >> 8) as u8 as u16 * 257).max(cue.1), c.right),
    )
}
struct Probe {
    start: Instant,
    baseline: u64,
    pattern: (u8, u8),
    done: std::sync::mpsc::Receiver<Result<(), &'static str>>,
    stopped: bool,
    returned: bool,
    signal: std::sync::Arc<std::sync::atomic::AtomicBool>,
    written: bool,
    writes: Vec<u64>,
}
impl Probe {
    fn matches(&self, packet: u64) -> bool {
        packet >> 16 > self.baseline
            && (packet as u8).abs_diff(self.pattern.0) <= 2
            && ((packet >> 8) as u8).abs_diff(self.pattern.1) <= 2
    }

    fn track(&mut self, seq: u64, packet: u64) {
        // An earlier pulse may still be writing when the 120 ms refresh is
        // submitted. Only a completion belonging to this probe can confirm it.
        if !self.written && self.matches(packet) {
            self.writes.push(seq);
        }
    }

    fn check_writes(&mut self, written: impl Fn(u64) -> Option<bool>) {
        if self.writes.iter().any(|&seq| written(seq) == Some(true)) {
            self.written = true;
            self.writes.clear();
        }
    }
}
#[derive(Default)]
pub struct Mixer {
    session: Option<(u32, bool, i32)>,
    file: slint::SharedString,
    set: i32,
    down: Buttons,
    cue: Option<(Instant, Pair, u32)>,
    probe: Option<Probe>,
    pending: Option<(u64, Instant)>,
    sent: Pair,
    last: Option<Instant>,
    packet: u64,
    received: Option<Instant>,
}
impl Mixer {
    fn feedback(&mut self, now: Instant, packet: u64) -> u64 {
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
    pub fn tick(&mut self, w: &Studio, p: &mut Pads) {
        let test = TEST.replace(false);
        let brand = BRAND_TEST.replace(0);
        let Some(id) = p.rumble_id() else {
            if self.session.is_some() {
                *self = Self::default();
            }
            report("未找到可振动的实体手柄，请仅连接一只手柄并检查手柄访问权限");
            return;
        };
        let native = w.get_game_mode();
        let session = Some((id, native, crate::ps::active(w.get_mode())));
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
        let set = w.get_set_index();
        if self.session != session {
            *self = Self {
                session,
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

        let active = !native
            && w.get_running()
            && !w.get_stopping()
            && !w.get_paused()
            && w.get_target_mode() < 0
            && c.game;
        if !active && self.probe.take().is_some() {
            report("测试中断，请检查全局输出与游戏振动开关");
        }
        if (test || brand != 0) && self.probe.is_none() {
            let pattern = match brand {
                1 => (130, 0),
                2 => (0, 102),
                _ => (130, 102),
            };
            if !active {
                report("请在全局模式启动虚拟输出并开启游戏振动");
            } else if (pattern.0 == 0 || c.left == 0) && (pattern.1 == 0 || c.right == 0) {
                report("测试马达强度为零，请调高强度");
            } else if !crate::hid::mapped::motor_route() {
                report("请先启动 GIH 或 HidHide 实体手柄中转");
            } else {
                self.pending = None;
                self.cue = None;
                let signal = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                self.probe = Some(Probe {
                    start: now,
                    baseline: engine::rumble() >> 16,
                    pattern,
                    done: crate::hid::motors::probe(
                        crate::ps::active(w.get_mode()),
                        pattern,
                        signal.clone(),
                    ),
                    stopped: false,
                    signal,
                    returned: false,
                    written: false,
                    writes: Vec::new(),
                });
                report("正在测试虚拟手柄 → 引擎 → 实体手柄");
            }
        }
        let packet = if !native
            && w.get_running()
            && !w.get_stopping()
            && !w.get_paused()
            && w.get_target_mode() < 0
        {
            engine::rumble()
        } else {
            0
        };
        let relay = c.game
            && !native
            && w.get_running()
            && !w.get_stopping()
            && !w.get_paused()
            && w.get_target_mode() < 0
            && matches!(crate::ps::active(w.get_mode()), 3 | 4);
        let ok = p.triggers(if relay { engine::effects() } else { [0; 32] });
        if let Some((seq, start)) = self.pending {
            let ack = crate::hid::mapped::written(seq);
            if ack.is_some() || start.elapsed().as_millis() > 600 {
                self.pending = None;
                if self.probe.is_none() {
                    report(match ack {
                        Some(true) => "振动已写入实体手柄",
                        Some(false) => "已收到振动，实体手柄写入失败",
                        None => "实体手柄写入未确认",
                    });
                }
            }
        }
        if let Some(t) = &mut self.probe {
            t.check_writes(crate::hid::mapped::written);
            if !t.returned && t.matches(packet) {
                t.returned = true;
                t.signal.store(true, std::sync::atomic::Ordering::Release);
                self.last = None;
                self.pending = None;
                report("收到虚拟手柄反馈，等待实体写入确认");
            }
            let result = match t.done.try_recv() {
                Ok(Err(e)) => Some(e),
                _ if t.start.elapsed().as_millis() > 1600 => Some(if !t.returned {
                    "未收到匹配的虚拟手柄反馈"
                } else if !t.written {
                    "收到反馈，但实体手柄写入失败或未确认"
                } else {
                    "已写入实体手柄，停振未确认"
                }),
                Ok(Ok(())) => {
                    t.stopped = true;
                    None
                }
                _ => None,
            };
            if let Some(msg) = result.or_else(|| {
                (t.stopped && t.written).then_some("虚拟反馈已返回，已写入实体手柄，请确认振感")
            }) {
                self.probe = None;
                report(msg);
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
            && !self.cue.is_some_and(|(t, _, _)| t == now)
            && (out == (0, 0)
                || native
                || self
                    .last
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(120)))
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
            Ok(Some(seq)) if out != (0, 0) => {
                if let Some(t) = &mut self.probe {
                    t.track(seq, game);
                } else {
                    self.pending = Some((seq, now));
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
pub fn check(w: &Studio, p: &mut Pads) -> String {
    let mut result = String::new();
    for native in [true, false] {
        w.set_game_mode(native);
        let mut mixer = Mixer::default();
        for n in 0..70 {
            p.poll(w);
            if n == 40 {
                test();
            }
            mixer.tick(w, p);
            if n == 45 {
                result += &format!("native={native} id={:?} {} ", p.rumble_id(), status());
            }
            std::thread::sleep(Duration::from_millis(16));
        }
    }
    let direct = p.wired_pulse(15000, 17000, 150);
    std::thread::sleep(Duration::from_millis(210));
    result += &format!("wired={direct:?}");
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gain_and_local_cues() {
        let mut c = parse(&serde_json::json!({"left":200,"right":50}));
        assert_eq!(mix(c, 0x140ff, (0, 0)), (65535, 8224));
        c.game = false;
        assert_eq!(mix(c, 0x1ffff, (100, 200)), (200, 100));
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
        m.dispatch(&mut p, false, Instant::now(), c, packet);
        println!("{} id={id:?} {:?} {}", line, m.sent, status());
        if m.sent != (0, 0) && status() == "已回传游戏振动" {
            modes.insert((parts[0].to_owned(), m.sent));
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
        signal: Default::default(),
        returned: false,
        written: false,
        writes: Vec::new(),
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

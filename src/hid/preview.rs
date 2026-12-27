//! Physical input is sampled faster than the editor draws. Keep a small, per-
//! reader history for display while action-set tracking still sees only the
//! latest live state. Diagnostics never consume the editor's transitions.
use super::RawSample;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

// Preserve native controls lost in DS4 conversion. Bits 5..=8 also feed
// the separately verified bridge paddle path. The normalized DS4 relay
// and action-set report itself remain byte for byte unchanged.
pub(super) fn extra_buttons(kind: u8, report: &[u8]) -> u32 {
    let flag = |b: u8, mask: u8, bit: u32| u32::from(b & mask != 0) << bit;
    match (kind, report.first().copied(), report.len()) {
        (6 | 7, Some(1), 64 | 128) | (6 | 7, Some(0x31), 65..) => {
            // Enhanced Bluetooth inserts one prefix byte before the USB body.
            let b = report[if report[0] == 1 { 10 } else { 11 }];
            let mic = flag(b, 4, 9);
            if kind == 6 {
                mic
            } else {
                mic | flag(b, 0x40, 5) | flag(b, 0x80, 6) | flag(b, 0x10, 7) | flag(b, 0x20, 8)
            }
        }
        (2, Some(0x30), 49..) => flag(report[4], 0x20, 11),
        (2, Some(0x3f), 12..) => flag(report[2], 0x20, 11),
        (8, Some(0x09), 12..) => {
            let b = report[5];
            flag(b, 8, 5) | flag(b, 4, 6) | flag(b, 16, 10) | flag(b, 2, 11)
        }
        (8, Some(0x05), 17..) => {
            let sys = report[6];
            let paddles = report[8];
            flag(paddles, 2, 5) | flag(paddles, 1, 6) | flag(sys, 0x40, 10) | flag(sys, 0x20, 11)
        }
        _ => 0,
    }
}

const FRESH: Duration = Duration::from_millis(500);
const LIMIT: usize = 64;

#[derive(Default)]
pub(super) struct PreviewWindow {
    latest: Option<(Instant, RawSample)>,
    pending: VecDeque<(Instant, RawSample)>,
}
impl PreviewWindow {
    pub fn publish(&mut self, now: Instant, sample: RawSample) {
        let stale = self.latest.is_none_or(|(t, prev)| {
            now.duration_since(t) >= FRESH
                || prev.model != sample.model
                || prev.source_epoch != sample.source_epoch
        });
        if stale {
            self.pending.clear();
        }
        let same = !stale
            && self.latest.is_some_and(|(_, v)| {
                v.buttons == sample.buttons
                    && v.preview_buttons == sample.preview_buttons
                    && v.sticks == sample.sticks
                    && v.touch.map(|s| (s.click, s.halves()))
                        == sample.touch.map(|s| (s.click, s.halves()))
            });
        self.latest = Some((now, sample));
        if same {
            return;
        }
        if self.pending.len() == LIMIT {
            self.pending.pop_front();
        }
        self.pending.push_back((now, sample));
    }

    pub fn latest(&self) -> Option<RawSample> {
        self.latest
            .filter(|(t, _)| t.elapsed() < FRESH)
            .map(|(_, s)| s)
    }

    pub fn read(&mut self, out: Option<&mut Vec<RawSample>>) -> Option<RawSample> {
        let live = self.latest();
        if let Some(out) = out {
            if live.is_some() {
                out.extend(
                    self.pending
                        .drain(..)
                        .filter(|(t, _)| t.elapsed() < FRESH)
                        .map(|(_, s)| s),
                );
            } else {
                self.pending.clear();
            }
        }
        live
    }
}

#[test]
fn raw_edge_and_nintendo_extras_do_not_alias_the_relay() {
    let mut b = [0u8; 78];
    b[0] = 1;
    b[10] = 0xf4;
    assert_eq!(extra_buttons(6, &b[..64]), 1 << 9);
    assert_eq!(extra_buttons(7, &b[..64]), 0x1f << 5);
    assert_eq!(extra_buttons(7, &b[..10]), 0);
    b[0] = 0x31;
    b[11] = 0x60;
    assert_eq!(extra_buttons(7, &b), 1 << 5 | 1 << 8);
    b[0] = 0x09;
    b[5] = 0x0a;
    assert_eq!(extra_buttons(8, &b[..12]), 1 << 5 | 1 << 11);
    b[0] = 0x05;
    b[6] = 0x40;
    b[8] = 1;
    assert_eq!(extra_buttons(8, &b[..17]), 1 << 6 | 1 << 10);
    assert_eq!(extra_buttons(8, &b[..16]), 0);
    b[0] = 0x30;
    b[4] = 0x20;
    assert_eq!(extra_buttons(2, &b), 1 << 11);
    assert_eq!(extra_buttons(1, &b), 0);
}

#[test]
fn physical_short_taps_survive_polling_without_activating_commands() {
    let mut win = PreviewWindow::default();
    let now = Instant::now();
    let mut v = RawSample {
        model: super::Sony::Ps4,
        preview_buttons: 0,
        source_epoch: 0,
        buttons: [false; crate::stick::COUNT],
        sticks: [0; 4],
        gyro: false,
        touch: None,
    };
    let mut out = Vec::new();
    for down in [false, true, true, false] {
        v.buttons[1] = down;
        win.publish(now, v);
    }
    assert!(!win.read(None).unwrap().buttons[1]);
    assert!(!win.read(Some(&mut out)).unwrap().buttons[1]);
    assert_eq!(
        out.iter().map(|v| v.buttons[1]).collect::<Vec<_>>(),
        [false, true, false]
    );
    out.clear();
    win.read(Some(&mut out));
    assert!(out.is_empty());
    for bits in [1 << 6, 0] {
        v.preview_buttons = bits;
        win.publish(now, v);
    }
    win.read(Some(&mut out));
    assert_eq!(
        out.iter().map(|v| v.preview_buttons).collect::<Vec<_>>(),
        [1 << 6, 0]
    );
    out.clear();
    for i in 0..1000 {
        v.sticks[0] = i;
        win.publish(now, v);
    }
    assert_eq!(win.read(Some(&mut out)).unwrap().sticks[0], 999);
    assert_eq!(out.len(), LIMIT);
    let mut stale = PreviewWindow::default();
    stale.publish(now - Duration::from_secs(1), v);
    out.clear();
    assert!(stale.read(Some(&mut out)).is_none() && out.is_empty());
}

use super::*;
use crate::desktop::{BLUE, CYAN, DIM, EDGE, Frame, INK, KEY, ROW, WHITE, col};

const PANEL: u32 = 0x19222e;
const BORDER: u32 = 0x2c394a;
const SOFT: u32 = 0x97aabc;
const LABELS: [&str; 3] = ["X", "Y", "Z"];

fn readout(f: &mut Frame, r: [i32; 4], seq: i32, font: i32, color: u32, align: i32) {
    let [x, y, w, h] = r;
    let text = f.text(x, y, w, h, "", font, color);
    text.kind = 18;
    text.seq = seq;
    text.align = align;
    text.verbatim = true;
    text.bold = (2..=8).contains(&seq);
}
fn picture(f: &mut Frame, r: [i32; 4], index: i32) {
    let [x, y, w, h] = r;
    let tile = f.tile(x, y, w, h, 0);
    tile.kind = 17;
    tile.seq = index;
}
fn card(f: &mut Frame, r: [i32; 4]) {
    let [x, y, w, h] = r;
    let shell = f.boxy(x, y, w, h, PANEL);
    shell.edge = col(BORDER);
    shell.radius = 8;
}
fn group<const N: usize>(f: &mut Frame, r: [i32; 4], entries: [(&str, &str); N], choice: usize, enabled: bool) {
    let [x, y, w, h] = r;
    let tray = f.boxy(x, y, w, h, 0x101822);
    tray.edge = col(EDGE);
    for (i, (label, key)) in entries.into_iter().enumerate() {
        let x1 = x + 3 + (w - 6) * i as i32 / N as i32;
        let x2 = x + 3 + (w - 6) * (i as i32 + 1) / N as i32;
        let selected = i == choice;
        let b = f.btn(
            x1,
            y + 3,
            x2 - x1,
            h - 6,
            label,
            if enabled { key } else { "" },
            if selected { 0x235a7f } else { 0x101822 },
        );
        b.font = 12;
        b.bold = selected;
        b.ink = col(if selected {
            WHITE
        } else if enabled {
            SOFT
        } else {
            DIM
        });
    }
}
fn secondary(f: &mut Frame, x: i32, y: i32, w: i32, label: &str, key: &str, enabled: bool) {
    let b = f.btn(
        x,
        y,
        w,
        32,
        label,
        if enabled { key } else { "" },
        if enabled { 0x2a3746 } else { ROW },
    );
    b.edge = col(if enabled { 0x415268 } else { EDGE });
    b.ink = col(if enabled { INK } else { DIM });
    b.font = 12;
}

fn chart(f: &mut Frame, r: [i32; 4], gyro: bool, seconds: i32) -> (i32, i32) {
    let [x, y, w, h] = r;
    card(f, r);
    let title = if gyro {
        "陀螺仪 (°/s)"
    } else {
        "加速度计 (g)"
    };
    f.text(x + 17, y + 7, w - 177, 25, title, 14, WHITE).bold = true;
    for (i, label) in LABELS.iter().enumerate() {
        let px = x + w - 141 + i as i32 * 43;
        f.tile(px, y + 19, 15, 3, plot::COLORS[i]).radius = 1;
        f.text(px + 20, y + 8, 15, 24, label, 12, plot::COLORS[i])
            .verbatim = true;
    }
    let (gx, gy, gw, gh) = (x + 59, y + 42, w - 80, h - 76);
    picture(f, [gx, gy, gw, gh], if gyro { 0 } else { 1 });
    for i in 0..=4 {
        readout(
            f,
            [x + 2, gy + (gh - 1) * i / 4 - 10, 48, 20],
            (if gyro { 9 } else { 14 }) + i,
            11,
            SOFT,
            2,
        );
        let pos = gx + (gw - 1) * i / 4;
        let t = seconds as f32 * (4 - i) as f32 / 4.;
        let s = if i == 4 {
            "0 s".into()
        } else {
            format!("−{t} s")
        };
        let tx = if i == 4 {
            pos - 57
        } else if i == 0 {
            pos
        } else {
            pos - 28
        };
        let label = f.text(tx, gy + gh + 3, 58, 24, s, 11, SOFT);
        label.align = if i == 4 {
            2
        } else if i == 0 {
            0
        } else {
            1
        };
        label.verbatim = true;
    }
    readout(
        f,
        [gx + 3, gy + gh / 2 - 31, gw - 6, 22],
        if gyro { 1 } else { 20 },
        12,
        SOFT,
        1,
    );
    (gw, gh)
}

impl Monitor {
    pub(in crate::desktop) fn panel(&mut self, f: &mut Frame, u: &Studio) {
        let relay = crate::hid::mapped::source_bridge();
        if !relay && self.source == Source::Relay {
            self.stop(u);
            *self = Self::default();
        }
        let live = self.live.is_some();
        let x = 209;
        let edge = f.w - 20;
        let width = edge - x;
        let side = (width * 25 / 100).clamp(258, 340);
        let sx = edge - side;
        let left = width - side - 14;
        let top = 162;
        // The bottom shortcuts occupy the last 29 logical pixels.
        let h = f.h - top - 29 - 14;
        let ready = self.live.as_ref().is_some_and(|l| l.ready);
        f.text(x, 55, 164, 30, "体感检测", 20, WHITE).bold = true;
        // This is the selected relay policy. Changing the monitor source must
        // never enable/disable aiming or substitute samples from another tap.
        let calibrated = crate::motion_ms::output_bias_active();
        let (route, bg, ink) = if !relay {
            ("Steam 直连", 0x163435, 0x74e6cd)
        } else if !crate::motion_ms::relay_passes_through() {
            ("中转设置 · MS 空间与曲线", 0x392e20, 0xffc16a)
        } else if crate::motion_ms::idle_bias_active() {
            ("闲置校准已生效 · 1∶1", 0x163435, 0x74e6cd)
        } else if calibrated {
            ("已校准 · 保持 1∶1 增益", 0x163435, 0x74e6cd)
        } else {
            ("中转设置 · 六轴 1∶1 直通", 0x163435, 0x74e6cd)
        };
        let badge = (width - 515).clamp(140, 204);
        f.tile(x + 168, 58, badge, 25, bg).radius = 5;
        f.text(x + 168, 58, badge, 25, route, 12, ink).align = 1;
        f.dot(x + 1, 96, if live { 0x38d7ac } else { DIM });
        readout(
            f,
            [x + 15, 86, width - 481, 25],
            0,
            12,
            if live { CYAN } else { SOFT },
            0,
        );
        secondary(
            f,
            edge - 329,
            66,
            80,
            "重置",
            "scope:reset",
            live || self.frozen,
        );
        secondary(f, edge - 241, 66, 104, "预览校准", "scope:calibrate", ready);
        f.text(edge - 252, 98, 126, 17, "只影响本页", 12, SOFT).align = 1;
        secondary(
            f, edge - 449, 66, 112,
            if calibrated { "管理输出校准" } else { "输出校准 · 3 秒" },
            "msbtn:open_calib", true,
        );
        let run = f.btn(
            edge - 129,
            66,
            129,
            32,
            if live { "停止采样" } else { "开始采样" },
            if live { "scope:stop" } else { "scope:start" },
            if live { 0xbf4058 } else { BLUE },
        );
        run.bold = true;
        run.radius = 5;
        f.text(x, 116, 64, 32, "数据源", 12, SOFT);
        let rect = [x + 62, 116, 331, 32];
        let physical = ("实体手柄", "scope:physical");
        let output = ("虚拟输出", "scope:output");
        if relay {
            group(f, rect, [physical, ("中转手柄", "scope:relay"), output],
                match self.source { Source::Physical => 0, Source::Relay => 1, Source::Output => 2 }, true);
        } else {
            group(f, rect, [physical, output], usize::from(self.source == Source::Output), true);
        }
        let multiple = self.live.as_ref().is_some_and(|a| a.capture.devices > 1);
        if multiple {
            secondary(f, x + 402, 116, 91, "下一只", "scope:next", true);
        }
        let tx = x + if multiple { 502 } else { 406 };
        let auto = crate::motion_ms::idle_enabled();
        f.toggle(tx, 122, auto, "idle_gyro");
        f.text(tx + 48, 116, 140, 32, "闲置 1 分钟自动校准", 12,
               if auto { CYAN } else { SOFT }).action = "idle_gyro".into();
        if tx + 190 <= edge - 289 {
            f.text(edge - 289, 116, 94, 32, "时间范围", 12, SOFT).align = 2;
        }
        group(
            f,
            [edge - 184, 116, 184, 32],
            [("3 s", "scope:3"), ("6 s", "scope:6"), ("12 s", "scope:12")],
            match self.seconds {
                6 => 1,
                12 => 2,
                _ => 0,
            },
            !self.frozen,
        );
        let upper = (h - 14) / 2;
        let gyro = chart(f, [x, top, left, upper], true, self.seconds);
        let accel = chart(
            f,
            [x, top + upper + 14, left, h - 14 - upper],
            false,
            self.seconds,
        );

        let table = 158;
        let rate = 75;
        let pose_h = h - table - rate - 24;
        card(f, [sx, top, side, pose_h]);
        f.text(sx + 15, top + 7, side - 104, 26, "姿态预览", 14, WHITE)
            .bold = true;
        let center = f.btn(
            edge - 81,
            top + 8,
            67,
            24,
            "回正",
            if ready { "scope:center" } else { "" },
            if ready { KEY } else { ROW },
        );
        center.ink = col(if ready { INK } else { DIM });
        center.font = 12;
        group(
            f,
            [sx + 14, top + 40, side - 28, 29],
            [
                ("正面", "scope:front"),
                ("俯视", "scope:top"),
                ("侧面", "scope:side"),
            ],
            self.view,
            true,
        );
        let pose = (side - 26, (pose_h - 119).min(266));
        picture(
            f,
            [
                sx + 13,
                top + 69 + (pose_h - 114 - pose.1) / 2,
                pose.0,
                pose.1,
            ],
            2,
        );
        f.tile(sx + 14, top + pose_h - 42, side - 28, 1, BORDER);
        f.text(
            sx + 15,
            top + pose_h - 38,
            side - 76,
            32,
            "静止时自动回正",
            12,
            INK,
        )
        .action = "scope:auto".into();
        f.toggle(edge - 55, top + pose_h - 31, self.auto, "scope:auto");

        let ty = top + pose_h + 12;
        card(f, [sx, ty, side, table]);
        let area = side - 55;
        let half = area / 2;
        f.text(sx + 14, ty + 4, 36, 31, "轴", 11, SOFT);
        f.text(sx + 40, ty + 4, half, 31, "陀螺仪 (°/s)", 11, SOFT)
            .align = 2;
        f.text(
            sx + 40 + half,
            ty + 4,
            area - half,
            31,
            "加速度 (g)",
            11,
            SOFT,
        )
        .align = 2;
        for (i, label) in LABELS.iter().enumerate() {
            let row = ty + 35 + i as i32 * 39;
            f.tile(sx + 14, row, side - 28, 1, BORDER);
            let t = f.text(sx + 16, row + 1, 25, 38, label, 14, plot::COLORS[i]);
            t.verbatim = true;
            t.bold = true;
            readout(f, [sx + 40, row + 1, half, 38], 3 + i as i32, 16, INK, 2);
            readout(
                f,
                [sx + 40 + half, row + 1, area - half, 38],
                6 + i as i32,
                16,
                INK,
                2,
            );
        }
        let ry = top + h - rate;
        card(f, [sx, ry, side, rate]);
        f.text(sx + 15, ry + 6, side - 30, 22, "实测报告率", 12, SOFT);
        readout(f, [sx + 15, ry + 26, 93, 38], 2, 26, WHITE, 0);
        f.text(sx + 99, ry + 31, 31, 29, "Hz", 14, CYAN).verbatim = true;
        readout(f, [sx + 126, ry + 32, side - 141, 27], 19, 11, SOFT, 2);

        let size = Sizes { gyro, accel, pose };
        if self.sizes != size || self.invalid {
            self.sizes = size;
            self.redraw(u, Instant::now(), true);
        }
    }
}

//! MotionStudio Relay Controller A UI fields, interactive 32-bit RGBA curve plot,
//! and Custom / Cubic-Bézier control-point editor.
use super::{
    BLUE, CYAN, DIM, EDGE, Frame, GREEN, INPUT, KEY, MUTED, ROW, SURF, WHITE, col,
    motion::{Field, choice, picker, section, slider, toggle},
};
use crate::motion_ms::{
    self, AxisMask, CalibSnapshot, CalibUiPhase, MsGyroConfig, PHYS_BTN_LABELS, SmoothingKind,
    SpaceKind,
    curves::{
        AccelParams, CurveKind, bezier_split, bezier_validate, default_bezier_points,
        default_custom_points, eval_gain,
    },
};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

pub(super) fn plot_bounds(a: &AccelParams) -> (f32, f32) {
    let mut max_x = match a.curve {
        CurveKind::Custom => a
            .custom_points
            .last()
            .map_or(300.0, |p| (p[0] * 1.15).max(120.0)),
        CurveKind::Bezier => a
            .bezier_points
            .last()
            .map_or(300.0, |p| (p[0] * 1.15).max(120.0)),
        CurveKind::Natural => (a.start_dps + a.natural_half * 3.0).max(200.0),
        CurveKind::Power => (a.start_dps + a.power_ref * 3.5).max(200.0),
        CurveKind::Sigmoid => (a.start_dps + a.sigmoid_mid + a.sigmoid_width * 3.5).max(200.0),
        _ => (a.full_dps * 1.35).max(180.0),
    };
    max_x = ((max_x / 50.0).ceil() * 50.0).clamp(100.0, 4000.0);

    let mut max_y = a.fast_multiplier.max(2.0);
    if a.curve == CurveKind::Custom {
        for p in &a.custom_points {
            max_y = max_y.max(p[1]);
        }
    } else if a.curve == CurveKind::Bezier {
        for p in &a.bezier_points {
            max_y = max_y.max(p[1]);
        }
    }
    max_y = ((max_y + 0.4) * 2.0).ceil() * 0.5;
    (max_x, max_y.clamp(2.0, 10.0))
}

fn premul(r: u8, g: u8, b: u8, a: u8) -> [u8; 4] {
    let af = u16::from(a);
    [
        ((u16::from(r) * af + 127) / 255) as u8,
        ((u16::from(g) * af + 127) / 255) as u8,
        ((u16::from(b) * af + 127) / 255) as u8,
        a,
    ]
}

fn blend_px(buf: &mut [u8], w: usize, h: usize, x: i32, y: i32, rgba: [u8; 4]) {
    if x < 0 || y < 0 || x as usize >= w || y as usize >= h {
        return;
    }
    let idx = (y as usize * w + x as usize) * 4;
    let inv = 255u16 - u16::from(rgba[3]);
    for c in 0..4 {
        let dst = u16::from(buf[idx + c]);
        buf[idx + c] = (u16::from(rgba[c]) + (dst * inv + 127) / 255).min(255) as u8;
    }
}

fn draw_seg(buf: &mut [u8], w: usize, h: usize, x0: f32, y0: f32, x1: f32, y1: f32, rgb: (u8, u8, u8), alpha: f32, radius: f32) {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let steps = (dx.abs().max(dy.abs()).ceil() as i32).max(1);
    for s in 0..=steps {
        let t = s as f32 / steps as f32;
        let cx = x0 + dx * t;
        let cy = y0 + dy * t;
        let r_ceil = (radius + 1.0).ceil() as i32;
        for oy in -r_ceil..=r_ceil {
            for ox in -r_ceil..=r_ceil {
                let px = cx.round() as i32 + ox;
                let py = cy.round() as i32 + oy;
                let dist = ((px as f32 - cx).powi(2) + (py as f32 - cy).powi(2)).sqrt();
                let cov = (radius + 0.65 - dist).clamp(0.0, 1.0) * alpha;
                if cov > 0.01 {
                    blend_px(buf, w, h, px, py, premul(rgb.0, rgb.1, rgb.2, (cov * 255.0) as u8));
                }
            }
        }
    }
}

fn draw_disc(buf: &mut [u8], w: usize, h: usize, cx: f32, cy: f32, r_in: f32, r_out: f32, fill: (u8, u8, u8), ring: (u8, u8, u8)) {
    let bound = (r_out + 1.5).ceil() as i32;
    for oy in -bound..=bound {
        for ox in -bound..=bound {
            let px = cx.round() as i32 + ox;
            let py = cy.round() as i32 + oy;
            let d = ((px as f32 - cx).powi(2) + (py as f32 - cy).powi(2)).sqrt();
            if d <= r_in {
                blend_px(buf, w, h, px, py, premul(fill.0, fill.1, fill.2, 255));
            } else if d <= r_out + 0.8 {
                let cov = (r_out + 0.8 - d).clamp(0.0, 1.0);
                blend_px(buf, w, h, px, py, premul(ring.0, ring.1, ring.2, (cov * 255.0) as u8));
            }
        }
    }
}

pub(super) fn render_curve_image(
    w: usize,
    h: usize,
    a: &AccelParams,
    selected_pt: usize,
    live_speed_dps: f32,
) -> Image {
    let w = w.clamp(120, 1600);
    let h = h.clamp(80, 400);
    let mut pixel_buf = SharedPixelBuffer::<Rgba8Pixel>::new(w as u32, h as u32);
    let buf = pixel_buf.make_mut_bytes();

    // Background #12161d
    let bg = premul(0x12, 0x16, 0x1d, 255);
    for px in buf.chunks_exact_mut(4) {
        px.copy_from_slice(&bg);
    }

    let (max_x, max_y) = plot_bounds(a);
    let map_x = |dps: f32| ((dps / max_x).clamp(0.0, 1.0)) * (w.saturating_sub(1) as f32);
    let map_y = |gain: f32| (1.0 - (gain / max_y).clamp(0.0, 1.0)) * (h.saturating_sub(1) as f32);

    // Grid lines (4 horizontal, 5 vertical)
    for k in 1..4 {
        let gy = (h * k) / 4;
        for gx in 0..w {
            blend_px(buf, w, h, gx as i32, gy as i32, premul(0x2c, 0x35, 0x44, 150));
        }
    }
    for k in 1..5 {
        let gx = (w * k) / 5;
        for gy in 0..h {
            blend_px(buf, w, h, gx as i32, gy as i32, premul(0x2c, 0x35, 0x44, 130));
        }
    }

    // 1.0x unity gain reference line
    let y_unity = map_y(1.0).round() as i32;
    for gx in 0..w {
        if (gx / 5) % 2 == 0 {
            blend_px(buf, w, h, gx as i32, y_unity, premul(0x74, 0x88, 0xa0, 175));
        }
    }

    // Start / Full DPS vertical threshold markers for parametric curves
    if !matches!(a.curve, CurveKind::Custom | CurveKind::Bezier) {
        let sx = map_x(a.start_dps).round() as i32;
        for gy in 0..h {
            if (gy / 4) % 2 == 0 {
                blend_px(buf, w, h, sx, gy as i32, premul(0x4a, 0x9e, 0xd8, 120));
            }
        }
        if a.curve.uses_full_dps() {
            let fx = map_x(a.full_dps).round() as i32;
            for gy in 0..h {
                if (gy / 4) % 2 == 0 {
                    blend_px(buf, w, h, fx, gy as i32, premul(0xf2, 0xa9, 0x3b, 120));
                }
            }
        }
    }

    // Sample curve across every pixel column & shade translucent fill beneath
    let mut prev = None;
    for col_x in 0..w {
        let dps = (col_x as f32 / (w.saturating_sub(1).max(1) as f32)) * max_x;
        let gain = eval_gain(a, dps);
        let cy = map_y(gain);
        let top_y = (cy.ceil() as usize).min(h);
        for fill_y in top_y..h {
            let fade = (1.0 - (fill_y - top_y) as f32 / (h as f32)).clamp(0.15, 1.0);
            blend_px(
                buf,
                w,
                h,
                col_x as i32,
                fill_y as i32,
                premul(0x1a, 0x9f, 0xff, (fade * 42.0) as u8),
            );
        }
        if let Some((px, py)) = prev {
            draw_seg(buf, w, h, px, py, col_x as f32, cy, (0x38, 0xb6, 0xff), 1.0, 1.25);
        }
        prev = Some((col_x as f32, cy));
    }

    // Draw Bezier tangent arms & control points, or Custom anchor knots
    if a.curve == CurveKind::Bezier && a.bezier_points.len() >= 4 {
        for seg in a.bezier_points.windows(4).step_by(3) {
            let (ax0, ay0) = (map_x(seg[0][0]), map_y(seg[0][1]));
            let (hx1, hy1) = (map_x(seg[1][0]), map_y(seg[1][1]));
            let (hx2, hy2) = (map_x(seg[2][0]), map_y(seg[2][1]));
            let (ax3, ay3) = (map_x(seg[3][0]), map_y(seg[3][1]));
            draw_seg(buf, w, h, ax0, ay0, hx1, hy1, (0xff, 0xb8, 0x4d), 0.72, 0.8);
            draw_seg(buf, w, h, ax3, ay3, hx2, hy2, (0xff, 0xb8, 0x4d), 0.72, 0.8);
        }
        for (idx, pt) in a.bezier_points.iter().enumerate() {
            let (cx, cy) = (map_x(pt[0]), map_y(pt[1]));
            let is_anchor = idx % 3 == 0;
            let sel = idx == selected_pt;
            if is_anchor {
                let fill = if sel { (0xff, 0xd4, 0x54) } else { (0x1a, 0x9f, 0xff) };
                draw_disc(buf, w, h, cx, cy, if sel { 4.5 } else { 3.6 }, if sel { 6.2 } else { 5.0 }, fill, (0xff, 0xff, 0xff));
            } else {
                let ring = if sel { (0xff, 0xd4, 0x54) } else { (0xff, 0x9e, 0x44) };
                draw_disc(buf, w, h, cx, cy, 2.2, if sel { 4.8 } else { 3.8 }, (0x12, 0x16, 0x1d), ring);
            }
        }
    } else if a.curve == CurveKind::Custom {
        for (idx, pt) in a.custom_points.iter().enumerate() {
            let (cx, cy) = (map_x(pt[0]), map_y(pt[1]));
            let sel = idx == selected_pt;
            let fill = if sel { (0xff, 0xd4, 0x54) } else { (0x1a, 0x9f, 0xff) };
            draw_disc(buf, w, h, cx, cy, if sel { 4.6 } else { 3.6 }, if sel { 6.2 } else { 5.0 }, fill, (0xff, 0xff, 0xff));
        }
    }

    // Live angular velocity operating point cursor
    if live_speed_dps > 0.05 && live_speed_dps.is_finite() {
        let lx = map_x(live_speed_dps);
        let ly = map_y(eval_gain(a, live_speed_dps));
        draw_disc(buf, w, h, lx, ly, 4.0, 6.2, (0x75, 0xe8, 0x42), (0xff, 0xff, 0xff));
    }

    Image::from_rgba8_premultiplied(pixel_buf)
}

/// MotionStudio `snapDirections` mapping: AxisMask stores the component being corrected
/// (`Both=0`, `Horizontal=1` straightens vertical motion, `Vertical=2` straightens horizontal motion).
const SNAP_DIRECTION_NAMES: [&str; 3] = ["水平与垂直", "垂直优先", "水平优先"];

pub(super) fn fields(vdf_mode: &str, cfg: &MsGyroConfig, selected_pt: usize) -> Vec<Field> {
    let is_mouse = vdf_mode == "gyro_to_mouse";
    let is_stick = matches!(vdf_mode, "gyro_to_joystick" | "gyro_to_joystick_deflection");
    let mut rows = vec![
        section("Steam 无损底座"),
        Field::ms_banner(),
        picker(),
    ];
    if is_mouse {
        rows.extend([
            slider(
                "Steam 底座每圈像素",
                "flickstick_rotation_sensitivity",
                1,
                32000,
                6545,
                1.,
                "px",
                "线性底座校准系数：1 倍下转一圈对应的鼠标像素数，不影响 MS 曲线形状。",
            ),
            slider(
                "Steam 底座基础灵敏度",
                "gyro_natural_sensitivity",
                10,
                3000,
                250,
                100.,
                "×",
                "建议保持 2.5×–4.0× 线性放大底座，兼顾亚像素精度与 ±2000°/s 防削顶裕量。",
            ),
        ]);
    } else if is_stick {
        rows.extend([
            choice("发送至摇杆", "output_joystick", 1, &["左摇杆", "右摇杆"]),
            slider(
                "最高陀螺仪输入速度",
                "gyro_speed_to_joystick_max",
                100,
                18000,
                1800,
                10.,
                "°/s",
                "摇杆推满 100% 对应的角速度上限（Steam 摇杆底座已锁定纯线性 raw 直通）。",
            ),
            slider(
                "摇杆最小输出值（游戏死区补偿）",
                "gyro_to_joystick_out_min",
                0,
                1000,
                0,
                10.,
                "%",
                "跳过游戏内置右摇杆死区，微动即响应且完整保留游戏手柄辅助瞄准。",
            ),
            slider(
                "摇杆最大输出值",
                "gyro_to_joystick_out_max",
                100,
                1000,
                1000,
                10.,
                "%",
                "限制最大推杆幅度以避免触发部分游戏的满偏额外加速。",
            ),
            slider(
                "Steam 底座基础灵敏度",
                "gyro_natural_sensitivity",
                10,
                3000,
                250,
                100.,
                "×",
                "Steam 线性比例底座，不改变 MS 响应曲线形态。",
            ),
        ]);
    } else {
        rows.push(slider(
            "Steam 底座基础灵敏度",
            "gyro_natural_sensitivity",
            10,
            3000,
            250,
            100.,
            "×",
            "Steam 线性比例底座，不改变 MS 响应曲线形态。",
        ));
    }

    // 2. MotionStudio Coordinate Space & Grip
    let ctx = motion_ms::active_context();
    rows.push(section("坐标与握持方式"));
    if ctx.editor_set_id != "0" {
        rows.push(toggle(
            "此操作集使用独立曲线（如开镜/腰射分离）",
            "ms_set_override",
            false,
        ));
    }
    rows.extend([
        choice("体感坐标", "ms_space", 0, &SpaceKind::NAMES),
        slider(
            "体感灵敏度",
            "ms_sens",
            10,
            500,
            100,
            100.,
            "×",
            "手腕转同样角度，数值越大镜头转得越快（1.00× 为物理 1:1 等角速度）。",
        ),
        slider(
            "垂直灵敏度比例",
            "ms_vratio",
            10,
            250,
            100,
            100.,
            "×",
            "单独调整上下抬枪相对左右拉枪的速度。1.00× 表示上下左右一样快。",
        ),
        toggle("反转水平方向", "ms_inv_x", false),
        toggle("反转垂直方向", "ms_inv_y", false),
    ]);
    if matches!(cfg.space, SpaceKind::LocalYaw | SpaceKind::YawPlusRoll) {
        rows.push(slider(
            "横滚参与水平转向",
            "ms_roll",
            -100,
            100,
            0,
            1.,
            "%",
            "将横滚轴的侧倾动作按比例混入水平转向；正值补偿仰握时的横滚分量，负值反向，0% 关闭。",
        ));
    }
    rows.extend([
        slider(
            "习惯握持角度 · 俯仰补偿",
            "ms_hold_pitch",
            -85,
            85,
            0,
            1.,
            "°",
            "补偿平时握持手柄的俯仰角度（抬头/低头），让转轴贴合自然握姿。手感已经很正就留 0°。",
        ),
        slider(
            "习惯握持角度 · 偏航补偿",
            "ms_hold_yaw",
            -85,
            85,
            0,
            1.,
            "°",
            "补偿平时握持手柄的左右偏角，让转轴贴合自然握姿。手感已经很正就留 0°。",
        ),
        slider(
            "习惯握持角度 · 横滚补偿",
            "ms_hold_roll",
            -85,
            85,
            0,
            1.,
            "°",
            "补偿平时握持手柄的左右侧倾角度。玩家/世界空间由重力参考对正，默认留 0°。",
        ),
        Field::ms_grip_toolbar(),
        toggle("自动校准陀螺仪偏移", "ms_autocal", false),
    ]);

    // 3. MotionStudio Response Curves & Interactive Canvas
    rows.extend([
        section("体感响应曲线"),
        Field::ms_curve_canvas(),
        choice("加速曲线形状", "ms_curve", 0, &CurveKind::NAMES),
    ]);

    match cfg.accel.curve {
        CurveKind::Custom | CurveKind::Bezier => {
            let pts = if cfg.accel.curve == CurveKind::Bezier {
                &cfg.accel.bezier_points
            } else {
                &cfg.accel.custom_points
            };
            let idx = selected_pt.min(pts.len().saturating_sub(1));
            let (lo_x, hi_x) = point_x_limits(cfg, idx);
            rows.extend([
                slider(
                    "输入转速（°/s）",
                    "ms_pt_x",
                    (lo_x * 10.0).round() as i32,
                    (hi_x * 10.0).round() as i32,
                    100,
                    10.,
                    "°/s",
                    "也可直接在上方画布拖动控制点、双击空白处添加锚点、右键删除选中点。",
                ),
                slider(
                    "倍率",
                    "ms_pt_y",
                    5,
                    1000,
                    100,
                    100.,
                    "×",
                    "该输入转速位置对应的灵敏度倍率。",
                ),
            ]);
        }
        curve => {
            rows.push(slider(
                "加速起点",
                "ms_start_dps",
                0,
                10000,
                400,
                10.,
                "°/s",
                "低于该手腕转速时，严格保持 1.00× 基础灵敏度不加速。",
            ));
            if curve.uses_full_dps() {
                rows.push(slider(
                    "达到最高倍率",
                    "ms_full_dps",
                    10,
                    20000,
                    1800,
                    10.,
                    "°/s",
                    "手腕转速达到该值时进入最高倍率，超过后保持此倍率不再继续增高。",
                ));
            }
            rows.push(slider(
                "快速转动倍率",
                "ms_fast_mult",
                100,
                500,
                100,
                100.,
                "×",
                "快速甩手时达到的最高灵敏度倍率。设为 1.00× 等同于关闭加速。",
            ));
            match curve {
                CurveKind::Natural => rows.push(slider(
                    "达到半程倍率的速度",
                    "ms_nat_half",
                    10,
                    5000,
                    2000,
                    10.,
                    "°/s",
                    "超过加速起点后，达到一半提速幅度所需的手腕转速；数值越小提速越快。",
                )),
                CurveKind::Power => rows.extend([
                    slider(
                        "参考转速",
                        "ms_pow_ref",
                        10,
                        5000,
                        450,
                        10.,
                        "°/s",
                        "幂函数曲线衡量快慢的参考转速，配合幂指数一起调节曲线弯度。",
                    ),
                    slider(
                        "幂指数",
                        "ms_pow_exp",
                        10,
                        400,
                        65,
                        100.,
                        "",
                        "控制幂函数曲线的弯曲程度；小于 1 前段抬升快，大于 1 前段更平缓。",
                    ),
                ]),
                CurveKind::Sigmoid => rows.extend([
                    slider(
                        "过渡中点",
                        "ms_sig_mid",
                        10,
                        5000,
                        800,
                        10.,
                        "°/s",
                        "超过加速起点后，S 曲线加速最明显的中心转速。",
                    ),
                    slider(
                        "过渡宽度",
                        "ms_sig_width",
                        5,
                        2500,
                        240,
                        10.,
                        "°/s",
                        "灵敏度从低倍率涨到高倍率的速度跨度。越宽过渡越平缓，越窄越像分档切换。",
                    ),
                ]),
                CurveKind::Jump => rows.push(slider(
                    "跳变过渡宽度",
                    "ms_jump_width",
                    0,
                    1000,
                    80,
                    10.,
                    "°/s",
                    "灵敏度切换时的缓冲宽度。0 为瞬时跳变，越宽过渡越柔和。",
                )),
                _ => {}
            }
        }
    }

    // 4. Smoothing & Deadzone
    rows.extend([
        section("防抖与死区"),
        choice("平滑方式", "ms_smoothing", 0, &SmoothingKind::NAMES),
        choice("平滑作用轴", "ms_smooth_axis", 0, &AxisMask::NAMES),
    ]);
    match cfg.smoothing {
        SmoothingKind::Ema => rows.push(slider(
            "平滑时间",
            "ms_smooth_ms",
            0,
            1000,
            0,
            10.,
            "ms",
            "平滑时间越长准星越稳，但手感越黏。设为 0 ms 关闭。",
        )),
        SmoothingKind::Decay => rows.extend([
            slider(
                "平滑时间",
                "ms_smooth_ms",
                0,
                1000,
                180,
                10.,
                "ms",
                "静止微调时的平滑时间常数，随转速升高自动衰减至零延迟。",
            ),
            slider(
                "退出平滑的转速",
                "ms_decay_thresh",
                50,
                3000,
                600,
                10.,
                "°/s",
                "手腕转得超过这个速度时，逐步撤掉平滑防抖，恢复直接跟手。",
            ),
        ]),
        SmoothingKind::OneEuro => rows.extend([
            slider(
                "最低截止频率",
                "ms_euro_cut",
                1,
                300,
                80,
                10.,
                "Hz",
                "静止瞄准时的低通截止频率。调低准星更稳但略黏手，调高更灵敏。",
            ),
            slider(
                "速度响应系数",
                "ms_euro_beta",
                0,
                200,
                35,
                100.,
                "",
                "手腕突然加速时，防抖放松得有多快。调大甩枪更跟手；设为 0 则保持恒定防抖。",
            ),
        ]),
    }

    rows.extend([
        choice("死区作用轴", "ms_idle_axis", 0, &AxisMask::NAMES),
        slider(
            "静止抑制",
            "ms_noise_thresh",
            0,
            500,
            0,
            100.,
            "°/s",
            "过滤掉极微小的手部晃动与传感器底噪，防止静止时准星微微发飘。",
        ),
        slider(
            "死区",
            "ms_cutoff_dps",
            0,
            1000,
            0,
            100.,
            "°/s",
            "手腕转速低于此值时不输出，防止停枪时准星晃动。",
        ),
        slider(
            "离开死区后的恢复时间",
            "ms_recover_ms",
            0,
            250,
            0,
            1.,
            "ms",
            "手腕转速超过死区后，输出会在设定时间内平滑恢复到 100%，避免起步突兀。",
        ),
        // 5. Aiming Assistance (Angle Snap & Deceleration Brake)
        section("瞄准辅助"),
        choice("吸附方向", "ms_snap_axis", 0, &SNAP_DIRECTION_NAMES),
        slider(
            "体感吸附角度",
            "ms_snap_deg",
            0,
            300,
            0,
            10.,
            "°",
            "设为 0° 关闭吸附。接近水平或垂直方向时把运动拉向对应轴，角度越大越容易走直线。",
        ),
        toggle("柔和进入角度吸附", "ms_snap_ease", true),
        choice("刹车作用轴", "ms_brake_axis", 0, &AxisMask::NAMES),
        slider(
            "减速刹车强度",
            "ms_brake_str",
            0,
            100,
            0,
            1.,
            "%",
            "检测到手腕正在减速停枪时帮助收住惯性，让准星停得更准。0% 关闭。",
        ),
        slider(
            "刹车触发减速量",
            "ms_brake_thresh",
            1,
            150,
            25,
            1.,
            "°/s",
            "10 ms 内手腕转速减少超过此值时触发减速刹车。",
        ),
    ]);

    // 6. ButtonStability
    rows.extend([
        section("按键防抖"),
        toggle("按键防抖（开火/开镜时稳住准星）", "ms_stab_en", false),
    ]);
    if cfg.stability_enabled {
        rows.extend([
            Field::ms_stab_buttons(),
            choice("抑制作用轴", "ms_stab_axis", 0, &AxisMask::NAMES),
            toggle("按下时触发抑制", "ms_stab_press", true),
            toggle("松开时触发抑制", "ms_stab_rel", true),
            slider(
                "按键防抖强度",
                "ms_stab_str",
                0,
                100,
                80,
                1.,
                "%",
                "以触发前 30 ms 内的运动中位数为参考。强度越高，越接近按键前的运动。",
            ),
            slider(
                "扰动抑制时间",
                "ms_stab_hold",
                0,
                120,
                25,
                1.,
                "ms",
                "按键触发后保持稳定运动趋势的时间窗口（默认 25 ms）。",
            ),
            slider(
                "扰动恢复时间",
                "ms_stab_rec",
                0,
                100,
                35,
                1.,
                "ms",
                "抑制时间结束后平滑过渡回实时陀螺仪信号的时长（默认 35 ms）。",
            ),
        ]);
    }

    rows
}

fn point_x_limits(cfg: &MsGyroConfig, idx: usize) -> (f32, f32) {
    if cfg.accel.curve == CurveKind::Custom {
        let pts = &cfg.accel.custom_points;
        let lo = if idx == 0 {
            0.0
        } else {
            (pts[idx - 1][0] + 0.5).min(4000.0)
        };
        let hi = if idx + 1 >= pts.len() {
            4000.0
        } else {
            (pts[idx + 1][0] - 0.5).max(lo)
        };
        (lo, hi)
    } else {
        let pts = &cfg.accel.bezier_points;
        if pts.len() < 4 {
            return (0.0, 4000.0);
        }
        let idx = idx.min(pts.len() - 1);
        if idx % 3 == 0 {
            let lo = if idx == 0 { 0.0 } else { pts[idx - 3][0] + 1.0 };
            let hi = if idx + 3 >= pts.len() {
                4000.0
            } else {
                (pts[idx + 3][0] - 1.0).max(lo)
            };
            (lo, hi)
        } else if idx % 3 == 1 {
            (pts[idx - 1][0], pts[idx + 2][0])
        } else {
            (pts[idx - 2][0], pts[idx + 1][0])
        }
    }
}

pub(super) fn read_ms_value(cfg: &MsGyroConfig, selected_pt: usize, key: &str) -> Option<i32> {
    let v = match key {
        "ms_set_override" => i32::from(motion_ms::active_context().has_set_override),
        "ms_space" => cfg.space as i32,
        "ms_sens" => (cfg.sensitivity * 100.0).round() as i32,
        "ms_vratio" => (cfg.vertical_ratio * 100.0).round() as i32,
        "ms_inv_x" => i32::from(cfg.invert_x),
        "ms_inv_y" => i32::from(cfg.invert_y),
        "ms_roll" => cfg.roll_contribution.round() as i32,
        "ms_hold_pitch" => cfg.hold_angles[0].round() as i32,
        "ms_hold_yaw" => cfg.hold_angles[1].round() as i32,
        "ms_hold_roll" => cfg.hold_angles[2].round() as i32,
        "ms_autocal" => i32::from(cfg.auto_calibrate),
        "ms_curve" => cfg.accel.curve as i32,
        "ms_start_dps" => (cfg.accel.start_dps * 10.0).round() as i32,
        "ms_full_dps" => (cfg.accel.full_dps * 10.0).round() as i32,
        "ms_fast_mult" => (cfg.accel.fast_multiplier * 100.0).round() as i32,
        "ms_nat_half" => (cfg.accel.natural_half * 10.0).round() as i32,
        "ms_pow_ref" => (cfg.accel.power_ref * 10.0).round() as i32,
        "ms_pow_exp" => (cfg.accel.power_exp * 100.0).round() as i32,
        "ms_sig_mid" => (cfg.accel.sigmoid_mid * 10.0).round() as i32,
        "ms_sig_width" => (cfg.accel.sigmoid_width * 10.0).round() as i32,
        "ms_jump_width" => (cfg.accel.jump_width * 10.0).round() as i32,
        "ms_pt_x" | "ms_pt_y" => {
            let pts = if cfg.accel.curve == CurveKind::Bezier {
                &cfg.accel.bezier_points
            } else {
                &cfg.accel.custom_points
            };
            let pt = pts.get(selected_pt.min(pts.len().saturating_sub(1))).copied().unwrap_or([0.0, 1.0]);
            if key == "ms_pt_x" {
                (pt[0] * 10.0).round() as i32
            } else {
                (pt[1] * 100.0).round() as i32
            }
        }
        "ms_smoothing" => cfg.smoothing as i32,
        "ms_smooth_axis" => cfg.smooth_axis as i32,
        "ms_smooth_ms" => (cfg.smoothing_ms * 10.0).round() as i32,
        "ms_decay_thresh" => (cfg.decay_threshold * 10.0).round() as i32,
        "ms_euro_cut" => (cfg.one_euro_cutoff * 10.0).round() as i32,
        "ms_euro_beta" => (cfg.one_euro_beta * 100.0).round() as i32,
        "ms_noise_thresh" => (cfg.noise_threshold * 100.0).round() as i32,
        "ms_cutoff_dps" => (cfg.cutoff_dps * 100.0).round() as i32,
        "ms_recover_ms" => cfg.recovery_ms.round() as i32,
        "ms_idle_axis" => cfg.idle_axis as i32,
        "ms_brake_str" => (cfg.brake_strength * 100.0).round() as i32,
        "ms_brake_thresh" => cfg.brake_threshold.round() as i32,
        "ms_brake_axis" => cfg.brake_axis as i32,
        "ms_snap_deg" => (cfg.angle_snap * 10.0).round() as i32,
        "ms_snap_ease" => i32::from(cfg.angle_snap_ease),
        "ms_snap_axis" => cfg.snap_axis as i32,
        "ms_stab_en" => i32::from(cfg.stability_enabled),
        "ms_stab_axis" => cfg.stability_axis as i32,
        "ms_stab_press" => i32::from(cfg.stability_press),
        "ms_stab_rel" => i32::from(cfg.stability_release),
        "ms_stab_str" => (cfg.stability_strength * 100.0).round() as i32,
        "ms_stab_hold" => cfg.stability_hold_ms.round() as i32,
        "ms_stab_rec" => cfg.stability_recover_ms.round() as i32,
        _ => return None,
    };
    Some(v)
}

pub(super) fn write_ms_value(key: &str, n: i32, selected_pt: usize) -> Result<(), String> {
    if key == "ms_set_override" {
        return motion_ms::set_current_set_override(n != 0);
    }
    motion_ms::update_config(|c| {
        match key {
            "ms_space" => c.space = SpaceKind::from_i32(n),
            "ms_sens" => c.sensitivity = (n as f32 / 100.0).clamp(0.10, 5.00),
            "ms_vratio" => c.vertical_ratio = (n as f32 / 100.0).clamp(0.10, 2.50),
            "ms_inv_x" => c.invert_x = n != 0,
            "ms_inv_y" => c.invert_y = n != 0,
            "ms_roll" => c.roll_contribution = (n as f32).clamp(-100.0, 100.0),
            "ms_hold_pitch" => c.hold_angles[0] = (n as f32).clamp(-85.0, 85.0),
            "ms_hold_yaw" => c.hold_angles[1] = (n as f32).clamp(-85.0, 85.0),
            "ms_hold_roll" => c.hold_angles[2] = (n as f32).clamp(-85.0, 85.0),
            "ms_autocal" => c.auto_calibrate = n != 0,
            "ms_curve" => c.accel.curve = CurveKind::from_i32(n),
            "ms_start_dps" => {
                c.accel.start_dps = (n as f32 / 10.0).clamp(0.0, 1000.0);
                if c.accel.full_dps <= c.accel.start_dps + 1.0 {
                    c.accel.full_dps = (c.accel.start_dps + 10.0).min(2000.0);
                }
            }
            "ms_full_dps" => {
                c.accel.full_dps = (n as f32 / 10.0).clamp(c.accel.start_dps + 1.0, 2000.0);
            }
            "ms_fast_mult" => c.accel.fast_multiplier = (n as f32 / 100.0).clamp(1.0, 5.0),
            "ms_nat_half" => c.accel.natural_half = (n as f32 / 10.0).clamp(1.0, 1000.0),
            "ms_pow_ref" => c.accel.power_ref = (n as f32 / 10.0).clamp(0.5, 1000.0),
            "ms_pow_exp" => c.accel.power_exp = (n as f32 / 100.0).clamp(0.1, 5.0),
            "ms_sig_mid" => c.accel.sigmoid_mid = (n as f32 / 10.0).clamp(1.0, 1000.0),
            "ms_sig_width" => c.accel.sigmoid_width = (n as f32 / 10.0).clamp(0.5, 500.0),
            "ms_jump_width" => c.accel.jump_width = (n as f32 / 10.0).clamp(0.0, 200.0),
            "ms_pt_x" => {
                let target_x = (n as f32 / 10.0).clamp(0.0, 4000.0);
                move_selected_point(c, selected_pt, Some(target_x), None)?;
            }
            "ms_pt_y" => {
                let target_y = (n as f32 / 100.0).clamp(0.05, 10.0);
                move_selected_point(c, selected_pt, None, Some(target_y))?;
            }
            "ms_smoothing" => c.smoothing = SmoothingKind::from_i32(n),
            "ms_smooth_axis" => c.smooth_axis = AxisMask::from_i32(n),
            "ms_smooth_ms" => c.smoothing_ms = (n as f32 / 10.0).clamp(0.0, 100.0),
            "ms_decay_thresh" => c.decay_threshold = (n as f32 / 10.0).clamp(5.0, 300.0),
            "ms_euro_cut" => c.one_euro_cutoff = (n as f32 / 10.0).clamp(0.1, 30.0),
            "ms_euro_beta" => c.one_euro_beta = (n as f32 / 100.0).clamp(0.0, 2.0),
            "ms_noise_thresh" => c.noise_threshold = (n as f32 / 100.0).clamp(0.0, 5.0),
            "ms_cutoff_dps" => c.cutoff_dps = (n as f32 / 100.0).clamp(0.0, 15.0),
            "ms_recover_ms" => c.recovery_ms = (n as f32).clamp(0.0, 250.0),
            "ms_idle_axis" => c.idle_axis = AxisMask::from_i32(n),
            "ms_brake_str" => c.brake_strength = (n as f32 / 100.0).clamp(0.0, 1.0),
            "ms_brake_thresh" => c.brake_threshold = (n as f32).clamp(1.0, 150.0),
            "ms_brake_axis" => c.brake_axis = AxisMask::from_i32(n),
            "ms_snap_deg" => c.angle_snap = (n as f32 / 10.0).clamp(0.0, 30.0),
            "ms_snap_ease" => c.angle_snap_ease = n != 0,
            "ms_snap_axis" => c.snap_axis = AxisMask::from_i32(n),
            "ms_stab_en" => c.stability_enabled = n != 0,
            "ms_stab_axis" => c.stability_axis = AxisMask::from_i32(n),
            "ms_stab_press" => c.stability_press = n != 0,
            "ms_stab_rel" => c.stability_release = n != 0,
            "ms_stab_str" => c.stability_strength = (n as f32 / 100.0).clamp(0.0, 1.0),
            "ms_stab_hold" => c.stability_hold_ms = (n as f32).clamp(0.0, 120.0),
            "ms_stab_rec" => c.stability_recover_ms = (n as f32).clamp(0.0, 100.0),
            _ => return Err("未知的 MS 陀螺仪参数".into()),
        }
        Ok(())
    })
}

pub(super) fn move_selected_point(
    c: &mut MsGyroConfig,
    selected_pt: usize,
    new_x: Option<f32>,
    new_y: Option<f32>,
) -> Result<(), String> {
    if c.accel.curve == CurveKind::Custom {
        if c.accel.custom_points.len() < 2 {
            c.accel.custom_points = default_custom_points();
        }
        let idx = selected_pt.min(c.accel.custom_points.len() - 1);
        let (lo, hi) = point_x_limits(c, idx);
        if let Some(x) = new_x {
            c.accel.custom_points[idx][0] = x.clamp(lo, hi);
        }
        if let Some(y) = new_y {
            c.accel.custom_points[idx][1] = y.clamp(0.05, 10.0);
        }
        return Ok(());
    }
    if c.accel.curve == CurveKind::Bezier {
        if bezier_validate(&c.accel.bezier_points).is_err() {
            c.accel.bezier_points = default_bezier_points();
        }
        let len = c.accel.bezier_points.len();
        let idx = selected_pt.min(len - 1);
        let mut cand = c.accel.bezier_points.clone();
        let (lo, hi) = point_x_limits(c, idx);
        let old = cand[idx];
        let nx = new_x.unwrap_or(old[0]).clamp(lo, hi);
        let ny = new_y.unwrap_or(old[1]).clamp(0.05, 10.0);
        let dx = nx - old[0];
        let dy = ny - old[1];
        cand[idx] = [nx, ny];
        // Translate adjacent handles smoothly with their anchor while clamping monotone X
        if idx % 3 == 0 {
            if idx > 0 {
                let seg_lo = cand[idx - 3][0];
                cand[idx - 1][0] = (cand[idx - 1][0] + dx).clamp(seg_lo, nx);
                cand[idx - 1][1] = (cand[idx - 1][1] + dy).clamp(0.0, 10.0);
            }
            if idx + 1 < len {
                let seg_hi = cand[idx + 3][0];
                cand[idx + 1][0] = (cand[idx + 1][0] + dx).clamp(nx, seg_hi);
                cand[idx + 1][1] = (cand[idx + 1][1] + dy).clamp(0.0, 10.0);
            }
        }
        // Ensure inner handles never violate Bernstein monotone-X condition
        for base in (0..len - 1).step_by(3) {
            let a0 = cand[base][0];
            let a3 = cand[base + 3][0];
            cand[base + 1][0] = cand[base + 1][0].clamp(a0, a3);
            cand[base + 2][0] = cand[base + 2][0].clamp(a0, a3);
        }
        bezier_validate(&cand)?;
        c.accel.bezier_points = cand;
    }
    Ok(())
}

pub(super) fn draw_banner(f: &mut Frame, x: i32, y: i32, w: i32) {
    let shield_on = crate::hid::mapped::source_bridge();
    let phys_label = crate::hid::winusb::physical_label();
    let xbox_no_imu = matches!(phys_label, Some("Xbox 360" | "Xbox One"));
    let t = motion_ms::telemetry();
    let direct = motion_ms::relay_passes_through();

    let (dot_col, status_line) = if xbox_no_imu {
        (
            0xf19645,
            format!(
                "当前实体手柄（{}）无硬件陀螺仪 · 接入 PS4 / PS5 / Switch Pro / Switch 2 Pro 后自动接管",
                phys_label.unwrap_or("Xbox")
            ),
        )
    } else if direct && shield_on && motion_ms::output_bias_active() {
        (GREEN, "中转手柄 · 已校准静止零偏，保留 1∶1 增益和原始加速度".into())
    } else if direct && shield_on {
        if crate::hid::winusb::physical_connected() {
            (GREEN, "中转手柄 · 六轴 1∶1 直通，保留三轴角速度和三轴加速度".into())
        } else {
            (CYAN, "中转手柄 · 六轴 1∶1 直通，等待连接实体手柄".into())
        }
    } else if shield_on && crate::hid::winusb::physical_connected() {
        let mode_tag = if crate::hid::switcher::is_hidhide_only() {
            "HIDHIDE 免换驱动"
        } else {
            "GIH WinUSB"
        };
        (
            GREEN,
            format!(
                "中转手柄 MS 引擎实时生效中（{mode_tag} · 实体: {}） · Steam VDF 底座已锁定为 1:1 零滤波无损线性",
                phys_label.unwrap_or("已连接")
            ),
        )
    } else if shield_on {
        let mode_tag = if crate::hid::switcher::is_hidhide_only() {
            "HIDHIDE"
        } else {
            "GIH"
        };
        (
            CYAN,
            format!(
                "{mode_tag} 预备屏蔽已就绪 · 插入或蓝牙连接实体手柄即刻由中转手柄执行 MS 空间与响应曲线"
            ),
        )
    } else {
        (
            0xf19645,
            "当前未开启屏蔽模式 · 参数已实时保存，开启「手柄访问 -> GIH 屏蔽模式 / HIDHIDE 屏蔽模式」后由中转手柄执行".into(),
        )
    };

    let ctx = motion_ms::active_context();
    let set_tag = if ctx.editor_set_id == "0" {
        if ctx.override_count > 0 {
            format!("{}（基础曲线 · 另有 {} 个独立操作集）", ctx.editor_set_title, ctx.override_count)
        } else {
            format!("{}（基础曲线）", ctx.editor_set_title)
        }
    } else if ctx.has_set_override {
        format!("{}（独立 MS 曲线）", ctx.editor_set_title)
    } else {
        format!("{}（继承默认操作集 · 修改任意项将自动独立）", ctx.editor_set_title)
    };
    let vdf_tag = if ctx.has_vdf_sidecar {
        format!("独立旁路存档 · {}  ·  操作集：{}", ctx.vdf_label, set_tag)
    } else {
        format!("全局默认存档  ·  操作集：{}", set_tag)
    };

    f.tile(x + 12, y + 10, 4, 54, dot_col).radius = 2;
    f.text(x + 24, y + 6, w - 36, 22, status_line, 13, WHITE).bold = true;
    f.text(x + 24, y + 28, w - 36, 20, vdf_tag, 12, GREEN);
    let cal_tag = if motion_ms::output_bias_active() {
        "零偏已锁定"
    } else if direct {
        "直通时不扣除 MS 零偏"
    } else if t.bias_calibrated {
        "零偏已锁定"
    } else {
        "零偏未锁定"
    };
    f.text(
        x + 24,
        y + 49,
        w - 36,
        20,
        format!(
            "实时遥测  ·  输入转速 {:.1} °/s   →   曲线增益 {:.2}×   →   输出 {:.1} °/s   ·   运行中操作集：{}   ·   {cal_tag}",
            t.curve_speed_dps,
            if t.current_gain > 0.0 { t.current_gain } else { 1.0 },
            t.out_speed_dps,
            ctx.live_set_title,
        ),
        11,
        CYAN,
    );
}

pub(super) fn draw_grip_toolbar(f: &mut Frame, x: i32, y: i32, w: i32) {
    let inner = w - 28;
    let bw = (inner - 10) / 2;
    f.btn(x + 14, y + 8, bw, 32, "重置握持角度", "msbtn:reset_hold", KEY)
        .font = 12;
    f.btn(
        x + 14 + bw + 10,
        y + 8,
        inner - bw - 10,
        32,
        "陀螺仪静止校准",
        "msbtn:open_calib",
        BLUE,
    )
    .font = 12;
}

fn render_calib_waveform_image(w: usize, h: usize, snap: &CalibSnapshot) -> Image {
    let mut buf = vec![0u8; w * h * 4];
    let bg = premul(16, 21, 29, 255);
    for px in buf.chunks_exact_mut(4) {
        px.copy_from_slice(&bg);
    }

    let max_dps = 12.0f32;
    let y_of = |dps: f32| -> f32 {
        let clamped = dps.clamp(-max_dps, max_dps);
        ((max_dps - clamped) / (2.0 * max_dps)) * (h.saturating_sub(1)) as f32
    };

    // Stability tolerance band (+/- 1.75 dps around 0)
    let band_top = y_of(1.75).round() as i32;
    let band_bot = y_of(-1.75).round() as i32;
    for py in band_top.max(0)..=band_bot.min(h as i32 - 1) {
        for px in 0..w as i32 {
            blend_px(&mut buf, w, h, px, py, premul(46, 160, 92, 34));
        }
    }

    // Horizontal grid lines at +/-10, +/-5, 0 dps
    for &(dps, alpha) in &[(-10.0, 45u8), (-5.0, 55), (0.0, 125), (5.0, 55), (10.0, 45)] {
        let py = y_of(dps).round() as i32;
        let col_px = if dps == 0.0 {
            premul(120, 148, 178, alpha)
        } else {
            premul(70, 88, 108, alpha)
        };
        for px in 0..w as i32 {
            blend_px(&mut buf, w, h, px, py, col_px);
        }
    }

    // Vertical time ticks (6 divisions across 3 seconds)
    for k in 1..6 {
        let px = (w * k / 6) as i32;
        for py in (0..h as i32).step_by(3) {
            blend_px(&mut buf, w, h, px, py, premul(64, 80, 98, 55));
        }
    }

    // 3-axis live polylines: X (Pitch, Coral Red), Y (Yaw, Emerald Green), Z (Roll, Sky Blue)
    let colors: [(u8, u8, u8); 3] = [(255, 110, 110), (92, 224, 138), (82, 184, 255)];
    let n = snap.samples.len();
    if n >= 2 {
        let cap = 180usize.max(n);
        let x_of = |i: usize| -> f32 {
            let slot = cap - n + i;
            slot as f32 / (cap - 1) as f32 * (w.saturating_sub(1)) as f32
        };
        for axis in 0..3 {
            let rgb = colors[axis];
            for i in 1..n {
                let x0 = x_of(i - 1);
                let y0 = y_of(snap.samples[i - 1][axis]);
                let x1 = x_of(i);
                let y1 = y_of(snap.samples[i][axis]);
                draw_seg(&mut buf, w, h, x0, y0, x1, y1, rgb, 0.95, 1.15);
            }
        }
    }

    let pixel_buf = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&buf, w as u32, h as u32);
    Image::from_rgba8_premultiplied(pixel_buf)
}

pub(super) fn draw_reset_modal(f: &mut Frame, target: &motion_ms::ResetTarget) {
    let w = 586.min(f.w - 48);
    let h = 256;
    let x = (f.w - w) / 2;
    let y = 44 + (f.h - 44 - h) / 2;
    f.tile(0, 44, f.w, f.h - 44, 0xb0080b11).action = "dismiss".into();
    let card = f.boxy(x, y, w, h, 0x141c26);
    card.action = "block".into();
    card.edge = col(0x3a4d62);
    f.text(x + 24, y + 16, w - 84, 28, "恢复 MS 曲线默认设置？", 19, WHITE).bold = true;
    f.icon(x + w - 46, y + 14, 32, 28, "\u{e711}", "dismiss", DIM);
    let name = format!("{}  ·  {}", crate::i18n::tr(&target.label), crate::i18n::set_title(&target.set_title));
    f.text(x + 24, y + 50, w - 48, 22, name, 13, CYAN).verbatim = true;
    f.tile(x + 24, y + 84, w - 48, 1, EDGE);
    f.text(x + 24, y + 95, w - 48, 25, "恢复六轴 1∶1 直通，保留 MS 开关和 Steam 映射。", 14, WHITE);
    f.text(x + 24, y + 124, w - 48, 24, target.scope, 13, WHITE);
    f.text(x + 24, y + 151, w - 48, 24, "灵敏度、握持角度、滤波和自定义控制点将恢复默认值。", 13, DIM);
    f.btn(x + w - 272, y + 198, 102, 36, "取消", "dismiss", KEY);
    f.btn(x + w - 158, y + 198, 134, 36, "确认恢复", "msbtn:confirm_defaults", BLUE);
}

pub(super) fn draw_calib_modal(f: &mut Frame, w: i32, h: i32) {
    let snap = motion_ms::calib_snapshot();
    let mw = 684.min(w - 40);
    let mh = 436.min(h - 72);
    let mx = (w - mw) / 2;
    let my = (44 + (h - 44 - mh) / 2).max(52);

    // Dimmed backdrop (dismiss closes only the calibration modal; excluded from hover tint)
    f.tile(0, 44, w, h - 44, 0xaa080b11).action = "dismiss".into();
    let card = f.boxy(mx, my, mw, mh, 0x11171f);
    card.action = "block".into();
    card.edge = col(0x3a4d62);

    // Header
    f.text(mx + 20, my + 12, 340, 28, "陀螺仪静止校准", 18, WHITE).bold = true;
    let (pill_txt, pill_bg, pill_ink) = match snap.phase {
        CalibUiPhase::Running if !snap.has_signal => ("等待实体手柄数据".into(), ROW, MUTED),
        CalibUiPhase::Running if snap.shake_resets > 0 => (
            format!("晃动已重置 · {:.1}s", snap.remaining_s),
            0x3f2d14,
            0xffc069,
        ),
        CalibUiPhase::Running => (
            format!("正在校准 · 倒计时 {:.1}s", snap.remaining_s),
            0x143852,
            CYAN,
        ),
        CalibUiPhase::Completed if motion_ms::idle_bias_active() =>
            ("闲置校准已生效".into(), 0x1b3a24, GREEN),
        CalibUiPhase::Completed => ("校准完成 · 零偏已锁定".into(), 0x1b3a24, GREEN),
        CalibUiPhase::Idle if !snap.has_signal => ("等待实体手柄数据".into(), ROW, MUTED),
        CalibUiPhase::Idle if snap.calibrated => ("已校准 · 实时波形监测中".into(), 0x1b3a24, GREEN),
        CalibUiPhase::Idle => ("准备就绪".into(), ROW, DIM),
    };
    let pill = f.boxy(mx + mw - 236, my + 13, 184, 26, pill_bg);
    pill.radius = 13;
    let pt = f.text(mx + mw - 236, my + 13, 184, 26, pill_txt, 12, pill_ink);
    pt.align = 1;
    pt.bold = true;
    f.icon(mx + mw - 42, my + 10, 34, 30, "\u{e711}", "msbtn:close_calib", DIM);

    f.text(
        mx + 20,
        my + 42,
        mw - 40,
        20,
        "将实体手柄平放 3 秒。校准用于中转和虚拟输出，断开手柄或停止中转后失效。",
        12,
        DIM,
    );

    // Waveform plot + Y-axis labels
    let plot_x = mx + 58;
    let plot_y = my + 70;
    let plot_w = mw - 78;
    let plot_h = 176;
    f.text(mx + 12, plot_y - 4, 42, 16, "+12°/s", 10, DIM).align = 2;
    f.text(mx + 12, plot_y + plot_h / 2 - 8, 42, 16, "0°/s", 10, WHITE).align = 2;
    f.text(mx + 12, plot_y + plot_h - 14, 42, 16, "-12°/s", 10, DIM).align = 2;

    let border = f.boxy(plot_x - 1, plot_y - 1, plot_w + 2, plot_h + 2, INPUT);
    border.edge = col(EDGE);
    let wave = f.tile(plot_x, plot_y, plot_w, plot_h, 0);
    wave.kind = 1;
    wave.photo = render_calib_waveform_image(plot_w as usize, plot_h as usize, &snap);

    // Live 3-axis numeric legend cards
    let ly = plot_y + plot_h + 10;
    let cw = (mw - 40 - 16) / 3;
    for (idx, (title, accent)) in [
        ("X 俯仰", 0xff6e6e),
        ("Y 偏航", 0x5ce08a),
        ("Z 横滚", 0x52b8ff),
    ]
    .into_iter()
    .enumerate()
    {
        let cx = mx + 20 + idx as i32 * (cw + 8);
        let box_t = f.boxy(cx, ly, cw, 50, SURF);
        box_t.edge = col(EDGE);
        f.tile(cx + 10, ly + 11, 8, 8, accent).radius = 4;
        f.text(cx + 24, ly + 5, cw - 30, 19, title, 12, accent).bold = true;
        f.text(
            cx + 10,
            ly + 25,
            cw - 16,
            20,
            format!(
                "输入 {:+.2}°/s  ·  零偏 {:+.2}",
                snap.latest_dps[idx], snap.bias_dps[idx]
            ),
            11,
            WHITE,
        );
    }

    // Countdown progress bar
    let py = ly + 62;
    let pw = mw - 40;
    let bar_bg = f.boxy(mx + 20, py, pw, 30, ROW);
    bar_bg.radius = 6;
    let fill_w = ((pw as f32) * snap.progress).round() as i32;
    if fill_w > 2 {
        let fill_col = match snap.phase {
            CalibUiPhase::Completed => 0x2a7d46,
            CalibUiPhase::Running if snap.shake_resets > 0 => 0x9e6718,
            _ => BLUE,
        };
        let fill = f.boxy(mx + 20, py, fill_w.min(pw), 30, fill_col);
        fill.radius = 6;
    }
    let bar_text = match snap.phase {
        CalibUiPhase::Running if !snap.has_signal => {
            "等待接收实体手柄陀螺仪数据（请确认手柄已连接并开启屏蔽模式）".into()
        }
        CalibUiPhase::Running if snap.shake_resets > 0 => format!(
            "检测到晃动，已自动重置倒计时 · 剩余 {:.1} 秒（当前波动 {:.2} °/s）",
            snap.remaining_s, snap.spread_dps
        ),
        CalibUiPhase::Running => format!(
            "正在静止采样 · 倒计时 {:.1} 秒（当前波动 {:.2} °/s，请勿触碰手柄）",
            snap.remaining_s, snap.spread_dps
        ),
        CalibUiPhase::Completed if motion_ms::relay_passes_through() =>
            "静止零偏已应用，保留 1∶1 增益。点击「清除偏移」恢复原样直通。".into(),
        CalibUiPhase::Completed => format!(
            "✓ 校准完成！三轴静止零偏已应用（采样波动 {:.2} °/s）",
            snap.spread_dps
        ),
        CalibUiPhase::Idle => format!(
            "点击下方按钮开始静止校准 · 当前波动 {:.2} °/s",
            snap.spread_dps
        ),
    };
    let bt = f.text(mx + 28, py, pw - 16, 30, bar_text, 12, WHITE);
    bt.align = 1;
    bt.bold = true;

    // Bottom buttons
    let by = my + mh - 46;
    let start_label = match snap.phase {
        CalibUiPhase::Running => "重新开始静止校准 (3 秒)",
        CalibUiPhase::Completed => "重新静止校准 (3 秒)",
        CalibUiPhase::Idle => "开始静止校准 (3 秒)",
    };
    f.btn(mx + 20, by, 196, 32, start_label, "msbtn:start_calib", BLUE)
        .font = 13;
    f.btn(mx + 226, by, 112, 32, "清除偏移", "msbtn:clear_calib", KEY)
        .font = 12;
    f.btn(mx + mw - 110, by, 90, 32, "关闭", "msbtn:close_calib", KEY)
        .font = 12;
}

pub(super) fn draw_stab_buttons(f: &mut Frame, cfg: &MsGyroConfig, x: i32, y: i32, w: i32) {
    let count = (cfg.stability_buttons & 0x03FF).count_ones();
    f.text(
        x + 14,
        y + 6,
        w - 28,
        22,
        format!("触发按键（按下/松开时短暂保持之前的瞄准趋势） · 已选 {count} 项"),
        12,
        CYAN,
    )
    .bold = true;
    let cols = 5;
    let inner = w - 28;
    for (idx, (bit, name)) in PHYS_BTN_LABELS.iter().copied().enumerate() {
        let col_i = idx as i32 % cols;
        let row_i = idx as i32 / cols;
        let left = col_i * inner / cols;
        let right = (col_i + 1) * inner / cols;
        let on = (cfg.stability_buttons & bit) != 0;
        f.btn(
            x + 14 + left,
            y + 34 + row_i * 38,
            right - left - 6,
            32,
            name,
            format!("msbtn:stab:{bit}"),
            if on { BLUE } else { KEY },
        )
        .font = 12;
    }
}

pub(super) fn draw_curve_canvas(
    f: &mut Frame,
    cfg: &MsGyroConfig,
    selected_pt: usize,
    x: i32,
    y: i32,
    w: i32,
) {
    let (max_x, max_y) = plot_bounds(&cfg.accel);
    let t = motion_ms::telemetry();
    let editable = matches!(cfg.accel.curve, CurveKind::Custom | CurveKind::Bezier);

    let chart_title = if editable {
        "自定义加速曲线"
    } else {
        "加速倍率预览"
    };
    f.text(
        x + 14,
        y + 6,
        w / 2,
        22,
        if w < 680 {
            chart_title.to_string()
        } else {
            format!(
                "{chart_title}  ·  {}  （倍率 0–{max_y:.1}× / 输入转速 0–{max_x:.0} °/s）",
                CurveKind::NAMES[cfg.accel.curve as usize]
            )
        },
        13,
        WHITE,
    )
    .bold = true;

    let live_gain = eval_gain(&cfg.accel, t.curve_speed_dps);
    f.text(
        x + w / 2,
        y + 6,
        w / 2 - 14,
        22,
        format!(
            "实时工作点: {:.1} °/s  →  {:.2}×",
            t.curve_speed_dps, live_gain
        ),
        12,
        CYAN,
    )
    .align = 2;

    let plot_x = x + 52;
    let plot_y = y + 32;
    let plot_w = (w - 68).max(120);
    let plot_h = 172;

    // Y-axis ticks
    f.text(x + 8, plot_y - 4, 40, 16, format!("{max_y:.1}×"), 11, DIM)
        .align = 2;
    let y1 = plot_y + ((1.0 - (1.0 / max_y).clamp(0.0, 1.0)) * (plot_h - 1) as f32).round() as i32;
    f.text(x + 8, y1 - 8, 40, 16, "1.0×", 11, CYAN).align = 2;
    f.text(x + 8, plot_y + plot_h - 14, 40, 16, "0.0×", 11, DIM)
        .align = 2;

    // 32-bit DIB interactive plot tile (kind 15 if editable, kind 1 if read-only preview)
    let border = f.boxy(plot_x - 1, plot_y - 1, plot_w + 2, plot_h + 2, INPUT);
    border.edge = col(EDGE);
    let img = render_curve_image(
        plot_w as usize,
        plot_h as usize,
        &cfg.accel,
        selected_pt,
        t.curve_speed_dps,
    );
    let canvas = f.tile(plot_x, plot_y, plot_w, plot_h, 0);
    canvas.photo = img;
    if editable {
        canvas.kind = 15;
        canvas.action = "mscurve".into();
    } else {
        canvas.kind = 1;
    }

    // X-axis ticks
    for (k, align) in [(0, 0), (2, 1), (5, 2)] {
        let tx = plot_x + (plot_w * k) / 5 - if k == 5 { 68 } else if k == 2 { 34 } else { 0 };
        f.text(
            tx,
            plot_y + plot_h + 3,
            68,
            16,
            format!("{:.0} °/s", max_x * k as f32 / 5.0),
            11,
            DIM,
        )
        .align = align;
    }

    // Bottom toolbar for Custom / Bezier control points (or hint for parametric curves)
    let bar_y = plot_y + plot_h + 22;
    if editable {
        let pts = if cfg.accel.curve == CurveKind::Bezier {
            &cfg.accel.bezier_points
        } else {
            &cfg.accel.custom_points
        };
        let n = pts.len();
        if n == 0 { return; }
        let idx = selected_pt.min(n - 1);
        let role = if cfg.accel.curve == CurveKind::Bezier {
            match idx % 3 {
                0 => format!("锚点 {}", idx / 3 + 1),
                1 => "起始手柄".into(),
                _ => "结束手柄".into(),
            }
        } else {
            format!("控制点 {}", idx + 1)
        };
        let add_label = if cfg.accel.curve == CurveKind::Bezier {
            "＋ 添加锚点"
        } else {
            "＋ 添加控制点"
        };
        f.btn(x + 14, bar_y, 76, 28, "‹ 上一点", "msbtn:pt_prev", KEY)
            .font = 12;
        f.text(
            x + 96,
            bar_y,
            188,
            28,
            format!(
                "{role} ({}/{n}) · {:.0}°/s, {:.2}×",
                idx + 1,
                pts[idx][0],
                pts[idx][1]
            ),
            12,
            CYAN,
        )
        .align = 1;
        f.btn(x + 290, bar_y, 76, 28, "下一点 ›", "msbtn:pt_next", KEY)
            .font = 12;
        let bar_y = if w < 680 { bar_y + 34 } else { bar_y };
        let right = if w < 680 { x + (w + 282) / 2 } else { x + w - 14 };
        f.btn(right - 88, bar_y, 88, 28, "重置直线", "msbtn:pt_reset", KEY)
            .font = 12;
        f.btn(right - 182, bar_y, 88, 28, "删除选中点", "msbtn:pt_del", KEY)
            .font = 12;
        f.btn(right - 282, bar_y, 94, 28, add_label, "msbtn:pt_add", BLUE)
            .font = 12;
    } else {
        f.text(
            x + 14,
            bar_y,
            w - 28,
            26,
            if w < 680 {
                "选自定义或贝塞尔曲线后，可拖动控制点。"
            } else {
                "提示：切换到「自定义控制点」或「贝塞尔曲线」可直接在画布上鼠标拖拽自由塑形。"
            },
            12,
            MUTED,
        );
    }
}

pub(super) fn handle_canvas_pointer(
    selected_pt: &mut usize,
    op: &str,
    nx_10000: i32,
    ny_10000: i32,
) -> Result<(), String> {
    let cfg = motion_ms::config();
    if !matches!(cfg.accel.curve, CurveKind::Custom | CurveKind::Bezier) {
        return Ok(());
    }
    let (max_x, max_y) = plot_bounds(&cfg.accel);
    let ux = (nx_10000 as f32 / 10000.0).clamp(0.0, 1.0);
    let uy = 1.0 - (ny_10000 as f32 / 10000.0).clamp(0.0, 1.0);
    let click_dps = ux * max_x;
    let click_gain = (uy * max_y).clamp(0.05, 10.0);

    let pts = if cfg.accel.curve == CurveKind::Bezier {
        &cfg.accel.bezier_points
    } else {
        &cfg.accel.custom_points
    };

    match op {
        "down" => {
            // Select nearest control point in normalized screen space
            let mut best = (*selected_pt).min(pts.len().saturating_sub(1));
            let mut best_d2 = f32::INFINITY;
            for (i, p) in pts.iter().enumerate() {
                let dx = p[0] / max_x - ux;
                let dy = p[1] / max_y - uy;
                let d2 = dx * dx + dy * dy;
                if d2 < best_d2 {
                    best_d2 = d2;
                    best = i;
                }
            }
            *selected_pt = best;
            if best_d2 <= 0.015 {
                motion_ms::update_config(|c| {
                    move_selected_point(c, best, Some(click_dps), Some(click_gain))
                })?;
            }
        }
        "drag" => {
            let idx = (*selected_pt).min(pts.len().saturating_sub(1));
            let _ = motion_ms::update_config(|c| {
                move_selected_point(c, idx, Some(click_dps), Some(click_gain))
            });
        }
        "add_at" => {
            insert_anchor_at(selected_pt, Some((click_dps, click_gain)))?;
        }
        "rclick" => {
            // Delete nearest interior anchor if clicked close to it
            let mut nearest = None;
            let mut best_d2 = 0.008f32;
            for (i, p) in pts.iter().enumerate() {
                if cfg.accel.curve == CurveKind::Bezier && i % 3 != 0 {
                    continue;
                }
                let dx = p[0] / max_x - ux;
                let dy = p[1] / max_y - uy;
                let d2 = dx * dx + dy * dy;
                if d2 < best_d2 {
                    best_d2 = d2;
                    nearest = Some(i);
                }
            }
            if let Some(i) = nearest {
                *selected_pt = i;
                delete_selected_anchor(selected_pt)?;
            }
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn insert_anchor_at(
    selected_pt: &mut usize,
    at: Option<(f32, f32)>,
) -> Result<(), String> {
    motion_ms::update_config(|c| {
        if c.accel.curve == CurveKind::Custom {
            if c.accel.custom_points.len() >= 32 {
                return Err("已达到自定义折线 32 个节点上限".into());
            }
            let (dps, gain) = if let Some((x, y)) = at {
                (x.clamp(0.5, 3999.0), y.clamp(0.05, 10.0))
            } else {
                let idx = (*selected_pt).min(c.accel.custom_points.len().saturating_sub(2));
                let a = c.accel.custom_points[idx];
                let b = c.accel.custom_points[idx + 1];
                ((a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5)
            };
            let pos = c
                .accel
                .custom_points
                .iter()
                .position(|p| p[0] > dps)
                .unwrap_or(c.accel.custom_points.len());
            if c.accel
                .custom_points
                .iter()
                .any(|p| (p[0] - dps).abs() < 0.5)
            {
                return Err("该转速附近已存在节点，请拖动现有节点".into());
            }
            c.accel.custom_points.insert(pos, [dps, gain]);
            *selected_pt = pos;
            return Ok(());
        }
        if c.accel.curve == CurveKind::Bezier {
            let dps = if let Some((x, _)) = at {
                x.clamp(1.0, 3999.0)
            } else {
                let anchor_base = ((*selected_pt) / 3) * 3;
                let pts = &c.accel.bezier_points;
                if anchor_base + 3 < pts.len() {
                    (pts[anchor_base][0] + pts[anchor_base + 3][0]) * 0.5
                } else if pts.len() >= 4 {
                    (pts[pts.len() - 4][0] + pts[pts.len() - 1][0]) * 0.5
                } else {
                    100.0
                }
            };
            let (split_pts, new_idx) = bezier_split(c.accel.bezier_points.clone(), dps)?;
            c.accel.bezier_points = split_pts;
            *selected_pt = new_idx;
        }
        Ok(())
    })
}

pub(super) fn delete_selected_anchor(selected_pt: &mut usize) -> Result<(), String> {
    motion_ms::update_config(|c| {
        if c.accel.curve == CurveKind::Custom {
            let len = c.accel.custom_points.len();
            if len <= 2 {
                return Err("至少需要保留首尾 2 个节点".into());
            }
            let idx = (*selected_pt).min(len - 1);
            if idx == 0 || idx + 1 == len {
                return Err("首尾端点不可删除，可直接拖动调整其位置".into());
            }
            c.accel.custom_points.remove(idx);
            *selected_pt = idx.saturating_sub(1);
            return Ok(());
        }
        if c.accel.curve == CurveKind::Bezier {
            let len = c.accel.bezier_points.len();
            if len <= 4 {
                return Err("贝塞尔曲线至少需要保留首尾 2 个锚点".into());
            }
            let anchor = (((*selected_pt) + 1) / 3) * 3;
            let anchor = anchor.min(len - 1);
            if anchor == 0 || anchor + 1 == len {
                return Err("首尾锚点不可删除，请选择中间锚点删除".into());
            }
            // Remove [in_handle, anchor, out_handle] merging the two adjacent cubic spans cleanly
            c.accel.bezier_points.drain(anchor - 1..=anchor + 1);
            bezier_validate(&c.accel.bezier_points)?;
            *selected_pt = anchor.saturating_sub(3);
        }
        Ok(())
    })
}

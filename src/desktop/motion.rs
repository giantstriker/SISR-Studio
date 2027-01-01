use super::*;
type S = &'static str;

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Section,
    Slider(f64, S, S),
    Toggle,
    Choice(&'static [S]),
    Picker,
    MsBanner,
    MsGripToolbar,
    MsCurveCanvas,
    MsStabButtons,
}
#[derive(Clone, Copy)]
pub(super) struct Field {
    pub(super) label: S,
    pub(super) key: S,
    pub(super) lo: i32,
    pub(super) hi: i32,
    pub(super) default: i32,
    pub(super) kind: Kind,
    pub(super) condition: Option<(S, &'static [i32])>,
}
pub(super) fn section(label: S) -> Field {
    Field {
        label,
        key: "",
        lo: 0,
        hi: 0,
        default: 0,
        kind: Kind::Section,
        condition: None,
    }
}
pub(super) fn slider(
    label: S,
    key: S,
    lo: i32,
    hi: i32,
    default: i32,
    scale: f64,
    unit: S,
    hint: S,
) -> Field {
    Field {
        key,
        lo,
        hi,
        default,
        kind: Kind::Slider(scale, unit, hint),
        ..section(label)
    }
}
pub(super) fn toggle(label: S, key: S, default: bool) -> Field {
    Field {
        key,
        hi: 1,
        default: default as i32,
        kind: Kind::Toggle,
        ..section(label)
    }
}
pub(super) fn choice(label: S, key: S, default: i32, items: &'static [S]) -> Field {
    Field {
        key,
        hi: items.len() as i32 - 1,
        default,
        kind: Kind::Choice(items),
        ..section(label)
    }
}
pub(super) fn picker() -> Field {
    Field {
        kind: Kind::Picker,
        ..section("选择陀螺仪按键")
    }
}
impl Field {
    pub(super) fn ms_banner() -> Self {
        Self {
            kind: Kind::MsBanner,
            ..section("中转手柄状态")
        }
    }
    pub(super) fn ms_grip_toolbar() -> Self {
        Self {
            kind: Kind::MsGripToolbar,
            ..section("握姿与校准操作")
        }
    }
    pub(super) fn ms_curve_canvas() -> Self {
        Self {
            kind: Kind::MsCurveCanvas,
            ..section("响应曲线画布")
        }
    }
    pub(super) fn ms_stab_buttons() -> Self {
        Self {
            kind: Kind::MsStabButtons,
            ..section("防抖触发实体键")
        }
    }
    pub(super) fn when(mut self, key: S, values: &'static [i32]) -> Self {
        self.condition = Some((key, values));
        self
    }
    fn height(&self) -> i32 {
        match self.kind {
            Kind::Section => 46,
            Kind::Picker => 286,
            Kind::MsBanner => 78,
            Kind::MsGripToolbar => 54,
            Kind::MsCurveCanvas => 268,
            Kind::MsStabButtons => 122,
            Kind::Slider(_, _, hint) => {
                if hint.is_empty() {
                    80
                } else {
                    100
                }
            }
            _ => 54,
        }
    }
    pub(super) fn number(&self, n: i32) -> String {
        let Kind::Slider(scale, _, _) = self.kind else {
            return n.to_string();
        };
        format!("{:.4}", n as f64 / scale - self.bias())
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    }
    fn bias(&self) -> f64 {
        if self.key == "gyro_vertical_horizontal_ratio" {
            100.
        } else {
            0.
        }
    }
    pub(super) fn parse(&self, v: &str) -> Result<i32, String> {
        let Kind::Slider(scale, unit, _) = self.kind else {
            return Err("此项不支持数字输入".into());
        };
        let n = (v.parse::<f64>().map_err(|_| "请输入数字")? + self.bias()) * scale;
        if !n.is_finite() || n < self.lo as f64 - 1e-6 || n > self.hi as f64 + 1e-6 {
            return Err(format!(
                "请输入 {} 至 {} {unit}",
                self.number(self.lo),
                self.number(self.hi)
            ));
        }
        Ok(n.round() as i32)
    }
}
struct Page {
    title: S,
    ms_passthrough: Option<bool>,
    rows: Vec<(i32, Field, i32)>,
    height: i32,
}
fn page(p: &Profile, set: usize, g: &str) -> Option<Page> {
    page_with_ms(p, set, g, 0)
}
fn page_with_ms(p: &Profile, set: usize, g: &str, ms_pt: usize) -> Option<Page> {
    let (_, raw_mode) = p.describe_group(set, g)?;
    let mode = p.quick_mode(set,g).unwrap_or(raw_mode);
    let pad = g.contains("触控板");
    let analog = pad || g.contains("摇杆") || g=="gyro";
    let ms_active = g == "gyro"
        && crate::motion_ms::enabled()
        && matches!(
            mode.as_str(),
            "gyro_to_mouse"
                | "gyro_to_joystick"
                | "gyro_to_camera_angles"
                | "gyro_to_joystick_deflection"
        );
    let ms_cfg = ms_active.then(crate::motion_ms::config);
    let (title, fields) = if let Some(ref cfg) = ms_cfg {
        (
            match mode.as_str() {
                "gyro_to_mouse" => "MS 鼠标输出曲线 · 陀螺仪转鼠标",
                "gyro_to_joystick" => "MS 鼠标输出曲线 · 转摇杆视角",
                "gyro_to_joystick_deflection" => "MS 鼠标输出曲线 · 转摇杆偏移",
                _ => "MS 鼠标输出曲线 · 转相机角度",
            },
            ms_gyro_ui::fields(&mode, cfg, ms_pt),
        )
    } else {
        match mode.as_str() {
            "gyro_to_mouse" if g == "gyro" => ("陀螺仪转鼠标设置", gyro_fields::fields()),
            "mouse_region" => ("鼠标区域设置", region_fields::fields(g == "gyro")),
            "flickstick" => ("快速转向摇杆设置", flick_fields::fields()),
            "gyro_to_joystick" | "gyro_to_joystick_deflection" | "gyro_to_camera_angles" if g=="gyro" =>
                (match mode.as_str() {"gyro_to_joystick"=>"陀螺仪转摇杆视角设置","gyro_to_joystick_deflection"=>"陀螺仪转摇杆偏移设置",_=>"陀螺仪转相机角度设置"},gyro_extra::fields(&mode)),
            "joystick_mouse" | "joystick_move" | "absolute_mouse" | "mouse_joystick" if analog =>
                (match mode.as_str(){"joystick_mouse"=>"摇杆鼠标设置","joystick_move"=>"摇杆设置","absolute_mouse"=>"鼠标设置",_=>"触控板转摇杆设置"},stick_fields::fields(&mode,pad)),
            "dpad" | "scrollwheel" | "2dscroll" | "four_buttons" if analog => {
                let mut v=pad_fields::fields(&mode,pad);
                if g=="gyro" {v.splice(0..0,[section("陀螺仪按键"),picker()]);}
                (match mode.as_str(){"dpad"=>"十字键设置","scrollwheel"=>"滚轮设置","2dscroll"=>"方向性滑动设置",_=>"按键板设置"},v)
            }
            _ => return None,
        }
    };
    let mut rows = vec![];
    let mut height = 0;
    let mut values = std::collections::HashMap::new();
    let mut pending_section = None;
    for mut f in fields {
        if matches!(f.kind, Kind::Section) {
            pending_section = Some(f);
            continue;
        }
        if f.key=="output_joystick" && g!="gyro" {f.default=if mode=="joystick_mouse"{2}else{i32::from(!g.starts_with('左'))};}
        if f.key=="flickstick_command_binding_radius" && pad {f.default=64;}
        if matches!(f.key,"anti_deadzone"|"anti_deadzone_buffer") && values.get("deadzone_enable_type").is_some_and(|v| *v!=2){continue;}

        if matches!(
            f.key,
            "gyro_on_off_haptic_intensity" | "gyro_button_haptic_effect" | "gyro_to_joystick_deflection_use_gravity" | "gyro_to_joystick_deflection_use_gravity_roll"
        ) && !gyro::current(p, set).is_ok_and(|m| m != 0)
        {
            continue;
        }

        if let Some((key, on)) = f.condition {
            let current = values.get(key).copied().unwrap_or_else(|| {
                if let Some(ref cfg) = ms_cfg
                    && let Some(mv) = ms_gyro_ui::read_ms_value(cfg, ms_pt, key)
                {
                    return mv;
                }
                p.read_setting(set, 0, g, key)
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0)
            });
            if !on.contains(&current) {
                continue;
            }
        }
        let v = if f.key.is_empty() {
            0
        } else if let Some(ref cfg) = ms_cfg
            && let Some(mv) = ms_gyro_ui::read_ms_value(cfg, ms_pt, f.key)
        {
            mv
        } else {
            p.read_setting(set, 0, g, f.key)
                .and_then(|s| s.parse().ok())
                .unwrap_or(f.default)
        };
        if let Some(header) = pending_section.take() {
            let y = height;
            height += header.height();
            rows.push((y, header, 0));
        }
        values.insert(f.key, v);
        let y = height;
        height += f.height();
        rows.push((y, f, v));
    }
    Some(Page {
        title,
        ms_passthrough: ms_cfg.as_ref().map(|cfg| cfg.mouse_passthrough()),
        rows,
        height,
    })
}
pub(super) fn region_values(p:&Profile,set:usize,g:&str)->Option<[i32;5]> {
    let pg=page(p,set,g)?;
    let read=|key| pg.field(key).ok().map(|(f,n)|n.clamp(f.lo,f.hi));
    Some([read("position_x")?, read("position_y")?, read("scale")?,
        read("sensitivity_horiz_scale")?,read("sensitivity_vert_scale")?])
}
impl Page {
    fn max(&self, h: i32) -> i32 {
        (self.height + 100 - h).max(0)
    }
    fn field(&self, key: &str) -> Result<(&Field, i32), String> {
        self.rows
            .iter()
            .find(|(_, f, _)| !key.is_empty() && f.key == key)
            .map(|(_, f, v)| (f, *v))
            .ok_or_else(|| "设置项已变动，请重新选择".into())
    }
}
impl Desk {
    pub(super) fn motion_max(&self, p: &Profile, u: &Studio) -> Option<i32> {
        if !self.motion_advanced && !(self.group == "gyro" && crate::motion_ms::enabled()) {
            return None;
        }
        Some(page_with_ms(p, u.get_set_index() as usize, &self.group, self.ms_selected_pt)?.max(u.get_frame_h()))
    }
    pub(super) fn motion_draw(&self, f: &mut Frame, u: &Studio, p: &Profile) -> bool {
        let set = u.get_set_index() as usize;
        let Some(page) = page_with_ms(p, set, &self.group, self.ms_selected_pt) else {
            return false;
        };
        let scroll = self.menu_scroll.clamp(0, page.max(f.h));
        let left = (f.w / 5).clamp(215, 298);
        let x = left + 30;
        let w = f.w - x - 34;
        let group = if self.group == "gyro" {
            "陀螺仪"
        } else {
            &self.group
        };
        f.tile(0, 44, f.w, f.h - 44, 0x0c1015).action = "block".into();
        f.tile(0, 44, left, f.h - 44, 0x22262b);
        f.text(0, 68, left, 24, group, 13, DIM).align = 1;
        f.text(0, 95, left, 26, page.title, 16, WHITE).align = 1;
        let active = page
            .rows
            .iter()
            .filter(|(y, a, _)| matches!(a.kind, Kind::Section) && *y <= scroll + 3)
            .last()
            .map(|r| r.0);
        if let Some(direct) = page.ms_passthrough {
            f.tile(14, f.h - 131, left - 28, 1, EDGE);
            let (caption, ink) = if direct && crate::motion_ms::output_bias_active() {
                ("已校准 · 保持 1∶1 增益", GREEN)
            } else if direct {
                ("六轴 1∶1 直通", CYAN)
            } else {
                ("自定义 MS 曲线", WHITE)
            };
            f.text(14, f.h - 122, left - 28, 24, caption, 13, ink).align = 1;
            f.btn(14, f.h - 91, left - 28, 36, "恢复默认设置", "msbtn:reset_defaults", KEY);
        }
        if page.field("position_x").is_ok() {
            f.btn(14, f.h-122, left-28, 34,
                if self.guide.enabled { "关闭校正线" } else { "显示校正线" },
                "region-guide", if self.guide.enabled {BLUE} else {KEY});
            f.text(0,f.h-84,left,22,"红线交点为主屏幕中心",12,DIM).align=1;
            f.text(0,f.h-63,left,22,"绿点为区域中心 · 浅蓝为范围",12,DIM).align=1;
        }
        let mut nav = 144;
        let mut popup = None;
        let first = f.v.len();
        for (pos, a, value) in &page.rows {
            let y = 54 + pos - scroll;
            let h = a.height() - 6;
            if matches!(a.kind, Kind::Section) {
                let b = f.btn(
                    0,
                    nav,
                    left,
                    41,
                    format!("      {}", a.label),
                    format!("mnav:{pos}"),
                    if active == Some(*pos) {
                        0x42464c
                    } else {
                        0x22262b
                    },
                );
                b.align = 0;
                b.font = 15;
                b.bold = active == Some(*pos);
                nav += 42;
            }
            if y + h <= 44 || y >= f.h - 30 {
                continue;
            }
            let val = *value;
            if matches!(a.kind, Kind::Section) {
                f.text(x, y, w, h, a.label, 20, WHITE).bold = true;
                continue;
            }
            let bg=f.tile(x, y, w, h, 0x23262e);
            let k = a.key;
            if !k.is_empty() && matches!(a.kind,Kind::Choice(_) | Kind::Slider(..) | Kind::Toggle){
                bg.help_key=format!("field:{k}").into();
            }
            match a.kind {
                Kind::Picker => {
                    gyro::draw(f, p, set, gyro::source(u), x + 12, y + 6, w - 24);
                    gyro::draw_behavior(f, p, set, x + 12, y + 214, w - 24);
                    if gyro::current(p, set).is_ok_and(|v| v.count_ones() >= 2) {
                        let all = p
                            .read_setting(set, 0, "gyro", "gyro_ratchet_button_requireany_or_all")
                            .as_deref()
                            == Some("1");
                        f.text(
                            x + 16,
                            y + 245,
                            w - 100,
                            30,
                            "要求同时按下所有选中的按键",
                            13,
                            INK,
                        );
                        f.toggle(
                            x + w - 60,
                            y + 249,
                            all,
                            &format!(
                                "slide:gyro_ratchet_button_requireany_or_all:{}",
                                !all as i32
                            ),
                        );
                    }
                }
                Kind::Toggle => {
                    f.text(x + 14, y, w - 100, h, a.label, 15, INK);
                    f.toggle(
                        x + w - 60,
                        y + 14,
                        val != 0,
                        &format!("slide:{k}:{}", (val == 0) as i32),
                    );
                }
                Kind::Choice(items) => {
                    f.text(x + 14, y, w - 310, h, a.label, 15, INK);
                    let label = items.get(val as usize).copied().unwrap_or("保留原设置");
                    let b = f.btn(
                        x + w - 282,
                        y + 6,
                        270,
                        36,
                        format!("  {label}     ▼"),
                        format!("mlist:{k}"),
                        0x41454d,
                    );
                    b.align = 0;
                    b.font = 14;
                    if self.motion_choice == k {
                        b.edge = col(BLUE);
                        popup = Some((k, items, y, val));
                    }
                }
                Kind::Slider(_, unit, hint) => {
                    f.text(x + 14, y + 4, w - 210, 30, a.label, 15, INK);
                    f.btn(
                        x + w - 184,
                        y + 5,
                        170,
                        27,
                        format!("{}{}", a.number(val), unit),
                        format!("mvalue:{k}"),
                        0x23262e,
                    )
                    .ink = col(CYAN);
                    let t = f.tile(x + 10, y + 34, w - 20, 29, 0);
                    t.kind = 14;
                    t.action = format!("mslide:{k}").into();
                    t.seq = ((val.clamp(a.lo, a.hi) - a.lo) as f64 * 100000. / (a.hi - a.lo) as f64)
                        .round() as i32;
                    if !hint.is_empty() {
                        f.text(x + 14, y + 63, w - 24, 24, hint, 12, DIM);
                    }
                }
                Kind::MsBanner => {
                    ms_gyro_ui::draw_banner(f, x, y, w);
                }
                Kind::MsGripToolbar => {
                    ms_gyro_ui::draw_grip_toolbar(f, x, y, w);
                }
                Kind::MsCurveCanvas => {
                    let cfg = crate::motion_ms::config();
                    ms_gyro_ui::draw_curve_canvas(f, &cfg, self.ms_selected_pt, x, y, w);
                }
                Kind::MsStabButtons => {
                    let cfg = crate::motion_ms::config();
                    ms_gyro_ui::draw_stab_buttons(f, &cfg, x, y, w);
                }
                _ => {}
            }
        }
        for t in &mut f.v[first..] {
            if t.y < 44 {
                if t.action.is_empty() && t.label.is_empty() {
                    t.h = (t.h + t.y - 44).max(0);
                    t.y = 44;
                } else {
                    // The slider thumb and track have fixed-size child items
                    // in Slint. Height zero alone leaves them on the title bar.
                    t.h = 0;
                    t.kind = 0;
                    t.action = "".into();
                    t.label = "".into();
                }
            }
        }
        f.tile(0, 44, f.w, 1, EDGE);
        f.tile(0, f.h - 32, f.w, 32, BASE).action = "block".into();
        f.tile(0, f.h - 32, f.w, 1, EDGE);
        f.btn(12, f.h - 30, 154, 27, "‹ 返回简易布局", "dismiss", KEY);
        f.text(
            x,
            f.h - 32,
            (f.w - 512 - x).max(60),
            32,
            "拖动滑块调整，单击数值可精确输入",
            12,
            DIM,
        );
        let (label, action) = super::shell_view::sync_badge(u);
        let badge = f.btn(f.w - 491, f.h - 29, 116, 25, if document::copy_only(u) {"仅预览"} else {label}, action, ROW);
        badge.radius = 12;
        badge.font = 11;
        f.toggle(f.w - 365, f.h - 26, u.get_syncing(), "sync");
        f.text(f.w - 318, f.h - 32, 70, 32, "实时同步", 12, WHITE);
        if !document::copy_only(u) { f.btn(f.w - 248, f.h - 29, 108, 25, "仅保存到文件", "savechanges", KEY).font = 12; }
        f.btn(f.w - 132, f.h - 29, 120, 25, document::shortcut(u), "apply", BLUE).font = 12;
        if let Some((key, items, y, v)) = popup {
            f.tile(0, 44, f.w, f.h - 44, 0x44000000).action = "mlist:".into();
            let start = (y + 42).min(f.h - 40 - items.len() as i32 * 36).max(48);
            for (i, label) in items.iter().enumerate() {
                if label.is_empty(){continue;}
                let item = f.btn(
                    x + w - 282,
                    start + i as i32 * 36,
                    270,
                    36,
                    *label,
                    format!("mselect:{key}:{i}"),
                    if i as i32 == v { 0x165782 } else { KEY },
                );
                item.edge = col(0x303844);
                if key == "ms_curve" {
                    item.help_key = format!("field:ms_curve_{i}").into();
                }
            }
        }
        if let Some(target) = &self.ms_reset {
            ms_gyro_ui::draw_reset_modal(f, target);
        }
        true
    }
    pub(super) fn motion_action(
        &mut self,
        u: &Studio,
        state: &State,
        set: usize,
        k: &str,
        v: &str,
    ) -> Result<(), String> {
        let pg = page_with_ms(&state.borrow().profile, set, &self.group, self.ms_selected_pt)
            .ok_or("当前行为已改变")?;
        if k == "mnav" {
            self.menu_scroll = v
                .parse::<i32>()
                .unwrap_or(0)
                .clamp(0, pg.max(u.get_frame_h()));
            return Ok(());
        }
        if k == "mlist" {
            if !v.is_empty() && self.motion_choice == v {
                self.motion_choice.clear();
            } else {
                self.motion_choice = v.into();
            }
            return Ok(());
        }
        if k == "mvalue" {
            let (f, n) = pg.field(v)?;
            self.prompt(
                u,
                &format!("mnumber:{v}"),
                &format!("{}（{} 至 {}）", f.label, f.number(f.lo), f.number(f.hi)),
                &f.number(n),
            );
            return Ok(());
        }
        let (key, arg) = v.split_once(':').ok_or("参数不完整")?;
        let (f, _) = pg.field(key)?;
        let n = match k {
            "mnumber" => f.parse(arg)?,
            "mslide" => {
                let fraction = arg
                    .parse::<i32>()
                    .map_err(|_| "滑块位置无效")?
                    .clamp(0, 100000);
                f.lo + ((f.hi - f.lo) as i64 * fraction as i64 + 50000).div_euclid(100000) as i32
            }
            _ => arg.parse().map_err(|_| "选项无效")?,
        };
        if !(f.lo..=f.hi).contains(&n) || matches!(f.kind,Kind::Choice(items) if items[n as usize].is_empty()) {
            return Err("超出可用范围".into());
        }
        self.motion_choice.clear();
        if key.starts_with("ms_") {
            if key == "ms_curve" {
                self.ms_selected_pt = 0;
            }
            ms_gyro_ui::write_ms_value(key, n, self.ms_selected_pt)?;
            u.set_status("已实时更新中转手柄 MS 陀螺仪参数".into());
            return Ok(());
        }
        apply_change(u, state, set, |p| {
            p.write_setting(set, 0, &self.group, key, &n.to_string())
        })
    }

    pub(super) fn ms_reset_action(&mut self, u: &Studio, profile: &Profile, op: &str) -> Result<(), String> {
        if self.ms_calib_open || !self.edit.is_empty() || (self.group != "gyro" && !self.inline.ms())
            || !matches!(u.get_gyro(), 1 | 2 | 3 | 5)
            || page_with_ms(profile, u.get_set_index() as usize, "gyro", self.ms_selected_pt)
                .is_none_or(|page| page.ms_passthrough.is_none())
        {
            self.ms_reset = None;
            return Err("当前行为已改变".into());
        }
        if op == "reset_defaults" {
            self.ms_reset = Some(crate::motion_ms::reset_target());
            return Ok(());
        }
        let target = self.ms_reset.take().ok_or("布局或曲线已变动，请重新确认")?;
        crate::motion_ms::restore_defaults(&target)?;
        self.ms_selected_pt = 0;
        self.motion_choice.clear();
        // Show the two 1x MS controls right away. The Steam mouse/stick
        // conversion section above them intentionally keeps its own values.
        self.menu_scroll = page_with_ms(profile, u.get_set_index() as usize, "gyro", 0)
            .and_then(|page| {
                let heading = page.rows.iter().take_while(|(_, field, _)| field.key != "ms_sens")
                    .filter(|(_, field, _)| matches!(field.kind, Kind::Section)).last()?;
                Some(heading.0.min(page.max(u.get_frame_h())))
            })
            .unwrap_or(0);
        notify(u, 1, "已恢复默认曲线，保留 Steam 原生设置");
        Ok(())
    }

    pub(super) fn ms_extra_action(&mut self, u: &Studio, k: &str, v: &str) -> Result<(), String> {
        if k == "mscurve" {
            let mut parts = v.split(':');
            let op = parts.next().unwrap_or("");
            let nx = parts.next().and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
            let ny = parts.next().and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
            ms_gyro_ui::handle_canvas_pointer(&mut self.ms_selected_pt, op, nx, ny)?;
            return Ok(());
        }
        if let Some(bit_str) = v.strip_prefix("stab:") {
            let bit = bit_str.parse::<u16>().map_err(|_| "无效的按键标记")?;
            crate::motion_ms::update_config(|c| {
                c.stability_buttons ^= bit & 0x03FF;
                Ok(())
            })?;
            return Ok(());
        }
        match v {
            "reset_hold" => {
                crate::motion_ms::reset_hold_angles()?;
                notify(u, 1, "已将习惯握持角全部重置为 0°");
            }
            "open_calib" => {
                self.ms_calib_open = true;
                crate::motion_ms::open_manual_calibration();
            }
            "start_calib" => {
                crate::motion_ms::start_manual_calibration(3.0);
            }
            "clear_calib" => {
                crate::motion_ms::clear_zero_bias();
                notify(u, 0, "已清除手动静止零偏");
            }
            "close_calib" => {
                crate::motion_ms::cancel_manual_calibration();
                self.ms_calib_open = false;
            }
            "pt_prev" => {
                self.ms_selected_pt = self.ms_selected_pt.saturating_sub(1);
            }
            "pt_next" => {
                let cfg = crate::motion_ms::config();
                let len = if cfg.accel.curve == crate::motion_ms::curves::CurveKind::Bezier {
                    cfg.accel.bezier_points.len()
                } else {
                    cfg.accel.custom_points.len()
                };
                if len > 0 {
                    self.ms_selected_pt = (self.ms_selected_pt + 1).min(len - 1);
                }
            }
            "pt_add" => {
                ms_gyro_ui::insert_anchor_at(&mut self.ms_selected_pt, None)?;
                u.set_status("已在曲线中插入新锚点".into());
            }
            "pt_del" => {
                ms_gyro_ui::delete_selected_anchor(&mut self.ms_selected_pt)?;
                u.set_status("已删除选中的曲线中间锚点".into());
            }
            "pt_reset" => {
                crate::motion_ms::update_config(|c| {
                    if c.accel.curve == crate::motion_ms::curves::CurveKind::Bezier {
                        c.accel.bezier_points =
                            crate::motion_ms::curves::default_bezier_points();
                    } else {
                        c.accel.custom_points =
                            crate::motion_ms::curves::default_custom_points();
                    }
                    Ok(())
                })?;
                self.ms_selected_pt = 0;
                u.set_status("已恢复默认响应曲线控制点".into());
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn display_and_parse_steam_gyro_units() {
        let fields=gyro_fields::fields();
        for (key,raw,label) in [
            ("gyro_vertical_horizontal_ratio",400,"0"),
            ("gyro_vertical_horizontal_ratio",600,"50"),
            ("gyro_vertical_horizontal_ratio",0,"-100"),
            ("gyro_speed_deadzone",36,"0.36"),
            ("gyro_precision_speed",75,"0.75"),
            ("gyro_natural_sensitivity",250,"2.5"),
            ("rotation_2",-30,"-30"),
        ] {
            let f=fields.iter().find(|f|f.key==key).unwrap();
            assert_eq!(f.number(raw),label);
            assert_eq!(f.parse(label).unwrap(),raw);
            assert!(f.parse("NaN").is_err());
            assert!(f.parse("99999999").is_err());
        }
    }
    #[test]
    fn gyro_and_region_settings_do_not_overwrite_each_other(){
        let p=Profile::parse(include_str!("../../examples/demo.vdf").into()).unwrap();
        let p=p.select_gyro(0,1).unwrap().write_setting(0,0,"gyro","gyro_natural_sensitivity","372").unwrap();
        let p=p.select_gyro(0,4).unwrap().write_setting(0,0,"gyro","position_x","73").unwrap();
        assert_eq!(p.gyro(0),4);
        let pg=page(&p,0,"gyro").unwrap();
        for key in ["sensitivity_horiz_scale","sensitivity_vert_scale"] {
            let (field,_) = pg.field(key).unwrap();
            assert_eq!(field.parse("200").unwrap(),200);
            assert!(field.parse("201").is_err());
        }
        let original=p.text.clone();
        assert_eq!(region_values(&p,0,"gyro"),Some([73,50,80,100,100]));
        assert_eq!(p.text,original);
        assert_eq!(pg.field("position_x").unwrap().1,73);
        assert!(pg.field("gyro_natural_sensitivity").is_err());
        let p=p.select_gyro(0,1).unwrap();
        assert_eq!(page(&p,0,"gyro").unwrap().field("gyro_natural_sensitivity").unwrap().1,372);
    }
    #[test]
    fn live_sync_stays_unblocked_in_group_and_props_settings() {
        for open in ["", "group", "props", "option", "groupmode", "vibration", "layoutedit", "overview", "picker"] {
            assert!(
                !super::popup_blocks_live_sync(open, ""),
                "{open} should not block live VDF sync"
            );
            assert!(
                super::popup_blocks_live_sync(open, "mnumber:sensitivity"),
                "active text prompt must pause background file timer"
            );
        }
        for blocking in ["newlayout", "confirmremove", "files", "filemenu", "psmodels", "nsmodels", "mode"] {
            assert!(
                super::popup_blocks_live_sync(blocking, ""),
                "{blocking} must block live VDF sync while dialog is open"
            );
        }
        let ui_src = include_str!("../ui.rs");
        assert!(ui_src.contains("t.action!=\"mlist:\""));
        assert!(ui_src.contains("t.kind!=14 && t.kind!=15"));
        assert!(ui_src.contains("(t.action!=\"dismiss\" || (t.w<190 && t.h<=60))"));
    }
}

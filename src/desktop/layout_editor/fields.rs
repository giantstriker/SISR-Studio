use super::*;
use std::collections::HashSet;

pub(super) fn number(f: &Field, value: &str) -> Result<String> {
    let value = value.trim();
    let n = f.parse(value)?;
    Ok(n.to_string())
}

// Fallback is presentation only. Keep absent, malformed and explicit
// settings distinct for reset, undo, serialization and duplicate keys.
pub(super) fn slider_value(f:&Field, raw:Option<&str>)->Option<i32>{
    let n=match raw {Some(s)=>s.parse().ok()?,None=>f.default};
    (f.lo..=f.hi).contains(&n).then_some(n)
}

pub(super) fn shown(f:&Field, raw:Option<&str>)->String {
    if let Some(s)=raw {return display(f,s);}
    if matches!(f.kind,Kind::Slider(..)) && let Some(n)=slider_value(f,None) {
        return format!("{} {}",tr("默认"),display(f,&n.to_string()).trim());
    }
    tr("未设置")
}

#[cfg(test)]
#[test]
fn absent_slider_uses_default_without_masking_legacy_values(){
    for (key,lo,hi,default,scale) in [("flickstick_rotation_sensitivity",1,32000,6545,1.),("gyro_natural_sensitivity",10,3000,250,100.)]{
        let f=crate::desktop::motion::slider("",key,lo,hi,default,scale,"","");
        assert_eq!(slider_value(&f,None),Some(default));
        assert_eq!(slider_value(&f,Some("42")),Some(42));
        assert_eq!(slider_value(&f,Some("old")),None);
        assert_eq!(slider_value(&f,Some("99999")),None);
    }
}

pub(super) fn display(f: &Field, raw: &str) -> String {
    let Ok(n) = raw.parse::<i32>() else {
        return raw.into();
    };
    match f.kind {
        Kind::Slider(_, unit, _) if (f.lo..=f.hi).contains(&n) => {
            format!("{} {}", f.number(n), tr(unit))
        }
        Kind::Toggle if matches!(n, 0 | 1) => tr(if n == 0 { "关" } else { "开启" }),
        Kind::Choice(items) => items
            .get(n as usize)
            .filter(|s| !s.is_empty())
            .map_or_else(|| format!("{} {raw}", tr("旧值")), |item| choice_text(item)),
        _ => raw.to_owned(),
    }
}

fn choice_text(s: &str) -> String {
    tr(if s == "关闭" { "关" } else { s })
}

fn unset(n: &Node) -> Button {
    Button::new(tr("还原未设"), Op::Modify(Edit::Delete(n.clone()))).remove()
}

impl Context<'_> {
    // Shared resolution keeps aliases, repeated keys and conditional
    // ranges identical between the compact panel and the layout editor.
    pub(super) fn each_field(
        &self,
        section: &Node,
        fields: &[Field],
        mut visit: impl FnMut(&Node, &Field),
    ) -> HashSet<&'static str> {
        let mut seen = HashSet::new();
        let props = self.get(section);
        let enabled = |f: &Field| {
            f.condition.is_none_or(|(key, values)| {
                let current = props.and_then(|s| s.text(key).parse::<i32>().ok());
                current.is_some_and(|v| values.contains(&v))
            })
        };
        for f in fields {
            if f.key.is_empty() {
                visit(section, f);
                continue;
            }
            if seen.contains(f.key) {
                continue;
            }
            if !enabled(f)
                && fields
                    .iter()
                    .any(|other| other.key == f.key && enabled(other))
            {
                continue;
            }
            seen.insert(f.key);
            // Preserve the spelling of a legacy field. A new canonical key
            // next to it can lead different clients to read different values.
            let alias = advanced::alias(f.key);
            let spelling = if alias != f.key
                && props.is_some_and(|s| s.get(f.key).is_none() && s.get(alias).is_some())
            {
                seen.insert(alias);
                alias
            } else {
                f.key
            };
            let n = props.map_or(0, |s| s.all(spelling).count());
            for k in 0..n.max(1) {
                let path = section.at(spelling, k);
                visit(&path, f);
            }
        }
        seen
    }

    fn field(&self, l: &mut List, n: &Node, f: &Field, mode: &str) {
        let raw = self.value(n);
        let current = if f.key == "touchmenu_button_fire_type" && raw.is_none()
            && mode == "radial_menu" && let Some(g) = self.get(&n.parent().parent()) {
            format!("{} · {}", tr("自动"), shown(f, Some(menus::fire_default(self.root,g))))
        } else { shown(f,raw) };
        let mut label = tr(f.label);
        if n.pos() != 0 {
            label.push_str(&format!("  #{}", n.pos() + 1));
        }
        if crate::motion_ms::owns_layout_key(mode, f.key) {
            l.row(label, tr("MS 曲线已接管，关闭 MS 后可编辑此项。"), vec![]);
            return;
        }
        let mut buttons = vec![];
        let mut note = String::new();
        match f.kind {
            Kind::Toggle => {
                for (value, text) in [("0", "关"), ("1", "开启")] {
                    let b = Button::new(tr(text), Op::Modify(Edit::Put(n.clone(), value.into())));
                    buttons.push(if raw == Some(value) { b.highlight() } else { b });
                }
                note = current;
            }
            Kind::Choice(_) => {
                buttons.push(Button::new(
                    format!("{current}  ›"),
                    Op::To(Page::Choice(n.clone(), *f)),
                ));
            }
            Kind::Slider(_, unit, hint) => {
                let value = slider_value(f,raw)
                    .map(|n| f.number(n))
                    .unwrap_or_default();
                let range = format!("{} – {} {}", f.number(f.lo), f.number(f.hi), tr(unit));
                note = if hint.is_empty() {
                    range.clone()
                } else {
                    format!("{range}   ·   {}", tr(hint))
                };
                buttons.push(Button::new(
                    current,
                    Op::Prompt(
                        Ask::Field(n.clone(), *f),
                        format!("{}  ·  {range}", tr(f.label)),
                        value,
                    ),
                ));
            }
            _ => return,
        }
        if raw.is_some() {
            buttons.push(unset(n));
        }
        if let Some((key, values)) = f.condition {
            let source = n.parent().child(key);
            let v = self.value(&source).and_then(|s| s.parse::<i32>().ok());
            if !v.is_some_and(|n| values.contains(&n)) {
                let text = match key {
                    "hold_repeats" => "开启按住连发后生效",
                    "deadzone_enable_type" => "选择自定义死区后生效",
                    "deadzone_adv_settings" => "开启反死区细调后生效",
                    "curve_exponent" if f.key == "custom_curve_exponent" => "选用自定义曲线后生效",
                    "pressurejoystick_enable_pressure" => "启用压力输入后生效",
                    "trackball" => "开启轨迹球后生效",
                    "gyro_to_2d_conversion_style" => "取决于当前空间模式",
                    _ => "取决于当前行为设置",
                };
                note = if note.is_empty() {
                    tr(text)
                } else {
                    format!("{}   ·   {note}", tr(text))
                };
            }
        }
        l.row(label, note, buttons);
    }

    pub(super) fn settings(&self, l: &mut List, base: &Node) -> Result<()> {
        let section = base.child("settings");
        let g = base.zone.find(self.root, self.pre)?;
        let source = if let Zone::Source(s, _) = &base.zone {
            s.as_str()
        } else {
            ""
        };
        let press = !base.key().is_empty();
        let mut mode = if press {
            ""
        } else {
            g.map_or("", |e| e.text("mode"))
        };
        if mode.is_empty() && !press {
            mode = match source {
                "left_trigger" | "right_trigger" => "trigger",
                "button_diamond" => "four_buttons",
                "dpad" => "dpad",
                "switch" => "switches",
                _ => "",
            }
        }
        let (title, fields) = match &base.zone {
            Zone::Layout => (tr("布局设置"), vec![]),
            Zone::Preset => (tr("操作集设置"), vec![]),
            _ if press => (
                format!(
                    "{}  ·  {}",
                    bindings::caption(&base.parent().parent(), self.u),
                    tr("触发设置")
                ),
                catalog::activator(base.key()),
            ),
            _ => (
                format!(
                    "{}  ·  {}",
                    if source.is_empty() {
                        tr("菜单参数")
                    } else {
                        name_of(source)
                    },
                    mode_name(source, mode)
                ),
                catalog::group(source, mode),
            ),
        };
        if !press && matches!(&base.zone, Zone::Source(s, true) if s.ends_with("gyro")) {
            l.header(title, tr("只编辑按住切换键时使用的行为。"));
        } else {
            l.header(title, tr("未设表示文件中没有此项。还原未设只移除这一项。"));
        }
        if !press && (source.ends_with("gyro") || mode == "touch_menu")
            || press && base.key().eq_ignore_ascii_case("chord")
        {
            l.tabs
                .push(Button::to("选择激活键", Page::Mask(section.clone())).highlight());
        }
        if press && base.key().eq_ignore_ascii_case("chord") {
            let key = section.child("chord_button");
            let mut buttons = vec![Button::to("选择", Page::Modifier(key.clone()))];
            if self.value(&key).is_some() {
                buttons.push(unset(&key));
            }
            let mask = self.value(&section.child(advanced::GYRO_MASK));
            let legacy = self.value(&key);
            let bits = mask
                .and_then(|s| s.parse::<i64>().ok())
                .or_else(|| legacy.and_then(modifier_mask));
            let note = if let Some(j) = CHORD
                .iter()
                .position(|(k, _)| modifier_mask(k) == bits && bits.is_some())
            {
                modifier_label(input_mode(self.u), j).into()
            } else if mask.is_some() {
                tr("已设激活键，选择单键后会替换")
            } else {
                legacy.map_or_else(|| tr("未设置"), str::to_owned)
            };
            l.row(tr("组合键修饰键"), note, buttons);
        }
        if !press && source.ends_with("gyro") && native_gyro::supports(mode) && native_gyro::direct() {
            let controls = native_gyro::LABELS.iter().enumerate().map(|(i, label)| {
                Button::new(tr(label), Op::Modify(Edit::NativeGyro(base.zone.clone(), i)))
            }).collect();
            l.row(tr("Steam 直连 · 防抖与加速"), tr("仅调整当前组，可撤销"), controls);
        }
        let props = self.get(&section);
        let seen = self.each_field(&section, &fields, |path, f| {
            if self.get(path).is_some_and(|e| e.value.is_none()) {
                l.row(tr(f.label), tr("格式未知，保留原值"), vec![]);
            } else {
                self.field(l, path, f, mode);
            }
        });
        if let Some(props) = props {
            for (path, e) in row_paths(&section, props) {
                let key = e.name.to_ascii_lowercase();
                if seen.contains(key.as_str())
                    || catalog::preserve_only(&key)
                    || matches!(
                        key.as_str(),
                        "layer"
                            | "referenced_mode"
                            | "action_set_trigger_cursor_hide"
                            | "action_set_trigger_cursor_show"
                            | "virtual_menu_name"
                            | "touch_menu_button_count"
                            | "virtualmenu_center_bound"
                    )
                {
                    continue;
                }
                if key == "chord_button" && press || key == advanced::GYRO_MASK {
                    continue;
                }
                let raw = e.value.as_deref().unwrap_or("");
                if let Some(label) = catalog::existing(&key)
                    && raw.parse::<i64>().is_ok()
                    && !crate::motion_ms::owns_layout_key(mode, &key)
                {
                    let hint = format!("{}   ·   {}", tr("原始整数"), key);
                    l.row(
                        tr(label),
                        hint,
                        vec![
                            Button::new(
                                raw,
                                Op::Prompt(Ask::Value(path.clone()), tr(label), raw.into()),
                            ),
                            unset(&path),
                        ],
                    );
                } else {
                    l.row(
                        &e.name,
                        format!("{}  ·  {raw}", tr("格式未知，保留原值")),
                        vec![],
                    );
                }
            }
        }
        Ok(())
    }

    pub(super) fn choices(&self, l: &mut List, n: &Node, f: &Field) {
        l.header(tr(f.label), tr("选择一个值，或还原为未设。"));
        let current = self.value(n);
        if let Kind::Choice(items) = f.kind {
            for (index, label) in items.iter().enumerate() {
                if label.is_empty() {
                    continue;
                }
                let value = index.to_string();
                let selected = current == Some(&value);
                let b = Button::new(
                    tr(if selected { "已选" } else { "选择" }),
                    Op::Modify(Edit::Put(n.clone(), value.clone())),
                );
                l.row(
                    choice_text(label),
                    value,
                    vec![if selected { b.highlight() } else { b }],
                );
            }
        }
        if current.is_some() {
            l.tabs.push(unset(n));
        }
    }
    pub(super) fn mask(&self, l: &mut List, section: &Node) -> Result<()> {
        let key = section.child(advanced::GYRO_MASK);
        let current = if let Some(v) = self.value(&key) {
            v.parse::<i64>().map_err(|_| "激活键数据无效")?
        } else if section.parent().key().eq_ignore_ascii_case("chord") {
            match self.value(&section.child("chord_button")) {
                Some(key) => modifier_mask(key).ok_or("无法识别旧修饰键，请先选择单个修饰键")?,
                None => 0,
            }
        } else {
            gyro::legacy(self.value(&section.child("gyro_button")).unwrap_or("0"))?
        };
        let mut buttons = gyro::choices(self.p, gyro::source(self.u));
        if section.parent().key().eq_ignore_ascii_case("chord") && current & (1i64 << 13) != 0 {
            buttons.push((13, modifier_label(input_mode(self.u), 16).into()));
        }
        let bits = buttons.iter().fold(0, |m, (i, _)| m | (1i64 << i));
        let put = |v: i64| Op::Modify(Edit::Put(key.clone(), v.to_string()));
        l.header(tr("选择激活键"), tr("只改变所选按键，保留其他设备的按键。"));
        l.tabs.push(Button::new(tr("全选"), put(current | bits)));
        l.tabs.push(Button::new(tr("清空"), put(current & !bits)));
        if self.value(&key).is_some() {
            l.tabs.push(unset(&key));
        }
        let require = section.child("gyro_ratchet_button_requireany_or_all");
        let field = motion::choice(
            "多键激活条件",
            "gyro_ratchet_button_requireany_or_all",
            0,
            &["任意一个", "全部按下"],
        );
        self.field(l, &require, &field, "");
        for (bit, label) in buttons {
            let value = 1_i64 << bit;
            let active = current & value != 0;
            let b = Button::new(
                tr(if active { "已选" } else { "选择" }),
                put(current ^ value),
            );
            l.row(tr(&label), "", vec![if active { b.highlight() } else { b }]);
        }
        Ok(())
    }
    pub(super) fn modifier(&self, l: &mut List, n: &Node) {
        l.header(tr("组合键修饰键"), tr("选择按住时触发此指令的按键。"));
        let selected = self
            .value(&n.parent().child(advanced::GYRO_MASK))
            .and_then(|raw| raw.parse::<i64>().ok())
            .or_else(|| self.value(n).and_then(modifier_mask));
        for (key, index) in CHORD {
            let b = Button::new(tr("选择"), Op::Modify(Edit::Put(n.clone(), key.into())));
            l.row(
                glyph(input_mode(self.u), index),
                key,
                vec![if selected.is_some() && selected == modifier_mask(key) {
                    b.highlight()
                } else {
                    b
                }],
            );
        }
    }
}

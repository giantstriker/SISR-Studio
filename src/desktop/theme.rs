//! Only UI state. Changing appearance never touches input or layout data.
use super::*;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
#[repr(i32)]
pub(super) enum Theme {
    #[default]
    Steam,
    Mist,
    Eclipse,
}

impl Theme {
    const ALL: [Self; 3] = [Self::Steam, Self::Mist, Self::Eclipse];

    fn key(self) -> &'static str {
        match self {
            Self::Steam => "steam",
            Self::Mist => "mist",
            Self::Eclipse => "eclipse",
        }
    }
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Steam => "Steam",
            Self::Mist => "雾晶",
            Self::Eclipse => "曜影",
        }
    }
    fn description(self) -> &'static str {
        match self {
            Self::Steam => "经典深蓝 · 清晰紧凑",
            Self::Mist => "柔光渐变 · 玻璃面板",
            Self::Eclipse => "石墨深灰 · 琥珀高亮",
        }
    }
    fn find(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|style| style.key() == key)
    }
    pub(super) fn current(u: &Studio) -> Self {
        Self::ALL
            .get(u.get_theme_index() as usize)
            .copied()
            .unwrap_or_default()
    }

    // Preserve data colours in charts, button legends and error states.
    // Blend surfaces over the cached background, never over a game capture.
    fn tint(self, value: u32) -> u32 {
        let (mist, eclipse) = match value {
            BASE => (0xdd1a314c, 0x1d1e22),
            SIDE => (0xb9233956, 0x1a1b1e),
            BG => (0x1a3149, 0x111214),
            ROW => (0xcf354c6b, 0x292a2e),
            SURF => (0xcc2a405f, 0x232428),
            EDGE => (0x837aa8c9, 0x393a40),
            0x343c48 | 0x2b3c4b => (0x5b7e9e, 0x424349),
            0x243548 | 0x2a4056 | 0x185980 | 0x12608b => (0x275275, 0x724525),
            0x131c27 | 0x18212d | 0x192531 => (0xd419304c, 0x1a1b1f),
            0x212b36 | 0x272d36 | 0x2b313c | 0x324052 => (0xd634506b, 0x34353b),
            0x10304a => (0x194061, 0x482d1a),
            0x92d8ff | 0x97daff | 0x63daff => (0xabefff, 0xffc689),
            0x8296a9 | 0x7e97ab => (0xabccdc, 0xa3958a),
            0x323a47 | 0x294157 | 0x293f55 => (0xa63d729b, 0x443429),
            KEY => (0xde456487, 0x3b3d42),
            BLUE => (0x139ed1, 0xff8e30),
            CYAN | 0x76ceff | 0x7cb7ff => (0x98eaff, 0xffb463),
            0x165581 | 0x185679 | 0x215476 | 0x23475e | 0x315172 | 0x315171 => (0x32678e, 0x6a4123),
            0x65798d => (0x96b8d2, 0x948577),
            0x10141a | 0x141d26 | 0x111a23 | 0x121b25 | 0x151f2b => (0xca142a42, 0x151619),
            0x11171f | 0x1d222b => (0x1b334f, 0x191a1d),
            INK => (0xf1f8ff, 0xeeeeee),
            DIM => (0xc1d6e7, 0xb2b2ba),
            MUTED => (0x96adbf, 0x85858f),
            INPUT => (0xd112263f, 0x101114),
            0x42576c | 0x444b57 => (0x65819c, 0x515156),
            _ => return value,
        };
        match self {
            Self::Steam => value,
            Self::Mist => mist,
            Self::Eclipse => eclipse,
        }
    }

    fn recolor(self, color: Color) -> Color {
        if color.alpha() != 255 {
            // Only the pad's overlays are semantic accents. Keep the original
            // alpha of the silhouette and leave traces and photos untouched.
            let value = (color.alpha() as u32) << 24
                | (color.red() as u32) << 16
                | (color.green() as u32) << 8
                | color.blue() as u32;
            return match (self, value) {
                (Self::Eclipse, 0x9931a8ff) => col(0x99ff942e),
                (Self::Eclipse, 0x402688bd) => col(0x40ff9b4c),
                (Self::Eclipse, 0x330d1723) => col(0x3319191e),
                (Self::Eclipse, 0x524e718a) => col(0x5291857b),
                (Self::Mist, 0x9931a8ff) => col(0x9919c6ea),
                (Self::Mist, 0x402688bd) => col(0x404fd7ed),
                _ => color,
            };
        }
        col(self
            .tint((color.red() as u32) << 16 | (color.green() as u32) << 8 | color.blue() as u32))
    }

    pub(super) fn finish(self, tiles: &mut [Tile]) {
        if self == Self::Steam {
            return;
        }
        let mut overlay = false;
        for t in tiles {
            if t.kind == 20 {
                continue;
            } // Literal theme swatches
            if t.kind == 19 || (t.action == "dismiss" && t.w > 320 && t.h > 180) {
                overlay = true;
            }
            let button = t.bg == col(KEY) && !t.action.is_empty();
            let primary = t.bg == col(BLUE) || t.kind == 5;
            let opaque = t.bg.alpha() == 255;
            t.bg = self.recolor(t.bg);
            // Frosted menus still need an opaque surface behind their text.
            if self == Self::Mist && overlay && opaque && t.bg.alpha() < 255 {
                t.bg = Color::from_rgb_u8(t.bg.red(), t.bg.green(), t.bg.blue());
            }
            t.ink = self.recolor(t.ink);
            t.edge = self.recolor(t.edge);
            // The radius field also encodes path direction for diagram lines.
            if (t.kind == 0 || t.kind == 5)
                && (2..=4).contains(&t.radius)
                && t.w >= 28
                && t.h >= 20
                && t.pad < 0
            {
                t.radius = if self == Self::Mist { 8 } else { 2 };
                if self == Self::Mist && button && t.edge == Color::default() {
                    t.edge = col(0x647dbae2);
                }
            }
            if self == Self::Eclipse && primary && !t.label.is_empty() {
                t.ink = col(0x191510);
            }
        }
    }

    pub(super) fn picker(u: &Studio, f: &mut Frame) {
        let (x, y) = f.dialog(750, 306, "界面主题");
        f.text(
            x + 22,
            y + 44,
            706,
            24,
            "选择后立即生效，主窗口和游戏浮窗共用。",
            13,
            DIM,
        );
        let active = Self::current(u);
        for (i, style) in Self::ALL.into_iter().enumerate() {
            let l = x + 22 + i as i32 * 240;
            let top = y + 82;
            let card = f.boxy(l, top, 226, 169, ROW);
            if active == style {
                card.edge = col(CYAN);
            }
            let mut swatch = |a, b, w, h, rgb| {
                let t = f.tile(l + a, top + b, w, h, style.tint(rgb) | 0xff000000);
                t.kind = 20;
                t.radius = if style == Self::Mist { 6 } else { 2 };
            };
            swatch(10, 10, 206, 92, BG);
            swatch(10, 10, 206, 18, BASE);
            swatch(17, 16, 47, 5, DIM);
            swatch(175, 14, 32, 10, BLUE);
            swatch(10, 29, 52, 73, SIDE);
            swatch(14, 38, 43, 10, KEY);
            swatch(14, 38, 3, 10, BLUE);
            swatch(19, 56, 30, 4, DIM);
            swatch(19, 68, 20, 4, DIM);
            swatch(75, 41, 128, 48, ROW);
            swatch(85, 51, 52, 5, INK);
            swatch(85, 65, 75, 4, DIM);
            swatch(171, 58, 21, 12, BLUE);
            f.text(l + 14, top + 108, 132, 27, style.label(), 16, WHITE)
                .bold = true;
            f.text(l + 14, top + 135, 200, 24, style.description(), 12, DIM);
            if active == style {
                f.text(l + 134, top + 108, 78, 27, "当前主题", 12, CYAN)
                    .align = 2;
            }
            let hit = f.tile(l, top, 226, 169, 0);
            hit.kind = 20;
            hit.radius = 6;
            hit.action = format!("theme:{}", style.key()).into();
        }
        f.btn(x + 617, y + 262, 111, 31, "关闭", "dismiss", KEY);
    }
}

pub(crate) fn init(u: &Studio, prefs: &serde_json::Value, smoke: bool) {
    let qa = smoke.then(|| std::env::var("SISR_QA_THEME").ok()).flatten();
    let key = qa
        .as_deref()
        .or_else(|| prefs["UiTheme"].as_str())
        .unwrap_or_default();
    u.set_theme_index(Theme::find(key).unwrap_or_default() as i32);
}

pub(super) fn select(u: &Studio, key: &str) -> Result<(), String> {
    let style = Theme::find(key).ok_or("未知主题")?;
    if Theme::current(u) != style {
        update_setting(&root().join("Data"), "UiTheme", style.key().into())?;
        u.set_theme_index(style as i32);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_keys_fallback_and_semantic_colors() {
        for theme in Theme::ALL {
            assert_eq!(Theme::find(theme.key()), Some(theme));
            assert_eq!(theme.recolor(col(GREEN)), col(GREEN));
            assert_eq!(theme.recolor(col(0xaa080b11)), col(0xaa080b11));
            assert_eq!(theme.recolor(col(0)), Color::default());
        }
        assert_eq!(Theme::find("invalid").unwrap_or_default(), Theme::Steam);
        assert_eq!(Theme::Steam.recolor(col(0x9931a8ff)), col(0x9931a8ff));
        assert_eq!(Theme::Eclipse.recolor(col(0x9931a8ff)), col(0x99ff942e));
        assert_eq!(Theme::Mist.recolor(col(0x402688bd)), col(0x404fd7ed));
    }
    #[test]
    fn styling_preserves_actions_bounds_and_line_direction() {
        let mut frame = Frame::default();
        frame.btn(5, 20, 100, 32, "应用", "apply", BLUE);
        frame.line(95, 75, 12, 13, true);
        for theme in Theme::ALL {
            let mut styled = frame.v.clone();
            theme.finish(&mut styled);
            for (tile, old) in styled.iter().zip(&frame.v) {
                assert_eq!(
                    (tile.x, tile.y, tile.w, tile.h),
                    (old.x, old.y, old.w, old.h)
                );
                assert_eq!(tile.action, old.action);
                if tile.kind == 4 {
                    assert_eq!(tile.radius, old.radius);
                }
            }
        }
    }
}

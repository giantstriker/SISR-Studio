//! Create a named layout from an embedded VDF. The source profiles keep
//! their original bindings and localized strings, with the creator ID removed.
use super::*;

struct Template {
    name: &'static str,
    summary: &'static str,
    icon: &'static str,
    vdf: &'static str,
}

const TEMPLATES: [Template; 2] = [
    Template {
        name: "标准键鼠FPS",
        summary: "WASD 移动 · 鼠标瞄准",
        icon: "\u{e765}",
        vdf: include_str!("../../templates/keyboard-mouse-fps.vdf"),
    },
    Template {
        name: "标准手柄",
        summary: "双摇杆 · 模拟扳机",
        icon: "\u{e7fc}",
        vdf: include_str!("../../templates/gamepad.vdf"),
    },
];

#[derive(Default)]
pub(super) struct Dialog {
    selected: Option<usize>,
    game: bool,
    folder: Option<PathBuf>,
    destination: String,
    error: String,
}

impl Dialog {
    fn choose(&mut self, index: &str) {
        self.selected = index.parse().ok().filter(|&i| i < TEMPLATES.len());
        self.error.clear();
    }

    fn selection(&self, name: &str) -> Result<&'static str, &'static str> {
        let template = self.selected.ok_or("请选择一个映射模板")?;
        if name.trim().is_empty() {
            return Err("请输入配置名称");
        }
        Ok(TEMPLATES[template].vdf)
    }

    pub(super) fn draw(&self, f: &mut Frame) {
        let (x, y) = f.dialog(520, 334, "新建手柄配置");
        f.text(x + 20, y + 45, 480, 24, &self.destination, 13, CYAN);
        for (i, t) in TEMPLATES.iter().enumerate() {
            let left = x + 20 + i as i32 * 246;
            let chosen = self.selected == Some(i);
            let action = format!("template:{i}");
            let card = f.btn(
                left,
                y + 78,
                234,
                72,
                "",
                &action,
                if chosen { 0x173550 } else { SURF },
            );
            card.edge = col(if chosen { BLUE } else { KEY });
            let ink = if chosen { CYAN } else { INK };
            f.icon(left + 8, y + 86, 37, 54, t.icon, &action, ink).font = 22;
            f.text(left + 49, y + 88, 149, 26, t.name, 15, WHITE).bold = true;
            f.text(left + 49, y + 115, 174, 22, t.summary, 12, ink);
            if chosen {
                f.icon(left + 199, y + 85, 28, 26, "\u{e73e}", &action, CYAN);
            }
        }
        f.text(x + 20, y + 164, 90, 24, "配置名称", 13, WHITE);
        f.text(x + 116, y + 164, 383, 24, "自动添加 .vdf 后缀", 12, DIM)
            .align = 2;
        f.field(x + 20, y + 191, 480, 34);
        f.text(
            x + 20,
            y + 229,
            480,
            22,
            "仅创建一个 VDF 文件。切换手柄时，Studio 会在同一文件中适配手柄类型。",
            12,
            CYAN,
        );
        if !self.error.is_empty() {
            f.text(x + 20, y + 253, 480, 22, &self.error, 12, 0xff917c);
        }
        f.btn(x + 244, y + 282, 100, 34, "取消", "dismiss", KEY);
        f.btn(x + 352, y + 282, 148, 34, "创建并应用", "ok", BLUE);
    }
}

impl Desk {
    pub(super) fn open_template_dialog(&mut self, u: &Studio) -> Result<(), String> {
        if u.get_dirty() {
            return Err("请先保存或撤销当前布局的修改".into());
        }
        let game = u.get_game_mode();
        let folder = catalog::target(game);
        let destination = match folder.as_deref().and_then(Path::file_name) {
            Some(id) if game => format!("Steam 游戏模式  ·  {}", catalog::title(&id.to_string_lossy())),
            Some(_) => format!("全局模式  ·  {}", crate::PRODUCT_NAME),
            None if game => "请先启动需要映射的 Steam 游戏".into(),
            None => "请先登录 Steam".into(),
        };
        self.templates = Dialog {
            game,
            folder,
            destination,
            ..Default::default()
        };
        self.popup = "newlayout".into();
        u.set_entry("".into());
        Ok(())
    }

    pub(super) fn template_action(
        &mut self,
        u: &Studio,
        state: &State,
        action: &str,
        param: &str,
    ) -> Result<(), String> {
        match action {
            "template" => {
                self.templates.choose(param);
                return Ok(());
            }
            "escape" | "dismiss" | "cancelentry" => {}
            "ok" => {
                if let Err(error) = self.create_template(u, state) {
                    // Keep both selections and the input field available for correction.
                    self.templates.error = error;
                    return Ok(());
                }
            }
            _ => return Ok(()),
        }
        self.popup.clear();
        self.templates = Dialog::default();
        u.set_entry("".into());
        Ok(())
    }

    fn create_template(&mut self, u: &Studio, state: &State) -> Result<(), String> {
        let name = u.get_entry();
        let vdf = self.templates.selection(&name)?;
        let game = self.templates.game;
        if u.get_dirty() {
            return Err("当前布局已有修改，请先保存或撤销".into());
        }
        if self.templates.folder.is_none() {
            return Err(self.templates.destination.clone());
        }
        // The game or Steam account can change while the dialog is open.
        if u.get_game_mode() != game || catalog::target(game) != self.templates.folder {
            return Err("当前游戏或 Steam 账户已更改，请重新打开新建窗口".into());
        }
        let (doc, created) = catalog::create_named(game, name.trim(), vdf, u.get_mode())?;
        u.invoke_refresh();
        let mut ed = state.borrow_mut();
        *ed = doc;
        u.set_sync_result(0);
        ed.draw(u, 0);
        u.set_page(0);
        self.scroll = 0;
        self.live.borrow_mut().select(u, &ed, created);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_explicit_choice_and_name_and_parses_both_embedded_profiles() {
        let mut dialog = Dialog::default();
        assert!(dialog.selection("测试").is_err());
        for (i, marker) in ["key_press W", "xinput_button JOYSTICK_LEFT"]
            .iter()
            .enumerate()
        {
            dialog.choose(&i.to_string());
            assert!(dialog.selection("   ").is_err());
            let vdf = dialog.selection("测试").unwrap();
            assert!(vdf.contains(*marker));
            assert!(vdf.contains(TEMPLATES[i].name));
            assert!(
                vdf.lines()
                    .any(|s| s.split_whitespace().eq(["\"creator\"", "\"0\""]))
            );
            let profile = Profile::parse(vdf.to_owned()).unwrap();
            assert!(!profile.sets[0].rows.is_empty());
        }
        dialog.choose("2");
        assert!(dialog.selection("测试").is_err());
    }

    #[test]
    fn template_dialog_has_two_options_one_field_and_an_explicit_submit() {
        let mut frame = Frame {
            w: 1080,
            h: 640,
            ..Default::default()
        };
        let dialog = Dialog {
            error: "请输入配置名称".into(),
            ..Default::default()
        };
        dialog.draw(&mut frame);
        for action in ["template:0", "template:1", "ok", "dismiss"] {
            assert!(frame.v.iter().any(|t| t.action == action));
        }
        assert_eq!(frame.v.iter().filter(|t| t.kind == 3).count(), 1);
        let hint = frame
            .v
            .iter()
            .find(|t| t.label.contains("仅创建一个 VDF 文件"))
            .unwrap();
        assert!(hint.label.contains("同一文件"));
        assert!(frame.v.iter().all(|t| !t.label.contains("__")));
        let field = frame.v.iter().find(|t| t.kind == 3).unwrap();
        let error = frame
            .v
            .iter()
            .find(|t| t.label == dialog.error.as_str())
            .unwrap();
        let submit = frame.v.iter().find(|t| t.action == "ok").unwrap();
        assert!(field.y + field.h <= hint.y && hint.y + hint.h <= error.y);
        assert!(error.y + error.h <= submit.y);
        assert!(
            frame
                .v
                .iter()
                .all(|t| t.x >= 0 && t.y >= 0 && t.x + t.w <= frame.w && t.y + t.h <= frame.h)
        );
    }
}

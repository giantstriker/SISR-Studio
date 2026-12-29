//! Contextual, optional first steps. Opening or dismissing the guide must
//! never switch modes, register a shortcut, select a layout or start a driver.
use super::*;

const TABS: [&str; 3] = ["只改一个 Steam 游戏", "桌面或其他游戏", "先浏览或练习"];
const CHOICES: usize = 3;

pub(super) fn welcome(f: &mut Frame) {
    let x = 201;
    let width = f.w - x - 12;
    let y = 149;
    f.boxy(x, y, width, 52, ROW).edge = col(0x42576c);
    f.text(
        x + 14,
        y + 4,
        width - 599,
        23,
        "你想在哪里使用这套按键？",
        14,
        WHITE,
    )
    .bold = true;
    f.text(
        x + 14,
        y + 26,
        width - 599,
        20,
        "稍后可从「设置帮助」重新打开",
        12,
        DIM,
    );
    for (i, label) in TABS.iter().enumerate() {
        f.btn(
            f.w - 591 + i as i32 * 166,
            y + 9,
            159,
            34,
            label,
            format!("guide:{i}"),
            KEY,
        )
        .font = 12;
    }
    f.btn(f.w - 90, y + 9, 66, 34, "跳过", "skiphelp", SURF)
        .font = 12;
}

fn guidance_line(f: &mut Frame, x: i32, y: i32, title: &str, detail: &str) {
    f.text(x + 4, y, 704, 26, title, 15, WHITE).bold = true;
    f.text(x + 4, y + 25, 704, 42, detail, 13, DIM).kind = 21;
}

impl Desk {
    pub(super) fn guide_action(
        &mut self,
        u: &Studio,
        state: &State,
        k: &str,
        v: &str,
    ) -> Result<(), String> {
        if u.get_panel_app() != 0 || u.get_timeline() {
            return Ok(());
        }
        if u.get_first_visit() {
            u.set_first_visit(false);
            remember(u, "UiHelpSeen", true);
        }
        if k == "skiphelp" {
            return Ok(());
        }
        if u.get_page() != 0 {
            self.action(u, state, "nav:0", 0)?;
        }
        match (k, v) {
            ("help", _) => self.guide_tab = if u.get_game_mode() { 0 } else { 1 },
            ("guidegame", id) => {
                let app = id
                    .parse::<u32>()
                    .ok()
                    .filter(|id| *id != 0 && self.running_games.iter().any(|(app, _)| app == id))
                    .ok_or("所选游戏已退出，请重新选择正在运行的游戏。")?;
                // The user's explicit game is checked a second time by selectgame.
                if !u.get_game_mode()
                    && (u.get_running() || crate::hid::mapped::started())
                    && !ask(
                        "切换到游戏模式会停止全局输出，并恢复直接访问。请保持手柄连接，可能需要 Windows 授权。是否继续？",
                    )
                {
                    self.popup = "help".into();
                    return Ok(());
                }
                return self.action(u, state, &format!("selectgame:{app}"), 0);
            }
            ("guide", "global") if u.get_game_mode() => {
                if ask(
                    "将离开当前游戏布局，恢复全局输出设置。若之前开启了屏蔽，可能需要 Windows 授权。是否继续？",
                ) {
                    return self.action(u, state, "global", 0);
                }
            }
            ("guide", "prev") => self.guide_first = self.guide_first.saturating_sub(CHOICES),
            ("guide", "next") => {
                self.guide_first =
                    (self.guide_first + CHOICES).min(self.running_games.len().saturating_sub(1))
            }
            ("guide", "rescan") => {
                self.guide_first = 0;
                u.set_scan_requested(true);
                self.detect();
            }
            ("guide", "0" | "1" | "2") => {
                self.guide_tab = v.parse().unwrap_or_default();
                self.guide_first = 0;
            }
            ("guide", "practice") => {
                let mut ed = state.borrow_mut();
                let path = ed.export()?;
                u.set_exported_copy(path.to_string_lossy().as_ref().into());
                u.set_dirty(false);
                // Open an independent draft only after the new file has been
                // created and verified. It is never a live Steam selection.
                let mut doc = Editor::read_original(&path)?;
                doc.path = None;
                doc.origin = Origin::Local(path);
                self.live.borrow_mut().cancel();
                *ed = doc;
                ed.draw_external(u, 0);
                notify(
                    u,
                    1,
                    "已打开练习副本。原布局未更改，按 Ctrl+S 可另存练习结果。",
                );
                return Ok(());
            }
            _ => return Ok(()),
        }
        if self.guide_tab == 0 {
            self.request_files(u);
        }
        self.popup = "help".into();
        Ok(())
    }

    pub(super) fn guide_view(&self, f: &mut Frame, u: &Studio) {
        let (x, y) = f.dialog(768, 532, "设置帮助");
        let l = x + 24;
        f.text(l, y + 45, 714, 32, "你想在哪里使用这套按键？", 18, WHITE)
            .bold = true;
        f.text(
            l,
            y + 78,
            716,
            24,
            "选择下方任务只会显示步骤，不会自动切换模式或安装驱动。",
            13,
            DIM,
        );
        for (i, label) in TABS.iter().enumerate() {
            let on = i as u8 == self.guide_tab;
            let t = f.btn(
                l + i as i32 * 242,
                y + 115,
                234,
                36,
                label,
                format!("guide:{i}"),
                if on { KEY } else { ROW },
            );
            if on {
                t.edge = col(CYAN);
                t.ink = col(CYAN);
                t.bold = true;
            }
        }
        f.boxy(l, y + 165, 720, 246, SURF);
        let a = l + 14;
        if u.get_dirty() {
            guidance_line(
                f,
                a,
                y + 181,
                "请先保护当前修改",
                "切换布局或启动方式前，可以先另存一份副本。原文件和当前编辑内容都会保留。",
            );
            f.text(a + 4, y + 259, 674, 35, u.get_file(), 14, WHITE)
                .verbatim = true;
            f.btn(a + 4, y + 320, 178, 34, "另存副本", "save", BLUE);
        } else if self.guide_tab == 0 {
            guidance_line(
                f,
                a,
                y + 174,
                "选择正在运行的游戏",
                "请从 Steam 启动游戏，并在游戏属性中启用 Steam 输入。游戏模式使用原生输入，无需全局输出驱动。",
            );
            let count = self.running_games.len();
            let first = self.guide_first.min(count.saturating_sub(1));
            if count == 0 {
                f.text(
                    a + 4,
                    y + 262,
                    684,
                    30,
                    "还没有检测到正在运行的 Steam 游戏。",
                    14,
                    INK,
                );
                f.btn(
                    a + 4,
                    y + 316,
                    158,
                    34,
                    "刷新游戏列表",
                    "guide:rescan",
                    BLUE,
                );
            } else {
                for (i, (app, title)) in self
                    .running_games
                    .iter()
                    .skip(first)
                    .take(CHOICES)
                    .enumerate()
                {
                    let top = y + 244 + i as i32 * 38;
                    let selected = u.get_game_mode() && u.get_layout_game_id() == *app as i32;
                    let item = f.btn(
                        a + 4,
                        top,
                        684,
                        34,
                        format!("    {title}   ·   AppID {app}"),
                        if selected {
                            "files".to_owned()
                        } else {
                            format!("guidegame:{app}")
                        },
                        ROW,
                    );
                    item.align = 0;
                    item.verbatim = true;
                    f.text(
                        a + 510,
                        top,
                        164,
                        34,
                        if selected {
                            "选择布局"
                        } else {
                            "切换到此游戏"
                        },
                        12,
                        CYAN,
                    )
                    .align = 2;
                }
                if first > 0 {
                    f.btn(a + 4, y + 366, 98, 30, "上一页", "guide:prev", KEY);
                }
                if count > first + CHOICES {
                    f.btn(a + 110, y + 366, 98, 30, "下一页", "guide:next", KEY);
                }
                f.btn(
                    a + 534,
                    y + 366,
                    154,
                    30,
                    "刷新游戏列表",
                    "guide:rescan",
                    KEY,
                );
            }
        } else if self.guide_tab == 1 {
            let (headline, body, action, command) = self.global_step(u);
            guidance_line(f, a, y + 181, headline, body);
            f.btn(a + 4, y + 263, 226, 36, action, command, BLUE);
            if !engine::steam_session() && !u.get_game_mode() {
                f.btn(
                    a + 241,
                    y + 263,
                    191,
                    36,
                    "复制启动参数",
                    "copyinfo:launch",
                    KEY,
                );
                f.text(a+4,y+313,684,62,"手动添加时，在 Steam 库选择「添加非 Steam 游戏」，选中 Studio 主程序，再把启动参数粘贴到快捷方式属性中。",13,DIM).kind=21;
            } else {
                f.text(
                    a + 4,
                    y + 313,
                    684,
                    62,
                    "先用直接访问。只有按一次出现两次输入时，再到「手柄访问」检查屏蔽方式。",
                    13,
                    DIM,
                )
                .kind = 21;
            }
        } else {
            guidance_line(
                f,
                a,
                y + 181,
                "练习时保留原布局",
                "创建练习副本会将当前布局复制到 Exports 文件夹。编辑副本时不会向 Steam 提交，也不会覆盖原布局。",
            );
            f.btn(
                a + 4,
                y + 265,
                194,
                36,
                "创建练习副本",
                "guide:practice",
                BLUE,
            );
            f.btn(a + 208, y + 265, 218, 36, "打开本地布局文件…", "open", KEY);
            f.btn(a + 436, y + 265, 192, 36, "打开副本目录", "manage:5", KEY);
            f.text(
                a + 4,
                y + 322,
                684,
                55,
                "打开已关联的 Steam 布局时，请先检查「实时同步」。其他文件可在本地练习并另存。",
                13,
                DIM,
            )
            .kind = 21;
        }
        let hint = match self.guide_tab {
            0 => "选择游戏后从左上角打开或创建布局。改键后应用到 Steam，并在这款游戏里验证。",
            1 => {
                "试着将一个按键映射为空格。在记事本的「左右」之间按一下，应得到「左 右」。测试后可撤销。"
            }
            _ => "点手柄图上的按键，再选择键盘空格。Ctrl+Z 可撤销，Ctrl+S 可另存副本。",
        };
        f.text(l, y + 417, 716, 46, hint, 13, INK).kind = 21;
        f.btn(l, y + 480, 158, 32, "布局详情", "details", ROW);
        f.btn(l + 168, y + 480, 158, 32, "组件管理", "nav:4", ROW);
        f.btn(l + 558, y + 480, 162, 32, "返回编辑器", "dismiss", KEY);
    }

    fn global_step(&self, u: &Studio) -> (&'static str, &'static str, &'static str, &'static str) {
        if u.get_game_mode() {
            (
                "切换到全局模式",
                "切换前会检查当前布局是否已保存。Studio 将恢复你的全局输出和手柄访问设置。",
                "切换到全局模式",
                "guide:global",
            )
        } else if !self.flags[0] {
            (
                "先检查 Steam 安装目录",
                "目前可以编辑和导出布局。使用全局输出前，请确认已安装 Steam 并登录。",
                "应用设置",
                "nav:3",
            )
        } else if !engine::steam_session() {
            (
                "请从 Steam 库打开 Studio",
                "当前可以编辑布局。启动虚拟手柄需要通过 Steam 打开 Studio。更新已有快捷方式时可能需要重启 Steam。",
                "通过 Steam 启动本应用…",
                "register",
            )
        } else if !self.flags[1] || !self.flags[2] {
            (
                "检查全局输出组件",
                "在组件管理中检查缺少的项目。安装驱动会请求 Windows 授权，部分组件可能需要重启。",
                "组件管理",
                "nav:4",
            )
        } else if u.get_physical_count() == 0 && !crate::hid::winusb::physical_connected() {
            (
                "连接实体手柄",
                "请用数据线连接手柄或完成蓝牙配对，然后重新检测。无需先开启屏蔽。",
                "重新检测",
                "guide:rescan",
            )
        } else if !u.get_running() {
            (
                "启动全局输出",
                "先在布局上方选择游戏需要的手柄型号。如果游戏只支持 Xbox，请选择 Xbox。",
                "启动输出",
                "output",
            )
        } else if !self.flags[3] {
            (
                "检查 Steam 布局同步",
                "可以先保存到文件。要由 Studio 尝试应用布局，请在组件管理启用 Steam 调试，并在方便时重启 Steam。",
                "组件管理",
                "nav:4",
            )
        } else {
            (
                "选择游戏能识别的手柄",
                "选择游戏需要的型号，再检查「布局详情」中的连接与 Steam 状态。",
                "布局详情",
                "details",
            )
        }
    }
}

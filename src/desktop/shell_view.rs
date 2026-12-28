use super::*;

pub(super) fn sync_badge(u: &Studio) -> (&'static str, &'static str) {
    sync_status(u.get_sync_result(), u.get_target_mode() >= 0, u.get_dirty(), u.get_syncing())
}

// A Steam refresh confirms the selection, not the individual commands.
// Show a retry action only when the badge itself offers that action.
fn sync_status(result: i32, switching: bool, dirty: bool, live: bool) -> (&'static str, &'static str) {
    let label = match result {
        _ if switching => "切换中…",
        -2 if live => "同步已暂停",
        _ if dirty && live => "待同步",
        _ if dirty => "待保存",
        2 => "同步中…",
        4 => "等待输出",
        3 => "已刷新布局",
        1 => "已选中布局",
        -1 => return ("未确认 · 重试", "retrylayout"),
        _ if live => "同步已开启",
        _ => "手动模式",
    };
    (label, "")
}

#[test]
fn sync_badge_never_claims_binding_verification_or_hides_retry_behind_another_label() {
    for live in [true, false] {
        assert_eq!(sync_status(3, false, false, live), ("已刷新布局", ""));
        assert_eq!(sync_status(1, false, false, live), ("已选中布局", ""));
        assert_eq!(sync_status(-1, false, false, live), ("未确认 · 重试", "retrylayout"));
        assert_eq!(sync_status(-1, true, false, live), ("切换中…", ""));
        assert_eq!(sync_status(-1, false, true, live).1, "");
    }
    assert_eq!(sync_status(-2, false, true, true), ("同步已暂停", ""));
}

impl Desk {
    pub(super) fn shell(&self, f: &mut Frame, u: &Studio) {
        let (w, h) = (f.w, f.h);
        f.tile(0, 0, w, 44, BASE).action = "title".into();
        f.tile(0, 44, w, 1, EDGE);
        f.tile(0, 45, 188, h - 74, SIDE);
        f.tile(188, 45, 1, h - 74, EDGE);
        let logo = f.tile(14, 8, 28, 28, BASE);
        logo.kind = 1;
        logo.photo = u.get_brand();
        logo.action = "title".into();
        f.text(51, 0, 215, 44, crate::WINDOW_TITLE, 13, WHITE).bold = true;
        let game = u.get_game_mode();
        let running = u.get_running();
        let mut px = w - 225;
        for (i, g) in [
            "\u{e921}",
            if u.window().is_maximized() {
                "\u{e923}"
            } else {
                "\u{e922}"
            },
            "\u{e8bb}",
        ]
        .iter()
        .enumerate()
        {
            f.icon(
                w - 126 + i as i32 * 42,
                0,
                42,
                44,
                g,
                ["min", "max", "quit"][i],
                DIM,
            )
            .font = 11;
        }
        {
            let shield_ready =
                crate::hid::mapped::source_bridge() && crate::hid::winusb::output_ready();
            let (badge, ink, width) = if game {
                ("● 原生手柄直连", 0x9ed474, 108)
            } else if crate::hid::switcher::restoring() {
                ("● 正在清理旧屏蔽…", CYAN, 134)
            } else if crate::hid::switcher::taking() && !shield_ready {
                if crate::hid::switcher::is_hidhide_only() {
                    ("● 正在启动 HIDHIDE…", CYAN, 146)
                } else {
                    ("● 正在启动 GIH 屏蔽…", CYAN, 146)
                }
            } else if crate::hid::switcher::transitioning() {
                ("● 正在切换模式…", CYAN, 122)
            } else if u.get_stopping() {
                ("● 正在重置映射…", DIM, 114)
            } else if running && (u.get_output_active() || u.get_output_stage() == 4) {
                if crate::hid::mapped::source_bridge() {
                    let hh = crate::hid::switcher::is_hidhide_only();
                    if !crate::hid::winusb::physical_connected() {
                        if hh {
                            ("● HIDHIDE 预备 · 待插手柄", CYAN, 174)
                        } else {
                            ("● GIH 预备屏蔽 · 待插手柄", CYAN, 168)
                        }
                    } else if hh {
                        ("● HIDHIDE 屏蔽运行中", 0x9ed474, 152)
                    } else {
                        ("● GIH 屏蔽运行中", 0x9ed474, 128)
                    }
                } else {
                    ("● 映射运行中", 0x9ed474, 98)
                }
            } else {
                ("● 正在连接映射…", CYAN, 114)
            };
            let t = f.btn(px + 87 - width, 8, width, 28, badge, "", ROW);
            t.ink = col(ink);
            t.bold = true;
            px -= width + 6;
        }
        let mode_w = if game { 118 } else { 84 };
        let mode_x = px + 84 - mode_w;
        f.btn(
            mode_x,
            8,
            mode_w,
            28,
            if game {
                "Steam 游戏模式  ▼"
            } else {
                "全局模式  ▼"
            },
            "mode",
            KEY,
        );
        f.icon(mode_x - 40, 6, 34, 32, "\u{e72c}", "refresh", DIM);
        px = mode_x - 55;
        let ready = self.flags[..3].iter().all(|b| *b);
        for (s, ok, act) in [
            (if ready { "组件就绪" } else { "待配置" }, ready, "nav:4"),
            (
                if u.get_stopping() {
                    "正在停止"
                } else if u.get_paused() {
                    "输出已暂停"
                } else if u.get_output_active() {
                    if u.get_virtual_model() > 0 { "正在输出" } else { "确认虚拟手柄" }
                } else if running {
                    match u.get_output_stage() {
                        0 => "正在启动",
                        3 => "连接虚拟手柄",
                        // An idle relay is normal for mouse-only layouts.
                        _ => "",
                    }
                } else {
                    "输出已停止"
                },
                u.get_output_active() && u.get_virtual_model() > 0 && !u.get_stopping() && !u.get_paused(),
                "output",
            ),
            (
                if self.flags.first() == Some(&true) {
                    "Steam 已安装"
                } else {
                    "未找到 Steam"
                },
                self.flags.first() == Some(&true),
                "refresh",
            ),
        ] {
            if s.is_empty() || (game && act == "output") {
                continue;
            }
            let len = match act {
                "nav:4" => 78,
                "refresh" => 94,
                _ => 95,
            };
            px -= len;
            f.boxy(px, 10, len, 25, ROW).action = if act == "output" { "" } else { act }.into();
            f.dot(px + 10, 19, if ok { 0xa5d332 } else { MUTED });
            f.text(px + 22, 10, len - 23, 25, s, 11, WHITE);
            px -= 8;
        }
        f.text(16, 53, 165, 25, "控制器配置", 11, DIM);
        f.tile(15, 243, 159, 1, EDGE);
        f.text(16, 249, 165, 23, "系统与维护", 11, DIM);
        for (i, name, icon, y) in [
            (0, "按键映射", "\u{e7fc}", 79),
            (rumble::PAGE, "手柄振动", "\u{e877}", 117),
            (1, "手柄访问", "\u{ea18}", 155),
            (motion_view::PAGE, "体感检测", "\u{e9d9}", 193),
            (2, "配置备份", "\u{e74e}", 274),
            (4, "组件管理", "\u{e896}", 312),
            (3, "应用设置", "\u{e713}", 350),
            (credits::PAGE, "鸣谢", "\u{eb51}", 388),
        ] {
            let sel = u.get_page() == i;
            f.tile(0, y, 188, 38, if sel { 0x323a47 } else { SIDE })
                .action = format!("nav:{i}").into();
            if sel {
                f.tile(1, y + 5, 3, 28, BLUE).radius = 1;
            }
            let c = if sel { WHITE } else { DIM };
            f.icon(9, y, 27, 38, icon, "", c);
            f.text(41, y, 139, 38, name, 13, c).bold = sel;
        }
        // These cards follow connected devices, not the currently edited
        // profile, selected access rule or pending output destination.
        let physical = u.get_physical_model();
        let physical_online = u.get_physical_count() > 0;
        let virtual_id = u.get_virtual_model();
        let virtual_online = virtual_id > 0;
        let local_xbox = crate::hid::mapped::started() && !crate::hid::mapped::source_bridge();
        let virtual_status = if local_xbox && virtual_online {"已连接"} else if local_xbox {"本地输出"} else if virtual_online {
            if game || !running || u.get_stopping() || u.get_paused() || !u.get_output_active() {
                "仍在线"
            } else if virtual_id != selected_output(u) {
                "与目标不同"
            } else if !u.get_virtual_readback() {
                "引擎已识别"
            } else {
                "已连接"
            }
        } else if game {
            "未启用"
        } else if u.get_stopping() {
            "停止中"
        } else if !running || u.get_paused() {
            "未连接"
        } else if u.get_output_active() {
            "待确认"
        } else {
            "等待连接"
        };
        let target = if local_xbox {"Xbox 360 · WinUSB".to_owned()} else if game {
            "游戏原生输入".to_owned()
        } else {
            format!("目标 · {}", crate::pads::model_name(selected_output(u)))
        };
        let bridge_online = crate::hid::mapped::source_active()
            || (!crate::hid::mapped::source_bridge()
                && crate::hid::winusb::attached()
                && crate::hid::mapped::started());
        let bridge_taking = !bridge_online && crate::hid::switcher::taking();
        let bridge_state = if bridge_online {
            "已连接"
        } else if bridge_taking {
            "切换中"
        } else {
            "未启用"
        };
        let bridge_name = if bridge_online || bridge_taking {
            if crate::hid::switcher::is_hidhide_only() {
                "DualShock 4 (HidHide)"
            } else {
                "DualShock 4 (GIH)"
            }
        } else {
            "未开启屏蔽"
        };
        f.boxy(11, h - 189, 167, 150, ROW);
        f.tile(22, h - 140, 145, 1, 0x343c48);
        f.tile(22, h - 90, 145, 1, 0x343c48);
        let physical_display = if crate::hid::winusb::physical_connected() {
            crate::hid::winusb::physical_label().unwrap_or(physical.as_str())
        } else {
            physical.as_str()
        };
        for (y, title, state, name, online, accent) in [
            (h - 185, "真实手柄",
                if physical_online { "已连接" } else { "未检测到" },
                if physical_online { physical_display } else { "等待真实手柄" },
                physical_online, CYAN),
            (h - 135, "中转手柄", bridge_state, bridge_name,
                bridge_online || bridge_taking, 0x7cb7ff),
            (h - 85, "虚拟输出手柄", virtual_status,
                if virtual_online { crate::pads::model_name(virtual_id) } else { target.as_str() },
                virtual_online, 0xabe98e),
        ] {
            let tone = if !online { DIM } else if state == "已连接" { accent } else { 0xf1a742 };
            f.dot(21, y + 7, tone);
            f.text(34, y, 76, 20, title, 11, accent);
            f.text(109, y, 58, 20, state, 11, tone).align = 2;
            f.text(21, y + 19, 147, 22, name, 12, if online { WHITE } else { DIM }).bold = online;
        }
        f.tile(0, h - 29, w, 29, BASE);
        f.tile(0, h - 29, w, 1, EDGE);
        f.dot(15, h - 18, if u.get_dirty() { 0xf1a742 } else { MUTED });
        f.text(
            28,
            h - 29,
            w - 280,
            29,
            format!("{}   ·   {}", u.get_status(), u.get_file()),
            11,
            DIM,
        );
        for (x, t, label, act) in [
            (238, "Ctrl+S", "保存", "apply"),
            (154, "Ctrl+Z", "撤销", "undo"),
            (71, "Esc", "关闭", "escape"),
        ] {
            let wide = if x == 71 { 25 } else { 44 };
            f.btn(w - x, h - 22, wide, 16, t, act, ROW).font = 10;
            f.text(w - x + wide + 5, h - 29, 32, 29, label, 11, MUTED);
        }
    }
    pub(super) fn toolbar(&self, f: &mut Frame, u: &Studio) {
        let w = f.w;
        f.tile(189, 45, w - 189, 51, BASE);
        f.tile(189, 96, w - 189, 1, EDGE);
        let game = u.get_game_mode();
        let locating = game && (u.get_game() == "Steam" || u.get_game().is_empty());
        // In a narrow translated toolbar the model and filename cannot share
        // a single line. Use both lines and keep the user's filename verbatim.
        let stacked = !game && w < 1280 && u.get_language_revision() != 0;
        let name = if stacked {
            u.get_file()
        } else if locating {
            "正在检测游戏".into()
        } else if game {
            u.get_game()
        } else {
            crate::PRODUCT_NAME.into()
        };
        let xx = if w < 1280 {
            125
        } else if game {
            132
        } else {
            208
        };
        f.boxy(201, 53, xx, 36, SURF).action = "files".into();
        f.dot(
            211,
            67,
            if u.get_dirty() {
                0xf1a742
            } else if locating {
                MUTED
            } else {
                GREEN
            },
        );
        let game_title=f.text(227, 55, xx - 31, 18, name, 12, WHITE);
        game_title.bold=true;
        game_title.verbatim = (game && !locating) || (stacked && u.get_layout_loaded());
        f.text(
            227,
            72,
            xx - 30,
            16,
            if locating {
                "等待游戏启动".to_owned()
            } else if game {
                format!("布局 · {}", u.get_file())
            } else if stacked {
                crate::pads::model_name(selected_output(u)).to_owned()
            } else {
                format!("目标 {} · {}", crate::pads::model_name(selected_output(u)), u.get_file())
            },
            10,
            CYAN,
        );
        let x = 209 + xx;
        f.boxy(x, 54, 152, 34, 0x10141a);
        let active_skin = display_mode(u);
        for (i, (k, dx, dw)) in [("Xbox", 3, 43), ("PS", 47, 30), ("NS", 98, 31)]
            .iter()
            .enumerate()
        {
            let sel = active_skin == i as i32;
            let (bg, ink, act) = if game {
                (
                    if sel { 0x363c46 } else { 0x1b2028 },
                    if sel { 0x9ea7b4 } else { 0x555f6e },
                    String::new(),
                )
            } else {
                (
                    if sel { BLUE } else { ROW },
                    if sel { WHITE } else { DIM },
                    format!("skin:{i}"),
                )
            };
            f.btn(x + dx, 58, *dw, 26, k, act, bg).ink = col(ink);
        }
        let selected = active_skin == 1;
        let arrow = f.btn(
            x + 78,
            58,
            19,
            26,
            "▼",
            if game { "" } else { "psmodels" },
            if game {
                if selected { 0x363c46 } else { 0x1b2028 }
            } else if selected {
                BLUE
            } else {
                ROW
            },
        );
        arrow.font = 10;
        arrow.ink = col(if game {
            if selected { 0x8c96a4 } else { 0x555f6e }
        } else if selected {
            WHITE
        } else {
            DIM
        });
        let ns_selected = active_skin == 2;
        let ns_arrow = f.btn(
            x + 130,
            58,
            19,
            26,
            "▼",
            if game { "" } else { "nsmodels" },
            if game {
                if ns_selected { 0x363c46 } else { 0x1b2028 }
            } else if ns_selected {
                BLUE
            } else {
                ROW
            },
        );
        ns_arrow.font = 10;
        ns_arrow.ink = col(if game {
            if ns_selected { 0x8c96a4 } else { 0x555f6e }
        } else if ns_selected {
            WHITE
        } else {
            DIM
        });
        let pos = w - 646;
        let left = x + 160;
        let loaded = u.get_layout_loaded();
        let width = (pos - left - 39).clamp(64, 137);
        let n = u
            .get_sets()
            .row_data(u.get_set_index() as usize)
            .unwrap_or_default();
        let caption = if !loaded { "操作集".to_owned() } else if width >= 126 {
            format!("操作集 · {n}  ▼")
        } else {
            format!("{} ▼",crate::i18n::set_title(n.as_str()))
        };
        let sets = f.btn(left, 57, width, 28, caption, if loaded {"sets"} else {""}, if loaded {KEY} else {ROW});
        sets.verbatim=loaded && width<126;
        sets.font = 12;
        if !loaded { sets.ink = col(MUTED); }
        f.icon(left + width + 6, 57, 29, 28, "\u{e713}", if loaded {"cursor"} else {""}, if loaded {INK} else {MUTED})
            .bg = col(if loaded {KEY} else {ROW});
        let pos = pos.max(left + width + 42);
        f.boxy(pos, 55, 142, 32, 0x10141a);
        for (i, t) in ["简易布局", "进阶布局"].iter().enumerate() {
            let active = i == 0;
            f.btn(
                pos + 3 + i as i32 * 68,
                58,
                68,
                26,
                t,
                if active { "view:0" } else { "native" },
                if active { BLUE } else { ROW },
            )
            .font = 12;
        }
        let mut k = pos + 150;
        let save_x = w - 186;
        if k + 192 <= save_x {
            let (label, action) = sync_badge(u);
            f.btn(k, 57, 85, 28, label, action, ROW)
            .radius = 14;
            k += 90;
        }
        f.toggle(k, 61, u.get_syncing(), "sync");
        f.text(k + 47, 56, 55, 29, "实时同步", 12, WHITE);
        k += 102;
        if k + 116 <= save_x {
            f.icon(k, 56, 30, 30, "\u{e7a7}", "undo", DIM);
            f.icon(k + 32, 56, 30, 30, "\u{e7a6}", "redo", DIM);
            f.btn(k + 65, 57, 43, 28, "恢复", "revert", ROW).font = 12;
        }
        f.btn(save_x, 57, 70, 28, "保存改动", "savechanges", KEY).font = 12;
        f.btn(save_x + 75, 57, 70, 28, "应用改动", "apply", BLUE).font = 12;
        f.btn(w - 36, 57, 31, 28, "···", "more", BASE);
    }

    // Keep thin outlines visible when the full-resolution PNG is reduced to a small preview.
}

use super::*;

pub(super) fn sync_badge(u: &Studio) -> (&'static str, &'static str) {
    if u.get_steam_editor_busy() && u.get_target_mode() < 0 {
        return ("Steam 编辑中", "");
    }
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
        let game = u.get_game_mode();
        let running = u.get_running();
        if u.get_panel_app() != 0 {
            game_panel::header(f,u,self);
        } else {
            self.desktop_header(f,u,game,running);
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
        let bridge_online = self.replay_relay.is_some() || crate::hid::mapped::source_active()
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
        let bridge_name = if let Some(model) = self.replay_relay.or_else(crate::hid::mapped::source_controller) {
            let method = if self.replay_relay.is_some() || crate::hid::switcher::is_hidhide_only() { "HidHide" } else { "GIH" };
            format!("{} ({method})", model.name())
        } else if bridge_online {
            format!("{} (GIH)", crate::pads::model_name(crate::hid::mapped::model() + 1))
        } else if bridge_taking {
            "正在连接".to_owned()
        } else {
            "未开启屏蔽".to_owned()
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
            (h - 135, "中转手柄", bridge_state, bridge_name.as_str(),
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
        let start = if u.get_last_issue().is_empty() {
            f.dot(15, h - 18, if u.get_dirty() { 0xf1a742 } else { MUTED });
            28
        }else{
            let t=f.btn(8,h-26,123,23,"查看上次错误","lastissue",ROW);
            t.ink=col(0xffae92);
            t.font=12;
            142
        };
        f.text(
            start,
            h - 29,
            w - 396 - start,
            29,
            format!("{}   ·   {}", u.get_status(), u.get_file()),
            11,
            DIM,
        );
        for (x, t, label, act) in [
            (381, "Ctrl+S", document::shortcut(u), "apply"),
            (191, "Ctrl+Z", "撤销", "undo"),
            (87, "Esc", "返回", "escape"),
        ] {
            let wide = if act == "escape" { 31 } else { 48 };
            f.btn(w - x, h - 24, wide, 19, t, act, ROW).font = 11;
            f.text(w - x + wide + 6, h - 29, if act=="apply" {132} else {48}, 29, label, 12, DIM);
        }
    }
    fn desktop_header(&self, f: &mut Frame, u: &Studio, game:bool, running:bool) {
        let (w,h)=(f.w,f.h);
        f.tile(0, 0, w, 44, BASE).action = "title".into();
        f.tile(0, 44, w, 1, EDGE);
        f.tile(0, 45, 188, h - 74, SIDE);
        f.tile(188, 45, 1, h - 74, EDGE);
        let logo = f.tile(14, 8, 28, 28, 0);
        logo.kind = 1;
        logo.photo = u.get_brand();
        logo.action = "title".into();
        f.text(51, 0, 215, 44, crate::WINDOW_TITLE, 13, WHITE).bold = true;
        f.btn(254, 7, 100, 30, "设置帮助", "help", ROW).ink = col(CYAN);
        if !game {
            mapping_switch(f, u, 362);
        }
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
                ("● 原生手柄直连", if u.get_physical_count() > 0 {0x9ed474} else {DIM}, 108)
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
                if self.replay_relay.is_some() || crate::hid::mapped::source_bridge() {
                    let hh = self.replay_relay.is_some() || crate::hid::switcher::is_hidhide_only();
                    if self.replay_relay.is_none() && !crate::hid::winusb::physical_connected() {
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
                if running { ("● 正在连接映射…", CYAN, 114) } else { ("全局输出已停止", DIM, 112) }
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
        let ready = self.installer.is_none() && (if game { self.flags[0] } else { self.flags[..3].iter().all(|b| *b) });
        let (output_label, output_on) = output_badge(
            running, u.get_stopping(), u.get_paused(), u.get_output_active(),
            u.get_virtual_model() > 0, u.get_output_stage(),
        );
        for (s, ok, act) in [
            (if ready { "组件就绪" } else { "待配置" }, ready, "nav:4"),
            (output_label, output_on, "output"),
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
            if !game && px - len < 588 { continue; }
            px -= len;
            f.boxy(px, 10, len, 25, ROW).action = if act == "output" { "details" } else { act }.into();
            f.dot(px + 10, 19, if ok { 0xa5d332 } else { MUTED });
            f.text(px + 22, 10, len - 23, 25, s, 11, WHITE);
            px -= 8;
        }
        f.text(16, 53, 165, 25, "控制器配置", 11, DIM);
        f.tile(15, 243, 159, 1, EDGE);
        f.text(16, 249, 165, 23, "系统与维护", 11, DIM);
        for (i, name, icon, y) in [
            (0, "按键映射", "\u{e7fc}", 79),
            (rumble::PAGE, "手柄检测", "\u{e877}", 117),
            (motion_view::PAGE, "体感检测", "\u{e9d9}", 155),
            (1, "手柄访问", "\u{ea18}", 193),
            (2, "配置备份", "\u{e74e}", 274),
            (4, "组件管理", "\u{e896}", 312),
            (3, "应用设置", "\u{e713}", 350),
            (credits::PAGE, "致谢", "\u{eb51}", 388),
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
    }

    pub(super) fn toolbar(&self, f: &mut Frame, u: &Studio) {
        use crate::i18n::tr;
        let (w, game) = (f.w, u.get_game_mode());
        let detached = document::copy_only(u);
        f.tile(189, 45, w - 189, 51, BASE);
        f.tile(189, 96, w - 189, 1, EDGE);
        let primary_w = if u.get_timeline() { 164 } else { 126 };
        let primary = w - primary_w - 12;
        f.btn(primary, 54, primary_w, 34, document::shortcut(u), "apply", BLUE);
        let mut right = primary - 8;
        if !detached {
            right -= 110;
            f.btn(right, 54, 110, 34, "仅保存到文件", "savechanges", KEY);
            right -= 8;
        }
        if w >= 1220 || detached {
            right -= 112;
            f.btn(right, 54, 112, 34, "重新载入布局", "revert", ROW).font = 12;
            right -= 8;
        }
        right -= 68;
        f.icon(right, 54, 32, 34, "\u{e7a7}", "undo", INK);
        f.icon(right + 33, 54, 32, 34, "\u{e7a6}", "redo", INK);
        if !detached {
            right -= 121;
            f.toggle(right, 61, u.get_syncing(), "sync");
            f.text(right + 47, 54, 72, 34, "实时同步", 12, WHITE).action = "syncinfo".into();
        }
        let state_w = if w < 1220 { 144 } else { 172 };
        let file_w = (right - 201 - state_w - 16).min(490);
        let owner = self.document_owner(u);
        let file = f.boxy(201, 50, file_w, 41, SURF);
        file.action = "files".into();
        let title = f.text(213, 51, file_w - 42, 18, owner, 12, CYAN);
        title.verbatim = true;
        let name = f.text(213, 68, file_w - 42, 21, u.get_file(), 14, WHITE);
        name.bold = true;
        name.verbatim = u.get_document_kind() != "example";
        f.icon(201 + file_w - 30, 51, 28, 39, "\u{e70d}", "", DIM).font = 11;

        let left = 201 + file_w + 8;
        let details = f.boxy(left, 50, state_w, 41, ROW);
        details.action = "details".into();
        let failed = (u.get_steam_editor_busy() || matches!(u.get_sync_result(), -1 | -2)) && !detached;
        let ok = !detached && !u.get_dirty() && !u.get_document_changed() &&
            u.get_target_mode() < 0 && matches!(u.get_sync_result(), 1 | 3);
        let tint = if failed || u.get_dirty() { 0xf4b556 } else if ok { 0xace485 } else { DIM };
        if u.get_conflict_summary().is_empty() {
            f.text(left+10, 51, state_w-24, 19, document::file_state(u), 12, WHITE);
        } else {
            f.text(left+10,51,state_w-24,19,"查看版本冲突",12,0xffc474).action="details".into();
        }
        let (badge, retry) = sync_badge(u);
        if retry.is_empty() || detached {
            f.text(left+10, 69, state_w-20, 19, document::steam_state(u), 11, tint);
        } else {
            f.text(left+10, 69, state_w-22, 19, badge, 12, tint).action = retry.into();
        }
        f.icon(left+state_w-21, 52, 18, 18, "\u{e946}", "", DIM).font = 11;
        if right - left - state_w >= 116 {
            f.btn(left+state_w+8, 55, 105, 32, "布局详情", "details", ROW);
        }

        // Leave the right editor at its original height. Secondary information
        // folds into Details before the target picker or the set selector shrink.
        let inner = w - if u.get_input_name().is_empty() && !self.right_commands(u) && self.popup != "shift" && !self.shift_docked() { 0 } else { 435 };
        f.tile(189, 97, inner - 189, 43, SIDE);
        f.tile(189, 140, inner - 189, 1, EDGE);
        let span = inner - 213;
        // Keep the three layout tools reachable even beside the input inspector.
        let (set_w, menu_w, layout_w, summary_w, gap) = match span {
            750.. => (164, 98, 136, 101, 6),
            600.. => (110, 84, 108, 82, 5),
            _ => (70, 50, 93, 50, 4),
        };
        let summary_x = inner - 12 - summary_w;
        let menu_x = summary_x - gap - menu_w;
        let layout_x = menu_x - gap - layout_w;
        let sets_x = layout_x - gap - set_w;
        let space = sets_x - 201;
        if game {
            let caption = if space >= 362 {
                "Steam 游戏模式 · 由 Steam 和游戏处理输入"
            } else { "Steam 原生输入" };
            f.text(206, 100, space - 14, 36, caption, 13, CYAN).action = "details".into();
        } else {
            let label_w = if space >= 304 { 138 } else { 43 };
            let x = 201 + label_w;
            f.text(203, 100, label_w - 3, 36,
                if label_w > 45 { "游戏看到的手柄" } else { "目标" }, 12, INK).action = "details".into();
            f.boxy(x, 101, 152, 34, INPUT);
            let active = output_mode(u);
            for (mode, dx, dw, label, action) in [
                (0, 3, 43, "Xbox", "skin:0"), (1, 47, 30, "PS", "skin:1"),
                (1, 78, 19, "▼", "psmodels"), (2, 98, 31, "NS", "skin:2"),
                (2, 130, 19, "▼", "nsmodels"),
            ] {
                let selected = mode == active;
                let b = f.btn(x + dx, 105, dw, 26, label, action, if selected { BLUE } else { ROW });
                if label == "▼" { b.font = 10; }
                if selected { b.edge = col(0x92d8ff); }
            }
            let left = x + 164;
            let avail = sets_x - left - 7;
            if avail >= 112 {
                let status = document::output_state(u);
                let model = crate::pads::model_name(selected_output(u));
                let online = status == "已连接";
                let width = if avail > 410 { 220 } else { avail };
                let t = f.text(left, 99, width, 37, format!("{model} · {}", tr(status)), 12,
                    if online {0xade290} else { CYAN });
                t.action = "details".into();
                t.verbatim = true;
                if avail > 410 {
                    let text = format!("{} · {}", tr("真实手柄"), document::physical_name(u));
                    let t = f.text(left+width, 99, avail - width, 37, text, 12, DIM);
                    t.action = "details".into();
                    t.verbatim = true;
                }
            }
        }
        let loaded = u.get_layout_loaded();
        let n = u.get_sets().row_data(u.get_set_index() as usize).unwrap_or_default();
        let caption = if !loaded { tr("操作集") } else {
            let set = crate::i18n::set_title(n.as_str());
            if set_w > 145 { format!("{} · {set}  ▼",tr("操作集")) } else { format!("{set} ▼") }
        };
        let sets = f.btn(sets_x, 103, set_w, 31, caption, if loaded {"sets"} else {""}, if loaded {KEY} else {ROW});
        sets.verbatim = true;
        sets.font = 12;
        if !loaded { sets.ink = col(MUTED); }
        let compact = span < 600;
        for (x, width, label, command) in [
            (layout_x, layout_w, "光标状态切换", "layoutedit:global"),
            (menu_x, menu_w, if compact { "菜单" } else { "虚拟菜单" }, "layoutedit:menus"),
            (summary_x, summary_w, if compact { "总览" } else { "映射总览" }, "overview"),
        ] {
            let b = f.btn(x, 103, width, 31, label, if loaded { command } else { "" }, ROW);
            b.font = 12;
            if !loaded { b.ink = col(MUTED); }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum MappingStatus { On, Off, Resuming, Stopping, Failed, Blocked }

impl MappingStatus {
    fn checked(self) -> bool {
        matches!(self, Self::On | Self::Resuming | Self::Blocked)
    }
}

fn mapping_view(requested: bool, switching: bool, running: bool, stopping: bool,
                pause: actions::PauseStatus) -> MappingStatus {
    use actions::PauseStatus;
    if !requested {
        if stopping || pause == PauseStatus::Waiting { return MappingStatus::Stopping; }
        if pause == PauseStatus::Failed { return MappingStatus::Failed; }
        return MappingStatus::Off;
    }
    if switching || stopping || matches!(pause, PauseStatus::Resuming(_)) {
        MappingStatus::Resuming
    } else if running {
        MappingStatus::On
    } else {
        MappingStatus::Blocked
    }
}

pub(super) fn mapping_status(u: &Studio) -> MappingStatus {
    let requested = actions::MAPPING_REQUESTED.get() && !u.get_game_mode()
        && (crate::engine::steam_session() || u.get_running());
    mapping_view(requested, !u.get_startup_check().is_empty() || crate::hid::switcher::transitioning(),
        u.get_running() && !u.get_paused() && !crate::hid::winusb::input_stopped(),
        u.get_stopping(), actions::PAUSE.get())
}

#[test]
fn shield_transitions_preserve_both_mapping_choices() {
    use actions::PauseStatus::Idle;
    for requested in [true, false] {
        for (switching, running, stopping) in [
            (false,true,false), (false,true,true), (true,false,false),
            (false,false,false), (false,true,false),
        ] {
            assert_eq!(mapping_view(requested, switching, running, stopping, Idle).checked(), requested);
        }
    }
    assert_eq!(mapping_view(true,false,false,false,Idle), MappingStatus::Blocked);
    assert_eq!(mapping_view(false,true,false,false,Idle), MappingStatus::Off);
}

pub(super) fn mapping_switch(f: &mut Frame, u: &Studio, x: i32) {
    let current = mapping_status(u);
    let on = current.checked();
    let status = match current {
        MappingStatus::On => "映射已开",
        MappingStatus::Off => "映射已关",
        MappingStatus::Stopping => "正在停止",
        MappingStatus::Resuming => "正在恢复",
        MappingStatus::Failed => "暂停未确认",
        MappingStatus::Blocked => "输出受阻",
    };
    let action = "mappingtoggle";
    let key = game_panel::emergency_key();
    let chord = if u.get_stop_recording() { crate::i18n::tr("请按快捷键") }
        else if key == 0 { crate::i18n::tr("快捷键不可用") }
        else { game_panel::display_key(key).replace(' ', "") };
    f.btn(x, 7, 76, 30, status, action, ROW).ink = col(if current == MappingStatus::Blocked { 0xffbd62 } else if on { CYAN } else { WHITE });
    f.btn(x + 76, 7, 98, 30, chord, "stoprecord", if u.get_stop_recording() { BLUE } else { KEY }).font = 11;
    f.toggle(x + 179, 12, on, action);
}

fn output_badge(running: bool, stopping: bool, paused: bool, active: bool, identified: bool, stage: i32) -> (&'static str, bool) {
    if !stopping && !paused && active && identified {
        return ("正在输出", true);
    }
    let label = if stopping {
        "正在停止"
    } else if paused {
        "输出已暂停"
    } else if active {
        "确认虚拟手柄"
    } else if running {
        match stage {
            0 => "正在启动",
            3 => "连接虚拟手柄",
            // An idle relay is normal for mouse-only layouts.
            _ => "",
        }
    } else {
        "输出已停止"
    };
    (label, false)
}

#[test]
fn output_light_tracks_active_output_without_waiting_for_button_readback() {
    assert_eq!(output_badge(true,false,false,true,true,4), ("正在输出",true));
    assert_eq!(output_badge(true,false,false,true,false,4), ("确认虚拟手柄",false));
    assert_eq!(output_badge(true,false,true,true,true,4), ("输出已暂停",false));
    assert_eq!(output_badge(true,true,false,true,true,4), ("正在停止",false));
    assert_eq!(output_badge(false,false,false,false,false,0), ("输出已停止",false));
}

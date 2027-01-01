use super::*;

pub(super) fn ms_switch_available() -> bool {
    use crate::hid::switcher;
    crate::hid::mapped::source_bridge() && switcher::active_shield_mode().uses_relay() && !switcher::transitioning() && !switcher::recovery_pending()
}

impl Desk {
    pub(super) fn component_log(&self) -> String {
        format!("内置文件 {}    USB/IP {}    HidHide {}\n{}",
            if self.flags[1] { "校验通过" } else { "异常" },
            components::state_label(self.driver_states[0]),
            components::state_label(self.driver_states[1]), self.settings.log)
    }

    // Match the target directory, not the display name. Two game IDs can
    // share a title. Keep original indices for the context menu and copying.
    pub(super) fn current_directory(&self, u: &Studio) -> Option<PathBuf> {
        let i = self.folder as usize;
        let folder = u.get_folders().row_data(i)?;
        let destinations = self.destinations.borrow();
        let (name, path) = destinations.get(i)?;
        (display_title(name) == display_title(&folder)).then(|| path.clone())
    }

    pub(super) fn current_indices(&self, u: &Studio) -> Vec<usize> {
        let Some(dir) = self.current_directory(u) else { return Vec::new() };
        self.files.borrow().iter().enumerate().filter_map(|(i, (_, path))| {
            (path.parent() == Some(dir.as_path())).then_some(i)
        }).collect()
    }

    pub(super) fn draw_backup_panes(&self, f: &mut Frame, u: &Studio) {
        use backup_lists::{FILE_PITCH, FILE_TOP};
        let h = f.h;
        let [(x, nav), left, _manual, right] = backup_lists::columns(f.w);
        let mid = backup_lists::middle(h);
        let folders = u.get_folders();
        let folder = folders.row_data(self.folder as usize);
        let folder_rows = ((mid - 169) / 33).max(1) as usize;
        let start = (self.folder_scroll.max(0) as usize)
            .min(folders.row_count().saturating_sub(folder_rows));
        f.boxy(x, 117, nav, mid - 117, SURF);
        f.boxy(x, 117, nav, 50, ROW);
        f.text(x + 13, 117, nav - 126, 50, "游戏配置清单", 13, INK).bold = true;
        f.btn(x + nav - 109, 128, 97, 28, "返回按键映射", "nav:0", KEY).font = 12;
        for (n, (i, name)) in folders.iter().enumerate().skip(start).take(folder_rows).enumerate() {
            let selected = self.folder == i as i32;
            let y = 170 + n as i32 * 33;
            let tile = f.btn(x + 4, y, nav - 8, 32, format!("   {}", display_title(&name)),
                format!("folder:{i}"), if selected { 0x224a6b } else { SURF });
            tile.align = 0;
            tile.verbatim=true;
            tile.bold = selected;
        }
        if folders.row_count() == 0 {
            f.text(x + 12, 179, nav - 24, 32, "未检测到游戏配置目录", 12, DIM).align = 1;
        }
        self.draw_snapshots(f);
        let snapshot = self.snapshots.get(self.snap as usize);
        let live_indices = self.current_indices(u);
        let saved_indices = if snapshot.is_some() { self.snapshot_indices() } else { Vec::new() };
        let visible = backup_lists::capacity(h);
        let live = self.files.borrow();
        let can_copy_live = self.selected_current.as_ref().is_some_and(|path| {
            live_indices
                .iter()
                .any(|&index| live.get(index).map(|(_, p)| p) == Some(path))
        });
        let can_copy_snap = snapshot.is_some()
            && self.selected_backup.as_ref().is_some_and(|path| {
                saved_indices
                    .iter()
                    .any(|&index| self.snapshot_files.get(index) == Some(path))
            });
        let can_paste_live = self.can_paste_live(u);
        let can_paste_snap = self.can_paste_snapshot();
        for (saved, (x, width), indices, scroll, selected) in [
            (false, left, &live_indices, self.current_scroll, self.selected_current.as_ref()),
            (true, right, &saved_indices, self.file_scroll, self.selected_backup.as_ref()),
        ] {
            let count = indices.len();
            let first = (scroll.max(0) as usize).min(count.saturating_sub(visible));
            let end = (first + visible).min(count);
            let title = if saved { "快照配置" } else { "当前配置" };
            let accent = if saved { 0xabe98e } else { CYAN };
            f.boxy(x, 117, width, h - 162, SURF).action =
                if saved { "snappane" } else { "livepane" }.into();
            f.boxy(x, 117, width, 94, ROW);
            f.dot(x + 12, 134, accent);
            let title_w = if saved { (width - 148).max(60) } else { width - 35 };
            f.text(x + 25, 120, title_w, 32, title, 14, WHITE).bold = true;
            if saved {
                for (dx, ww, label, action) in [
                    (120, 64, "还原全部", "restore"),
                    (50, 42, "归档", "delsnap"),
                ] {
                    let enabled = snapshot.is_some();
                    let b = f.btn(x + width - dx, 124, ww, 25, label,
                        if enabled { action } else { "" }, if enabled { KEY } else { SURF });
                    b.font = if action == "delsnap" && u.get_language_revision() != 0 { 10 } else { 12 };
                    if !enabled { b.ink = col(MUTED); }
                }
                f.text(x + 12, 151, width - 24, 22,
                    snapshot.map_or("请先选择一份备份快照", |s| s.label.as_str()), 11, DIM);
                let enabled = snapshot.is_some() && !self.snapshot_groups.is_empty();
                let b = f.btn(x + 10, 178, width - 45, 28,
                    if enabled { format!("  {}", self.snapshot_game_title()) }
                    else { "  选择快照中的游戏".into() },
                    if enabled { "snapgame" } else { "" }, if enabled { KEY } else { SURF });
                b.align = 0;
                b.font = 12;
                b.verbatim=enabled;
                if !enabled { b.ink = col(MUTED); }
                let arrow = f.btn(x + width - 35, 178, 25, 28, "▼",
                    if enabled { "snapgame" } else { "" }, if enabled { KEY } else { SURF });
                arrow.font = 10;
                arrow.ink = col(if enabled { INK } else { MUTED });
            } else {
                f.text(x + 12, 151, width - 24, 22, "双击目标布局可应用，其他仅预览", 11, DIM);
                f.boxy(x + 10, 178, width - 20, 28, BASE);
                let target=f.text(x + 19, 178, width - 37, 28,
                    folder.as_ref().map_or("请选择目标游戏", |name| display_title(name)), 12, CYAN);
                target.bold=true;
                target.verbatim=folder.is_some();
            }
            if count == 0 {
                let hint = if saved && snapshot.is_none() { "尚未选择快照" }
                    else if saved { "没有可预览的快照布局" }
                    else if folder.is_none() { "尚未选择游戏" }
                    else { "此目录还没有手柄布局" };
                f.text(x + 10, FILE_TOP + 27, width - 20, 29, hint, 13, INK).align = 1;
                if !saved && folder.is_some() {
                    f.text(x + 10, FILE_TOP + 58, width - 20, 21,
                        "复制布局后可粘贴到这里", 11, DIM).align = 1;
                }
            }
            for (row, &i) in indices[first..end].iter().enumerate() {
                let path = if saved { self.snapshot_files.get(i) }
                    else { live.get(i).map(|(_, path)| path) };
                let Some(path) = path else { continue };
                let y = FILE_TOP + row as i32 * FILE_PITCH;
                let active = selected == Some(path);
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                let t = f.btn(x + 7, y, width - 49, FILE_PITCH - 3, format!("    {name}"),
                    format!("{}:{i}", if saved { "snapfile" } else { "layout" }),
                    if !active { ROW } else if saved { 0x295044 } else { 0x224a6b });
                t.align = 0;
                t.font = 12;
                t.verbatim=true;
                t.bold = active;
                if active {
                    t.ink = col(WHITE);
                    f.tile(x + 7, y + 4, 3, FILE_PITCH - 11, accent).radius = 1;
                }
                let op = if saved { "snapoptions" } else { "liveoptions" };
                f.btn(x + width - 39, y, 30, FILE_PITCH - 3, "⋯", format!("{op}:{i}"), KEY);
            }
            if count > visible {
                let track = h - 96 - FILE_TOP;
                let thumb = (track * visible as i32 / count as i32).max(18);
                let offset = (track - thumb) * first as i32 / (count - visible) as i32;
                f.tile(x + width - 6, FILE_TOP + offset, 3, thumb, MUTED).radius = 1;
            }
            f.tile(x + 9, h - 96, width - 18, 1, EDGE);
            let range = if count > visible { format!("{}–{end} / {count}", first + 1) }
                else { format!("{count} 份") };
            let footer_left = if width < 255 || (count > visible && width < 285) {
                range
            } else {
                let hint = if saved { "双击预览" } else { "单击选中" };
                format!("{range} · {hint}")
            };
            f.text(x + 11, h - 91, (width - 139).max(52), 42, footer_left, 11, DIM);
            let (can_copy, copy_action, can_paste, paste_action) = if saved {
                (can_copy_snap, "copysnap", can_paste_snap, "pastesnap")
            } else {
                (can_copy_live, "copylive", can_paste_live, "pastelive")
            };
            let copy_btn = f.btn(
                x + width - 122,
                h - 84,
                54,
                28,
                "复制",
                if can_copy { copy_action } else { "" },
                if can_copy { KEY } else { ROW },
            );
            copy_btn.font = 12;
            if !can_copy {
                copy_btn.ink = col(MUTED);
            }
            let paste_btn = f.btn(
                x + width - 62,
                h - 84,
                54,
                28,
                "粘贴",
                if can_paste { paste_action } else { "" },
                if can_paste { BLUE } else { ROW },
            );
            paste_btn.font = 12;
            if !can_paste {
                paste_btn.ink = col(MUTED);
            }
        }
    }

    pub(super) fn maintenance(&self, f: &mut Frame, u: &Studio) {
        let (w, h) = (f.w, f.h);
        let folder = self.snapshot_backup_label.clone().unwrap_or_else(|| {
            if u.get_page()==3 {PathBuf::from(&self.settings.dir)} else {self.settings.backup()}
        });
        match u.get_page() {
            rumble::PAGE => self.rumble_panel(f, u),
            1 => {
                self.access.draw_mode(f, self.snapshot_native_connected, u.get_game_mode(), is_gordon(u));
                let device = document::physical_name(u);
                f.text(227, 595, 125, 24, "实际连接", 13, DIM);
                f.text(360, 595, w - 412, 24, device, 14, INK).verbatim = true;
                f.btn(w - 211, 192, 172, 32, "排查重复输入", "duplicatehelp", KEY);
            }
            2 => {
                f.text(209, 54, 245, 31, "配置备份", 20, WHITE).bold = true;
                let latest = self.latest_manual_label();
                f.text(209, 87, 264, 21, latest, 12, DIM);
                let can_back_up = !document::copy_only(u) && !u.get_document_path().is_empty();
                let can_restore = self.selected_backup.as_ref().is_some_and(|file|
                    self.snapshot_indices().iter().any(|&i| self.snapshot_files.get(i) == Some(file)));
                for (offset, width, text, action, enabled) in [
                    (636, 132, "备份当前布局", "backupcurrent", can_back_up),
                    (498, 108, "备份全部配置", "backup", true),
                    (384, 92, "查看历史", "history", true),
                    (286, 116, "恢复所选布局", "restoreselected", can_restore),
                    (164, 85, "备份目录", "manage:3", true),
                    (73, 52, "刷新", "refresh", true),
                ] {
                    let primary = action == "backupcurrent" || (!can_back_up && action == "backup");
                    let b = f.btn(w - offset, 54, width, 32, text, if enabled {action} else {""},
                        if !enabled {ROW} else if primary {BLUE} else {KEY});
                    b.font = 12;
                    if !enabled { b.ink = col(MUTED); }
                }
                let hint = if can_back_up {
                    format!("{}  ·  {}", crate::i18n::tr("备份磁盘上的已保存版本"), u.get_file())
                } else { crate::i18n::tr("当前为预览，可从文件菜单选择布局备份") };
                f.text(w - 636, 87, 360, 21, hint, 12, DIM).verbatim = true;
                f.text(w - 272, 87, 250, 21, folder.display(), 11, DIM).verbatim = true;
                self.draw_backup_panes(f, u);
            }
            3 => {
                let x = (w + 189 - 960) / 2;
                let x = x.max(209);
                let width = (w - x - 20).min(960);
                f.text(x, 58, 260, 30, "应用设置", 20, WHITE).bold = true;
                f.text(
                    x,
                    87,
                    width - 706,
                    22,
                    if self.settings.changed() { "有设置未保存 · 点击撤销" } else { "主题和语言立即生效" },
                    12,
                    if self.settings.changed() { 0xffc16a } else { DIM },
                ).action=if self.settings.changed() {"discardprefs".into()} else { "".into() };
                let right = x + width;
                let theme = crate::i18n::tr(Theme::current(u).label());
                let label = crate::i18n::tr("主题");
                f.btn(right - 692, 67, 145, 32, format!("{label} · {theme}   ▼"), "themes", KEY).verbatim = true;
                f.text(right-541,68,88,30,"界面语言",13,INK).align=2;
                let lang=crate::i18n::label();
                let text=if lang=="跟随系统"{crate::i18n::tr(&lang)}else{lang};
                f.btn(right-443,68,193,30,format!("{text}   ▼"),"languages",KEY).verbatim=true;
                f.btn(right-242,68,144,30,"语言包目录","langdir",KEY);
                f.btn(right-90,67,90,32,"保存设置","saveprefs",if self.settings.changed() { BLUE } else {KEY});
                f.tile(189, 119, w - 189, 1, EDGE);
                // Reserve room for every setting even at the minimum window height.
                let gap = ((f.h - 720) / 9).clamp(0, 14);
                let row = |i: i32| 142 + i * (47 + gap) + match i {
                    0 => 0, 1..=2 => 20, 3..=5 => 40, 6 => 60, _ => 80,
                };
                for (index, title) in [
                    (0, "常规 · 路径修改后请保存设置"),
                    (1, "备份与快照 · 修改后请保存设置"),
                    (3, "保存确认与键鼠输入 · 修改确认选项后请保存设置"),
                    (6, "游戏内浮窗 · 立即生效"),
                    (7, "额外功能 · 立即生效"),
                ] {
                    f.text(x, row(index) - 21, width, 20, title, 12, if index >= 6 { CYAN } else { DIM })
                        .bold = true;
                }
                for (y, a, b, path, id) in [
                    (
                        row(0),
                        "Steam 安装目录",
                        format!("已识别 {} 个布局文件", u.get_catalog().row_count()),
                        self.settings.steam.clone(),
                        "steamdir",
                    ),
                    (
                        row(1),
                        "备份目录",
                        "存放布局快照和备份清单的文件夹".into(),
                        folder.display().to_string(),
                        "backupdir",
                    ),
                ] {
                    let hh = 46;
                    f.boxy(x, y, width, hh, SURF);
                    f.text(x + 17, y + 4, 254, 21, a, 14, WHITE);
                    f.text(x + 17, y + 24, 254, 18, b, 11, DIM);
                    let len = width - 367 - if y == row(0) { 86 } else { 0 };
                    f.boxy(x + 277, y + hh / 2 - 18, len, 36, INPUT).action = id.into();
                    f.text(x + 293, y + hh / 2 - 18, len - 22, 36, path, 13, WHITE).verbatim=true;
                    if y == row(0) {
                        f.btn(x + width - 167, y + hh / 2 - 14, 78, 28, "自动检测", "detect", KEY);
                    }
                    f.btn(
                        x + width - 81,
                        y + hh / 2 - 14,
                        63,
                        28,
                        "浏览…",
                        format!("browse:{id}"),
                        KEY,
                    );
                }
                f.boxy(x, row(2), width, 46, SURF);
                f.text(x + 17, row(2) + 4, 250, 21, format!("手动备份和删除备份各保留 {} 份", self.settings.keep), 13, WHITE);
                f.text(
                    x + 17,
                    row(2) + 24,
                    250,
                    18,
                    "保存设置后，各类超出限额的旧备份移入 Archive",
                    11,
                    DIM,
                );
                f.tile(x + 277, row(2) + 24, 260, 4, KEY);
                let n = self.settings.keep as i32;
                f.tile(x + 277, row(2) + 24, n * 260 / 100, 4, BLUE);
                f.boxy(x + 270 + n * 260 / 100, row(2) + 18, 14, 14, WHITE).radius = 7;

                for j in 0..=50 {
                    f.tile(x + 277 + 5 * j, row(2) + 12, 5, 24, 0).action =
                        format!("keep:{}", (j * 2).max(1)).into();
                }
                f.btn(x + 550, row(2) + 12, 62, 22, format!("{n}  份"), "retention", ROW)
                    .font = 12;

                f.boxy(x, row(3), width, 46, SURF);
                f.text(x + 17, row(3) + 4, 264, 20, "保存布局前确认", 13, WHITE);
                f.text(
                    x + 17,
                    row(3) + 24,
                    width - 88,
                    18,
                    "手动保存至 Steam 原布局文件前，询问是否继续",
                    11,
                    DIM,
                );
                f.toggle(right - 57, row(3) + 13, self.settings.confirm, "confirm");



                if crate::engine::USB_KBM_CAPABLE {
                f.boxy(x, row(4), width, 46, SURF);
                f.text(x + 17, row(4) + 4, 264, 20, "VIIPER 虚拟 USB 键鼠接管", 13, WHITE);
                f.text(
                    x + 17,
                    row(4) + 24,
                    width - 88,
                    18,
                    "每次启动需手动开启，不自启（通过 VIIPER + USB/IP 接管 Steam 键鼠映射）",
                    11,
                    DIM,
                );
                f.toggle(x + width - 57, row(4) + 13, kbm_enabled(), "kbm_toggle");

                let rem = crate::hid::kbm_guard::remaining_secs();
                f.boxy(x, row(5), width, 46, SURF);
                f.text(
                    x + 17,
                    row(5) + 4,
                    420,
                    20,
                    if crate::hid::kbm_guard::recovery_pending() {
                        "键鼠规则恢复未确认，请关闭临时屏蔽后重试".into()
                    } else if rem > 0 {
                        format!("开启后 120 秒内屏蔽真实键鼠信号（倒计时 {rem} 秒）")
                    } else {
                        "开启后 120 秒内屏蔽真实键鼠信号".into()
                    },
                    13,
                    if rem > 0 { 0xf1a742 } else { WHITE },
                );
                f.text(
                    x + 17,
                    row(5) + 24,
                    width - 88,
                    18,
                    "开启上方接管后屏蔽实体键鼠 2 分钟，倒计时结束后自动恢复（关闭接管也会立即恢复）",
                    11,
                    DIM,
                );
                f.toggle(x + width - 57, row(5) + 13, kbm_block_real_enabled(), "kbm_block_toggle");
                } else {
                    f.boxy(x,row(4),width, 46, SURF);
                    f.text(x+17,row(4) + 4,width-34,20,"Steam 键盘与鼠标映射",13,WHITE);
                    f.text(x+17,row(4) + 24,width-34,18,"直接使用 Steam 输出。简易布局底栏显示系统合成的按键、鼠标移动和滚轮。",11,DIM);
                    f.boxy(x,row(5),width, 46, SURF);
                    let pending=crate::hid::kbm_guard::recovery_pending();
                    f.text(x+17,row(5) + 4,width-150,20,if pending {"真实键鼠恢复未确认"} else {"实体键盘与鼠标"},13,if pending {0xf1a742} else {WHITE});
                    f.text(x+17,row(5) + 24,width-150,18,"内嵌引擎只提供虚拟手柄，USB 键鼠接管和临时屏蔽不可用。",11,DIM);
                    if pending {f.btn(x+width-114,row(5)+10,98,26,"重试恢复","kbm_block_toggle",ROW);}
                }

                game_panel::settings(f, u, x, row(6), width);

                // The three global options share all typography. Only the
                // switch and border indicate state, independent of theme.
                let ms_available = ms_switch_available();
                let ms_on = ms_available && crate::motion_ms::enabled();
                let extended = u.get_extended_sequences();
                let ms_hint = if !ms_available {
                    "仅 GIH 使用中转手柄。HidHide 和直连使用 Steam 原生体感预设。"
                } else if ms_on && crate::motion_ms::relay_passes_through() {
                    "当前曲线保持六轴 1∶1 直通。自定义瞄准参数后，MS 会处理体感数据。"
                } else if ms_on {
                    "MS 已接管中转，Z 轴角速度归零，加速度由姿态合成。关闭可恢复六轴直通，保留曲线参数。"
                } else {
                    "默认 1∶1 直通六轴。开启后会应用 MS 空间和曲线，并把所有布局的陀螺仪映射改为线性。"
                };
                let delay_hint = if extended {
                    "所有布局可设置最长 60 秒的延迟。实时同步时尝试恢复被缩短的延迟，Steam 可能限制实际时长。"
                } else {
                    "将所有宏的延迟上限从 1 秒提高到 60 秒。关闭后保留原有延迟，暂停自动恢复。"
                };
                for (n, title, hint, action, enabled, confirmed, retry) in [
                    (7, "解锁 Steam 轮询率（实验性）", self.polling.hint(), "steam_polling",
                        self.polling.enabled, self.polling.confirmed(), self.polling.retry_label()),
                    (8, "GIH 中转手柄 · MS 瞄准曲线", ms_hint, "ms_gyro_toggle", ms_on, ms_on, None),
                    (9, "延长序列（不稳定）", delay_hint, "extended_sequences", extended, extended, None),
                ] {
                    let y = row(n);
                    let card = f.boxy(x, y, width, 46, SURF);
                    card.help_key = action.into();
                    card.edge = col(if confirmed { BLUE } else { EDGE });
                    let curves = action == "ms_gyro_toggle" && ms_on;
                    let available = width - if retry.is_some() || curves { 224 } else { 88 };
                    if curves {
                        f.btn(right - 194, y + 9, 124, 28, "MS 曲线设置", "open_ms_gyro", BLUE).font = 12;
                    }
                    f.text(x + 17, y + 4, available, 20, title, 13, WHITE);
                    f.text(x + 17, y + 24, available, 18, hint, 11, DIM);
                    if let Some(label) = retry {
                        f.btn(right - 172, y + 11, 98, 28, label, "steam_polling_retry", KEY);
                    }
                    if action == "ms_gyro_toggle" && !ms_available {
                        let track = f.tile(right - 57, y + 13, 40, 20, KEY);
                        track.radius = 10;
                        track.help_key = action.into();
                        f.tile(right - 54, y + 16, 14, 14, DIM).radius = 8;
                    } else {
                        f.toggle(right - 57, y + 13, enabled, action);
                    }
                }
            }
            _ => {
                f.text(209, 58, 430, 32, "组件管理", 20, WHITE).bold = true;
                f.text(
                    209,
                    89,
                    550,
                    18,
                    if u.get_game_mode() { "游戏模式由 Steam 处理输入，无需安装全局输出驱动。" }
                    else { "先检查全局输出组件。无需开启屏蔽即可开始改键。" },
                    12,
                    DIM,
                );
                f.btn(w - 110, 69, 89, 28, "重新检测", "refresh", KEY);
                use crate::driver_status::State;
                let [usbip_ok, hidhide_ok] = self.driver_states.map(|s| s == State::Ready);
                let busy = self.installer.is_some();
                let game = u.get_game_mode();
                let ready = self.flags[0] && (game || (self.flags[1] && usbip_ok && hidhide_ok)) && !busy;
                let note = if busy {
                    "驱动安装中，请确认 Windows 权限并保持设备连接。"
                } else if !self.flags[0] {
                    "请先在应用设置中指定 Steam 客户端目录。"
                } else if game {
                    "Steam 已安装。请在目标游戏属性中确认 Steam 输入已启用。"
                } else if !self.flags[1] {
                    "组件文件缺失或校验失败，请重新解压完整的便携包。"
                } else if self.driver_states[0] == State::Restart {
                    components::REBOOT_USBIP
                } else if self.driver_states.contains(&State::Unknown) {
                    "无法确认驱动状态，请重新检测。"
                } else if self.driver_states.contains(&State::Incomplete) {
                    "驱动未就绪，请先重启 Windows。若仍未就绪，可重装对应驱动。"
                } else if !usbip_ok {
                    "点击「安装 USB/IP」即可安装虚拟手柄输出所需的驱动。"
                } else if !hidhide_ok {
                    "请安装 HidHide 以完成全局组件配置。安装不会自动开启屏蔽。"
                } else {
                    "手柄组件和 Steam 客户端均已就绪。"
                };
                f.boxy(209, 119, w - 230, 40, SURF);
                f.tile(210, 120, 4, 38, if ready { GREEN } else { 0xd4894a });
                f.text(230, 119, w - 275, 40, note, 12, WHITE);
                let rh = ((h - 416) / 4).min(78);
                f.boxy(209, 173, w - 230, 34 + 4 * rh, SURF);
                f.boxy(209, 173, w - 230, 34, ROW);
                f.text(226, 173, 235, 34, "组件及用途", 11, DIM);
                f.text(w - 219, 173, 90, 34, "状态", 11, DIM);
                f.text(w - 100, 173, 60, 34, "操作", 11, DIM);
                for (i, (a, b, c, btn, id)) in [
                    (
                        "USB/IP 虚拟总线驱动",
                        "提供虚拟手柄输出通道（Xbox / PS / NS）",
                        "集成项目  ·  SISR、VIIPER、SDL3、USB/IP (usbip-win2)",
                        if self.driver_states[0] == State::Restart {
                            "等待重启"
                        } else if busy && self.installing_index == 0 {
                            "安装中…"
                        } else if self.driver_states[0] != State::Missing {
                            "重装 USB/IP"
                        } else {
                            "安装 USB/IP"
                        },
                        if busy || !self.flags[1] || matches!(self.driver_states[0], State::Unknown | State::Restart) {
                            ""
                        } else if self.driver_states[0] != State::Missing {
                            "repairusbip"
                        } else {
                            "installusbip"
                        },
                    ),
                    (
                        "HidHide 屏蔽过滤驱动",
                        "按需隐藏实体和中转手柄，避免游戏收到重复输入",
                        "离线内置  ·  HidHide 1.5.230 (x64)",
                        if busy && self.installing_index == 1 {
                            "安装中…"
                        } else if self.driver_states[1] != State::Missing {
                            "重装 HidHide"
                        } else {
                            "安装 HidHide"
                        },
                        if busy || !self.flags[1] || self.driver_states[1] == State::Unknown {
                            ""
                        } else if self.driver_states[1] != State::Missing {
                            "repairhidhide"
                        } else {
                            "installhidhide"
                        },
                    ),
                    (
                        "Steam 客户端",
                        "由 Steam Input 提供手柄映射，需单独安装 Steam",
                        self.settings.active_steam(),
                        "打开 Steam 目录",
                        "steamfolder",
                    ),
                    (
                        "Steam 布局同步（可选）",
                        "用于从 Studio 应用到 Steam。关闭时仍可编辑和保存文件。",
                        "启用远程调试后需重启 Steam，请先保存游戏进度。",
                        if self.flags[3] { "已启用" } else { "启用" },
                        "cef",
                    ),
                ]
                .iter()
                .enumerate()
                {
                    let y = 207 + i as i32 * rh;
                    let ready = [usbip_ok, hidhide_ok, self.flags[0], self.flags[3]][i];
                    f.tile(210, y + rh - 1, w - 232, 1, EDGE);
                    let optional = (i < 2 && game) || i == 3;
                    f.dot(226, y + rh / 2, if ready { GREEN } else if optional { DIM } else { 0xf19645 });
                    f.text(246, y + 6, w - 560, 21, *a, 13, INK).bold = true;
                    f.text(246, y + 26, w - 550, 17, b, 12, DIM);
                    if rh > 61 {
                        f.text(246, y + 44, w - 550, 17, c, 11, MUTED);
                    }
                    f.btn(
                        w - 251, y + rh / 2 - 13, 90, 26,
                        if i < 2 { components::state_label(self.driver_states[i]) } else if ready && i == 3 { "已设置" } else if ready { "已可用" }
                        else if optional { "可选" } else { "需要处理" },
                        "", ROW,
                    ).ink = col(if ready {0xa5d879} else if optional {DIM} else {0xffbd62});
                    f.btn(w - 153, y + rh / 2 - 16, 118, 32, btn, id, KEY).font = 12;
                }
                f.boxy(209, h - 197, w - 230, 152, INPUT);
                f.boxy(209, h - 197, w - 230, 46, ROW);
                f.text(224, h - 197, 120, 46, "安装日志", 11, DIM);
                f.btn(w - 75, h - 188, 38, 28, "清空", "clearlog", KEY).font = 12;
                f.text(222, h - 150, w - 260, 87, &self.component_log(), 12, WHITE).kind=21;
                f.btn(w - 210, h - 188, 126, 28, "复制日志", "copyinfo:log", KEY).font=12;
            }
        }
    }
}

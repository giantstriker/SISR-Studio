//! Describe the current editor, rather than guessing the file from the
//! foreground process. These labels never decide which file may be written.
use super::*;
use crate::i18n::tr;

impl Editor {
    pub(crate) fn describe(&self, u: &Studio) {
        let shared = self
            .path
            .as_deref()
            .and_then(catalog::shared::source_details);
        let (kind, path) = match &self.origin {
            Origin::Backup(path) => ("backup", Some(path.as_path())),
            Origin::Preview(path) => ("preview", Some(path.as_path())),
            Origin::Local(path) => ("local", Some(path.as_path())),
            Origin::Removed => ("removed", None),
            Origin::Example => ("example", None),
            Origin::Template => ("template", None),
            Origin::Managed => match shared.as_ref() {
                Some((source, _, _)) => ("shared", Some(source.as_path())),
                None if self.path.is_none() => ("preview", None),
                None if u.get_game_mode() => ("game", self.path.as_deref()),
                None => ("studio", self.path.as_deref()),
            },
        };
        let app = shared
            .as_ref()
            .map(|s| s.2)
            .or_else(|| {
                (kind == "game")
                    .then(|| path?.parent()?.file_name()?.to_str()?.parse::<u32>().ok())
                    .flatten()
            })
            .unwrap_or(0);
        let home = shared
            .as_ref()
            .map(|s| s.1.as_path())
            .unwrap_or(Path::new(""));
        let path = path.unwrap_or(Path::new("")).to_string_lossy();
        if u.get_document_path().as_str() != path.as_ref()
            || u.get_document_kind() != kind
            || u.get_document_app() != app as i32
        {
            u.set_sync_result(0);
            u.set_exported_copy("".into());
        }
        let changed = self.base != self.profile.text;
        if changed && !u.get_document_changed() && matches!(u.get_sync_result(), 1 | 3) {
            u.set_sync_result(0);
        }
        if self.saved != self.profile.text {
            u.set_exported_copy("".into());
        }
        u.set_document_path(path.as_ref().into());
        u.set_document_home(home.to_string_lossy().as_ref().into());
        u.set_document_app(app as i32);
        u.set_document_kind(kind.into());
        u.set_document_changed(changed);
        self.describe_conflict(u);
    }

    pub(crate) fn describe_conflict(&self, u: &Studio) {
        use crate::sync::conflict::{Revision, Selection};
        let Some(c) = &self.conflict else {
            if !u.get_conflict_summary().is_empty() {
                u.set_conflict_summary("".into());
                u.set_conflict_local("".into());
                u.set_conflict_remote("".into());
                u.set_conflict_copy("".into());
            }
            return;
        };
        let format_revision = |r: &Revision| {
            let time = r
                .time
                .and_then(|v| v.duration_since(std::time::UNIX_EPOCH).ok())
                .and_then(|d| catalog::snapshot::local_time(d.as_millis().try_into().ok()?))
                .unwrap_or_else(|| tr("时间未知"));
            let mut line = format!("{time}   ·   {} B", r.bytes);
            if !r.example.is_empty() {
                line.push_str("   ·   ");
                if let Some((key, out)) = r.example.split_once(" → ") {
                    line.push_str(&format!("{} → {}", tr(key), tr(out)));
                } else {
                    line.push_str(&tr(&r.example));
                }
            }
            line
        };
        u.set_conflict_summary(
            match c.selection {
                Selection::Local => "采用较新的 Studio 草稿，已保留原磁盘文件",
                Selection::Disk => "已载入较新的磁盘文件，已保留 Studio 草稿",
                Selection::Paused if c.copy.is_some() => "修改时间相同，已暂停并备份草稿",
                Selection::Paused => "两边都有更改，请先另存草稿，再重新载入",
            }
            .into(),
        );
        u.set_conflict_local(format_revision(&c.local).into());
        u.set_conflict_remote(format_revision(&c.disk).into());
        u.set_conflict_copy(
            c.copy
                .as_deref()
                .unwrap_or(Path::new(""))
                .to_string_lossy()
                .as_ref()
                .into(),
        );
    }
}

pub(super) fn copy_only(u: &Studio) -> bool {
    !u.get_layout_loaded()
        || matches!(
            u.get_document_kind().as_str(),
            "preview" | "local" | "backup" | "template" | "example" | "removed"
        )
}

pub(super) fn shortcut(u: &Studio) -> &'static str {
    if u.get_timeline() {
        "保存宏到布局"
    } else if copy_only(u) {
        "另存副本"
    } else {
        "应用到 Steam"
    }
}

pub(super) fn file_state(u: &Studio) -> &'static str {
    if u.get_dirty() {
        "有未保存的修改"
    } else if !u.get_exported_copy().is_empty() && (copy_only(u) || u.get_document_changed()) {
        "已另存副本"
    } else if copy_only(u) {
        "原件只读"
    } else if u.get_document_changed() {
        "原布局未更新"
    } else {
        "文件已保存"
    }
}

pub(super) fn steam_state(u: &Studio) -> &'static str {
    if copy_only(u) {
        return "不会提交到 Steam";
    }
    if u.get_target_mode() >= 0 {
        return "正在切换手柄";
    }
    if u.get_steam_editor_busy() {
        return "请关闭 Steam 布局窗口";
    }
    if u.get_sync_result() == -2 {
        return "同步已暂停";
    }
    if u.get_document_changed() || u.get_dirty() {
        return if u.get_syncing() {
            "等待自动同步"
        } else {
            "修改尚未应用"
        };
    }
    match u.get_sync_result() {
        3 => "Steam 已刷新布局",
        1 => "Steam 已选中布局",
        2 => "等待 Steam 确认",
        4 => "等待虚拟输出",
        -1 => "Steam 未确认",
        _ => "尚无 Steam 回执",
    }
}

pub(super) fn output_state(u: &Studio) -> &'static str {
    if u.get_game_mode() {
        "Steam 原生输入"
    } else if u.get_stopping() {
        "停止中"
    } else if u.get_target_mode() >= 0 {
        "切换中…"
    } else if u.get_paused() {
        "输出已暂停"
    } else if !u.get_running() {
        "输出已停止"
    } else if !u.get_output_active() || u.get_virtual_model() <= 0 {
        "等待连接"
    } else if u.get_virtual_model() != selected_output(u) {
        "与目标不同"
    } else if !u.get_virtual_readback() {
        "引擎已识别"
    } else {
        "已连接"
    }
}

pub(super) fn physical_name(u: &Studio) -> String {
    if crate::hid::winusb::physical_connected()
        && let Some(label) = crate::hid::winusb::physical_label()
    {
        return label.to_owned();
    }
    if u.get_physical_count() > 0 && !u.get_physical_model().is_empty() {
        u.get_physical_model().to_string()
    } else {
        tr("未检测到")
    }
}

impl Desk {
    pub(super) fn custom_active(&self, u: &Studio) -> bool {
        let path = u.get_document_path();
        !path.is_empty()
            && u.get_document_kind() == "studio"
            && ((u.get_panel_app() == -1
                && self.linked_to(&self.overlay_exe, Path::new(path.as_str())))
                || self.custom_return.as_ref().is_some_and(|(exe, _, active)| {
                    active == Path::new(path.as_str()) && self.linked_to(exe, active)
                }))
    }

    pub(super) fn document_owner(&self, u: &Studio) -> String {
        let game = || {
            if u.get_document_app() != 0 && u.get_layout_game_id() != u.get_document_app() {
                format!("AppID {}", u.get_document_app() as u32)
            } else if u.get_game().is_empty() || u.get_game() == "Steam" {
                tr("等待游戏启动")
            } else {
                u.get_game().to_string()
            }
        };
        match u.get_document_kind().as_str() {
            "example" => tr("示例 · 不会写入游戏"),
            "template" => tr("模板 · 不会写入游戏"),
            "backup" => tr("备份预览 · 原件只读"),
            "removed" => tr("已删除 · 仅预览"),
            "local" => tr("仅本地 · 原件只读"),
            "preview" => tr("布局预览 · 原件只读"),
            "shared" => format!(
                "{} · {}",
                tr("游戏原布局"),
                catalog::shared::title().unwrap_or_else(game)
            ),
            _ if u.get_game_mode() => game(),
            _ if self.custom_active(u) => {
                let title = if u.get_panel_app() == -1 {
                    u.get_panel_name().to_string()
                } else {
                    self.custom_return
                        .as_ref()
                        .and_then(|(exe, _, _)| Path::new(exe).file_stem())
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default()
                };
                format!("{} · {title}", tr("Studio 关联"))
            }
            _ if u.get_panel_app() == -1 => tr("Studio · 未关联此游戏"),
            _ => crate::PRODUCT_NAME.to_owned(),
        }
    }
}

fn basename(path: &str) -> &str {
    Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
}

impl Desk {
    pub(super) fn shared_count(&self, u: &Studio) -> usize {
        let path = u.get_document_path();
        if path.is_empty() || u.get_document_kind() != "studio" {
            return 0;
        }
        self.association_count(Path::new(path.as_str()))
    }

    pub(super) fn return_label(&self, u: &Studio) -> Option<String> {
        let mut home = u.get_document_home().to_string();
        if home.is_empty()
            && self.custom_active(u)
            && let Some((_, path, active)) = &self.custom_return
            && path != active
        {
            home = path.to_string_lossy().into_owned();
        }
        (!home.is_empty()).then(|| format!("{} · {}", tr("切回桌面后恢复"), basename(&home)))
    }

    fn context_hint(&self, u: &Studio) -> String {
        if copy_only(u) {
            return tr("这里的修改只用于预览或练习。另存副本不会改动源文件。");
        }
        if u.get_document_kind() == "shared" {
            return tr("保存会修改这款 Steam 游戏的原布局。游戏模式和全局输出共用它。");
        }
        if u.get_game_mode() {
            return tr("按键由 Steam 和游戏处理。请在目标游戏内验证映射。");
        }
        let count = self.shared_count(u);
        if count > 0 {
            return format!(
                "{} {count}  ·  {}",
                tr("关联游戏数"),
                tr("修改影响所有关联游戏。解除关联不会删除文件。")
            );
        }
        if u.get_panel_app() == -1 {
            return tr("当前是桌面布局。可从左上角关联本游戏的 Studio 布局。");
        }
        tr("此布局用于 Studio 全局输出。游戏只支持 Xbox 时，请在目标型号中选择 Xbox。")
    }

    pub(super) fn copy_details(&self, u: &Studio, item: &str) -> Result<(), String> {
        let data = match item {
            "log" => self.component_log(),
            "issue" => u.get_last_issue().to_string(),
            "launch" => crate::shortcut::OPTIONS.to_string(),
            "path" => u.get_document_path().to_string(),
            "conflict" => u.get_conflict_copy().to_string(),
            "status" => format!(
                "{}\n{}\n{}\n{}\n{}\n{}\n{}",
                self.document_owner(u),
                u.get_document_path(),
                tr(file_state(u)),
                tr(steam_state(u)),
                tr(output_state(u)),
                u.get_status(),
                u.get_exported_copy()
            ),
            _ => return Err("暂无可复制的内容".into()),
        };
        let data = if item == "status" && !u.get_conflict_summary().is_empty() {
            format!(
                "{data}\n{}\nStudio · {}\n{} · {}\n{}",
                tr(u.get_conflict_summary().as_str()),
                u.get_conflict_local(),
                tr("磁盘版本"),
                u.get_conflict_remote(),
                u.get_conflict_copy()
            )
        } else {
            data
        };
        super::clipboard::copy(&data)?;
        let status = u.get_status();
        notify(u, 1, "已复制到剪贴板");
        u.set_status(status);
        Ok(())
    }

    pub(super) fn layout_details(&self, f: &mut Frame, u: &Studio) {
        let (x, y) = f.dialog(804, 610, "布局详情");
        let l = x + 22;
        let raw = |tile: &mut Tile| {
            tile.verbatim = true;
            tile.kind = 21;
        };
        let title = format!("{}   /   {}", self.document_owner(u), u.get_file());
        let name = f.text(l, y + 43, 615, 33, title, 16, WHITE);
        name.verbatim = true;
        name.bold = true;
        if u.get_document_app() != 0 {
            f.text(
                l + 622,
                y + 43,
                138,
                33,
                format!("AppID {}", u.get_document_app() as u32),
                12,
                CYAN,
            )
            .align = 2;
        }
        raw(f.text(l, y + 76, 760, 40, self.context_hint(u), 13, CYAN));
        if let Some(home) = self.return_label(u) {
            f.text(l, y + 114, 755, 21, home, 12, DIM).verbatim = true;
        }
        for top in [143, 233, 323] {
            f.boxy(l, y + top, 760, 82, SURF);
        }
        f.text(l + 16, y + 150, 132, 25, "布局文件", 14, WHITE).bold = true;
        f.text(
            l + 150,
            y + 150,
            372,
            25,
            file_state(u),
            13,
            if u.get_dirty() { 0xf4b556 } else { INK },
        );
        let path = u.get_document_path();
        if !path.is_empty() {
            raw(f.text(l + 16, y + 175, 609, 44, path, 12, DIM));
            f.btn(l + 632, y + 177, 112, 32, "复制路径", "copyinfo:path", KEY)
                .font = 12;
        } else {
            f.text(
                l + 16,
                y + 175,
                708,
                39,
                "此布局没有写入目标。请另存副本或选择已关联的布局。",
                13,
                DIM,
            )
            .kind = 21;
        }

        let editing = self
            .live
            .try_borrow()
            .is_ok_and(|sync| sync.editing_in_steam());
        let pending = self
            .live
            .try_borrow()
            .is_ok_and(|sync| sync.pending_write());
        f.text(l + 16, y + 239, 132, 25, "Steam 同步", 14, WHITE)
            .bold = true;
        let state = if editing && !copy_only(u) {
            "Steam 正在编辑"
        } else {
            steam_state(u)
        };
        f.text(
            l + 150,
            y + 239,
            472,
            25,
            state,
            13,
            if matches!(u.get_sync_result(), -1 | -2) {
                0xf4b556
            } else {
                INK
            },
        );
        let hint = if copy_only(u) {
            "此处不会自动保存到 Steam。"
        } else if editing {
            "Studio 已暂停提交。请先完成 Steam 编辑，再检查两个版本。"
        } else if !self.flags[3] && !matches!(u.get_sync_result(), 1 | 3) {
            "可先保存文件。自动应用需要在组件管理启用 Steam 调试并重启 Steam。"
        } else if u.get_syncing() {
            "实时同步已开启。修改后会自动保存文件并尝试应用到 Steam。"
        } else {
            "实时同步已关闭。仅保存到文件不会请求 Steam 切换布局。"
        };
        f.text(l + 16, y + 263, 606, 46, hint, 12, DIM).kind = 21;
        if !copy_only(u)
            && !pending
            && !editing
            && !u.get_dirty()
            && !u.get_document_changed()
            && matches!(u.get_sync_result(), -1 | -2)
        {
            f.btn(l + 632, y + 266, 112, 32, "重新提交", "retrylayout", KEY)
                .font = 12;
        } else if u.get_panel_app() == 0 && !copy_only(u) && !self.flags[3] {
            f.btn(l + 632, y + 266, 112, 32, "组件管理", "nav:4", KEY)
                .font = 12;
        }

        f.text(l + 16, y + 329, 132, 26, "输入与输出", 14, WHITE)
            .bold = true;
        let device = if u.get_game_mode() {
            tr("Steam 原生输入")
        } else {
            format!(
                "{} · {}",
                crate::pads::model_name(selected_output(u)),
                tr(output_state(u))
            )
        };
        let line = format!("{}   →   {device}", physical_name(u));
        f.text(l + 150, y + 329, 580, 26, line, 13, INK).verbatim = true;
        let output = if u.get_game_mode() {
            "无需虚拟手柄。在当前游戏中按一次映射键，确认只触发一次。"
        } else if !u.get_running() && !crate::engine::steam_session() {
            "请从 Steam 库打开 Studio 后再启动虚拟手柄。"
        } else if u.get_virtual_readback() && output_state(u) == "已连接" {
            "系统已读到虚拟手柄报告。游戏是否接受该型号，请到游戏内验证。"
        } else {
            "尚未确认目标手柄报告。检查输出状态和下方输入记录，键鼠事件可能来自其他应用。"
        };
        f.text(l + 16, y + 354, 725, 44, output, 12, DIM).kind = 21;
        if !u.get_conflict_summary().is_empty() {
            let t = f.text(l, y + 413, 620, 28, u.get_conflict_summary(), 13, 0xf4b556);
            t.bold = true;
            f.btn(l + 630, y + 414, 130, 26, "知道了", "ackconflict", ROW)
                .font = 12;
            for (row, (label, line)) in [
                ("Studio 草稿", u.get_conflict_local()),
                ("磁盘版本", u.get_conflict_remote()),
            ]
            .into_iter()
            .enumerate()
            {
                let top = y + 443 + row as i32 * 26;
                f.text(l, top, 126, 25, label, 12, DIM);
                f.text(l + 128, top, 632, 25, line, 12, INK).verbatim = true;
            }
            if !u.get_conflict_copy().is_empty() {
                raw(f.text(l, y + 497, 599, 50, u.get_conflict_copy(), 12, CYAN));
                f.btn(
                    l + 605,
                    y + 505,
                    155,
                    32,
                    "复制副本路径",
                    "copyinfo:conflict",
                    KEY,
                )
                .font = 12;
            } else {
                f.text(
                    l,
                    y + 497,
                    755,
                    50,
                    "另存副本可保留当前草稿，重新载入会打开磁盘上的版本。",
                    12,
                    CYAN,
                )
                .kind = 21;
            }
        } else {
            f.text(l, y + 414, 711, 26, "最近状态", 13, WHITE).bold = true;
            let status = if !u.get_exported_copy().is_empty() && !u.get_dirty() {
                format!("{} · {}", tr("已另存副本"), u.get_exported_copy())
            } else {
                tr(u.get_status().as_str())
            };
            raw(f.text(l, y + 440, 760, 56, status, 12, INK));
            let verify = if u.get_game_mode() {
                "请仅在目标游戏内验证。Ctrl+Z 可撤销最近一次编辑。"
            } else {
                "验证方法：映射空格，在记事本的「左右」之间按一次，应得到「左 右」。测试后可撤销。"
            };
            f.text(l, y + 500, 760, 49, verify, 12, CYAN).kind = 21;
        }
        f.btn(l, y + 557, 132, 34, "复制详情", "copyinfo:status", KEY)
            .font = 12;
        f.btn(l + 140, y + 557, 126, 34, "另存副本", "save", KEY)
            .font = 12;
        f.btn(l + 274, y + 557, 132, 34, "撤销上一步", "undo", ROW)
            .font = 12;
        f.btn(l + 414, y + 557, 146, 34, "重新载入布局", "revert", ROW)
            .font = 12;
        f.btn(l + 627, y + 557, 133, 34, "返回编辑器", "dismiss", BLUE)
            .font = 12;
    }
}

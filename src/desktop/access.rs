//! Discovery only reads state. Startup can re-open exactly the physical
//! controllers previously confirmed for the same backend.
use super::*;

#[derive(Default)]
pub(super) struct Panel {
    session: hid::Access,
    memory: Option<hid::Remembered>,
    state: Option<hid::Status>,
    selected: Option<String>,
    confirm: Option<(String, Vec<String>, bool)>,
    checked: Option<Instant>,
    first: usize,
}

const AMBER: u32 = 0xffbd70;
const OK: u32 = 0x88d89c;

// A paused session still owns its device. Release is separately available to
// both managed states even if a subsequent driver probe fails.
fn primary(
    compat: bool,
    ready: bool,
    apps: bool,
    selected: Option<(bool, bool)>,
) -> (&'static str, &'static str) {
    match selected {
        Some((true, false)) if ready && !compat => ("暂停限制", "accesspause"),
        Some((false, true)) if ready && !compat => ("恢复限制", "accessresume"),
        Some((false, false)) if ready && apps => ("启用访问限制", "shield"),
        _ => ("启用访问限制", ""),
    }
}

// The legacy backend has a single shared list. Keep its restore button visible
// even if the physical controller disconnects or a readback reports a conflict.
fn compat_owner(s: &hid::Status) -> Option<usize> {
    if !s.compat {
        return None;
    }
    s.devices.iter().position(|d| d.restricted || d.paused)
}

fn needs_recovery(s: &hid::Status) -> bool {
    s.compat && s.pending && compat_owner(s).is_none()
}

fn normal_launch(args: impl Iterator<Item = std::ffi::OsString>) -> bool {
    args.into_iter()
        .all(|a| a == "--engine" || a == "--studio-relay")
}

impl Panel {
    pub(super) fn startup(&mut self, u: &Studio) {
        if !normal_launch(std::env::args_os().skip(1)) {
            return;
        }
        match hid::Remembered::load() {
            Ok(prefs) => self.memory = Some(prefs),
            Err(e) => notify(u, -1, format!("无法读取手柄访问偏好 · {e}")),
        }
        if self.waiting() {
            self.refresh();
            self.replay(u);
        }
    }

    pub(super) fn waiting(&self) -> bool {
        self.memory.as_ref().is_some_and(hid::Remembered::waiting)
    }

    pub(super) fn poll(&mut self, u: &Studio) {
        if u.get_page() != 1 && !self.memory.as_ref().is_some_and(hid::Remembered::connected) {
            self.checked = Some(Instant::now());
            return;
        }
        self.refresh();
        if self.waiting() {
            self.replay(u);
        }
    }

    fn replay(&mut self, u: &Studio) {
        let (Some(prefs), Some(status)) = (&mut self.memory, &self.state) else {
            return;
        };
        let result = prefs.replay(status, |id, apps, compat| {
            self.session.enable(id, apps, compat)
        });
        if result.as_ref().is_ok_and(|ids| ids.is_empty()) {
            return;
        }
        self.refresh();
        match result.and_then(|ids| {
            for id in &ids {
                self.verify_state(id, true)?;
            }
            Ok(ids.len())
        }) {
            Ok(n) => notify(u, 1, format!("已为 {n} 只记住的实体手柄恢复访问限制")),
            Err(e) => notify(u, -1, format!("未能自动启用手柄限制 · {e}")),
        }
    }

    fn remember(&mut self, id: &str, compat: bool) -> Result<(), String> {
        if let Some(memory) = &mut self.memory {
            memory
                .remember(id, compat)
                .map_err(|e| format!("本次限制已启用，但下次启动偏好未更新。{e}"))?;
        }
        Ok(())
    }

    fn forget(&mut self, id: Option<&str>) -> Result<(), String> {
        if let Some(memory) = &mut self.memory {
            memory
                .forget(id)
                .map_err(|e| format!("下次启动仍可能自动启用限制。{e}"))?;
        }
        Ok(())
    }

    pub(super) fn release_all(&mut self) -> Result<(), String> {
        // Closing Studio releases live handles / restores shared driver state.
        // Only an explicit UI disable or pause removes the saved choice.
        let result = self.session.release_all();
        if result.is_err() {
            self.refresh();
        }
        result
    }

    fn selection(&self) -> Option<usize> {
        let id = self.selected.as_ref()?;
        self.state
            .as_ref()?
            .devices
            .iter()
            .position(|d| &d.id == id)
    }

    pub(super) fn device_name(&self) -> Option<&str> {
        self.state
            .as_ref()?
            .devices
            .get(self.selection().unwrap_or(0))
            .map(|p| p.name.as_str())
    }

    pub(super) fn refresh(&mut self) {
        let s = hid::Status::capture(&mut self.session);
        self.first = self.first.min(s.devices.len().saturating_sub(1));
        if let Some(i) = compat_owner(&s) {
            self.selected = Some(s.devices[i].id.clone());
        }
        self.state = Some(s);
        if self.selection().is_none() {
            self.selected = None;
        }
        self.confirm = None;
        self.checked = Some(Instant::now());
    }

    fn verify_state(&self, id: &str, active: bool) -> Result<(), String> {
        let state = self.state.as_ref().ok_or("请重新检测手柄")?;
        state.current.as_ref().map_err(Clone::clone)?;
        if !state
            .devices
            .iter()
            .any(|d| d.id == id && d.restricted == active && d.paused != active)
        {
            return Err("未能确认该手柄的访问状态，请重新检测".into());
        }
        Ok(())
    }

    pub(super) fn update_due(&self) -> bool {
        self.checked.is_none_or(|t| t.elapsed().as_secs() >= 3)
    }

    fn capacity(h: i32) -> usize {
        ((h - 423) / 62).max(1) as usize
    }

    pub(super) fn scroll(&mut self, h: i32, dy: i32) {
        let n = self.state.as_ref().map_or(0, |s| s.devices.len());
        let max = n.saturating_sub(Self::capacity(h)) as i32;
        self.first = (self.first.min(max as usize) as i32 + dy).clamp(0, max) as usize;
    }

    pub(super) fn draw(&self, f: &mut Frame) {
        let (x, w, h) = (209, f.w - 230, f.h);
        f.text(x, 57, w - 120, 32, "实体手柄访问", 20, WHITE).bold = true;
        f.btn(x + w - 89, 66, 89, 31, "重新检测", "accessrefresh", KEY);
        let Some(s) = &self.state else { return };
        let count = self.memory.as_ref().map_or(0, hid::Remembered::count);
        if count > 0 {
            f.btn(
                x + w - 281,
                66,
                180,
                31,
                format!("取消下次自动启用 · {count}"),
                "accessforget",
                KEY,
            )
            .font = 12;
        }
        let owner = compat_owner(s);
        let recovery = needs_recovery(s);
        f.text(
            x,
            91,
            w - 297,
            21,
            if s.compat {
                "兼容模式一次只管理一只手柄。退出时恢复全局设置，下次启动按记忆重新启用。"
            } else {
                "启用后记住这只实体手柄。退出时释放，下次启动自动启用。暂停或释放可取消记忆。"
            },
            12,
            DIM,
        );
        let ready = s.current.is_ok() && !recovery;
        let selected = self.selection();
        let n = s.devices.len();
        let managed = s
            .devices
            .iter()
            .filter(|d| d.restricted || d.paused)
            .count();
        f.boxy(x, 124, w, 52, SURF);
        f.dot(x + 15, 147, if ready { GREEN } else { AMBER });
        f.text(
            x + 30,
            127,
            w - 50,
            23,
            if recovery {
                "HidHide 兼容模式   ·   上次会话的系统设置待恢复".into()
            } else if s.compat && !ready {
                "HidHide 兼容模式   ·   访问限制需要检查，映射和 USB/IP 输出仍可使用".into()
            } else if s.compat {
                format!("HidHide 兼容模式   ·   共用全局名单   ·   已管理 {managed} / 1 只手柄")
            } else if ready {
                format!("Gamepad HidHide v2 已连接   ·   本程序管理 {managed} 只手柄")
            } else {
                "Gamepad HidHide v2 未就绪   ·   访问限制不可用，仍可编辑映射和使用 USB/IP 输出"
                    .into()
            },
            13,
            if ready { OK } else { AMBER },
        )
        .bold = true;
        let note = s
            .current
            .as_ref()
            .err()
            .map(String::as_str)
            .unwrap_or(if s.compat {
                "兼容模式不提供暂停。恢复全局设置后才可选择其他手柄。"
            } else {
                "仅显示本程序管理的状态。其他程序占用的设备无法重复启用。"
            });
        f.text(x + 30, 149, w - 50, 21, note, 12, DIM);

        let rw = (w * 38 / 100).clamp(340, 470);
        let lw = w - rw - 14;
        let rx = x + lw + 14;
        let height = h - 372;
        f.boxy(x, 188, lw, height, SURF);
        f.boxy(x, 188, lw, 42, ROW);
        f.text(
            x + 16,
            188,
            lw - 105,
            42,
            format!("实体手柄   ·   {n}"),
            13,
            WHITE,
        )
        .bold = true;
        let cap = Self::capacity(h);
        let first = self.first.min(n.saturating_sub(cap));
        if first > 0 {
            f.btn(x + lw - 78, 196, 29, 25, "↑", "accessprev", KEY);
        }
        if first + cap < n {
            f.btn(x + lw - 43, 196, 29, 25, "↓", "accessnext", KEY);
        }
        if n == 0 {
            let y = 188 + height / 2;
            f.icon(x, y - 41, lw, 38, "\u{e7fc}", "", MUTED).font = 30;
            f.text(x, y, lw, 28, "未检测到可管理的实体手柄", 14, INK)
                .align = 1;
            f.text(
                x,
                y + 30,
                lw,
                23,
                "请通过 USB 或蓝牙连接手柄，列表会自动刷新。",
                12,
                DIM,
            )
            .align = 1;
        }
        for (i, d) in s.devices.iter().enumerate().skip(first).take(cap) {
            let y = 236 + 62 * (i - first) as i32;
            let chosen = selected == Some(i);
            let row = f.btn(
                x + 6,
                y,
                lw - 12,
                57,
                "",
                if owner.is_some() || recovery {
                    String::new()
                } else {
                    format!("accesspad:{i}")
                },
                if chosen { 0x1d3549 } else { BASE },
            );
            row.edge = col(if chosen { BLUE } else { EDGE });
            f.icon(
                x + 12,
                y,
                36,
                57,
                "\u{e7fc}",
                "",
                if chosen { CYAN } else { DIM },
            )
            .font = 21;
            f.text(
                x + 52,
                y + 4,
                lw - 164,
                25,
                &d.name,
                14,
                if chosen { WHITE } else { INK },
            )
            .bold = true;
            f.text(x + 52, y + 29, lw - 68, 21, &d.detail, 11, DIM);
            let remembered = self.memory.as_ref().is_some_and(|m| m.contains(&d.id));
            let (status, color) = if owner == Some(i) && !ready {
                ("待恢复", AMBER)
            } else if d.restricted && remembered {
                ("限制 · 已记住", OK)
            } else if d.restricted {
                ("限制中", OK)
            } else if d.paused {
                ("已暂停", AMBER)
            } else if remembered {
                ("已记住 · 未启用", AMBER)
            } else {
                ("本程序未管理", DIM)
            };
            f.text(x + lw - 110, y + 4, 90, 25, status, 12, color).align = 2;
        }

        f.boxy(rx, 188, rw, height, SURF);
        f.boxy(rx, 188, rw, 42, ROW);
        f.text(
            rx + 16,
            188,
            rw - 118,
            42,
            if s.compat {
                "临时全局允许名单"
            } else {
                "启用时允许访问的应用"
            },
            13,
            WHITE,
        )
        .bold = true;
        if s.apps.is_ok() {
            f.btn(rx + rw - 93, 196, 80, 26, "查看路径", "accessrules", KEY)
                .font = 12;
        }
        for (i, (icon, name, role)) in [
            ("\u{e7fc}", "Steam", "读取实体手柄并应用 Steam Input 映射"),
            (
                "\u{e713}",
                crate::PRODUCT_NAME,
                "检测实体按键并显示输入状态",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 238 + i as i32 * 59;
            f.boxy(rx + 14, y + 6, 37, 37, KEY);
            f.icon(rx + 14, y + 6, 37, 37, icon, "", CYAN).font = 19;
            f.text(rx + 63, y, rw - 76, 24, name, 14, WHITE).bold = true;
            f.text(rx + 63, y + 23, rw - 76, 21, role, 12, DIM);
        }
        f.tile(rx + 16, 359, rw - 32, 1, EDGE);
        f.text(rx + 16, 372, rw - 32, 22, "会话说明", 12, INK).bold = true;
        let notes = if s.compat {
            [
                "仅在设备和应用名单均为空时启用。",
                "临时设置全局名单、启用过滤并关闭反向模式。",
                "已有连接可能需要重启对应应用。",
                "点击恢复原设置会取消该手柄的记忆。",
            ]
        } else {
            [
                "启用后限制其他应用新打开该实体手柄。",
                "已打开的连接可能需要重启对应应用。",
                "暂停会保留管理权，释放会结束本次管理。",
                "虚拟手柄、键盘和鼠标不受影响。",
            ]
        };
        for (i, desc) in notes.iter().enumerate() {
            f.text(rx + 16, 398 + i as i32 * 23, rw - 32, 22, desc, 12, DIM);
        }
        if let Err(e) = &s.apps {
            f.text(rx + 16, 495, rw - 32, 24, e, 12, AMBER);
        }

        let y = h - 168;
        f.boxy(x, y, w, 118, SURF);
        if recovery {
            f.text(
                x + 20,
                y + 20,
                w - 205,
                30,
                "上次使用的全局设置尚未恢复",
                16,
                AMBER,
            )
            .bold = true;
            f.text(
                x + 20,
                y + 57,
                w - 205,
                26,
                "恢复完成前不能启用新限制。无需连接手柄，可在此检查并恢复。",
                12,
                DIM,
            );
            f.btn(
                x + w - 166,
                y + 40,
                146,
                37,
                "检查并恢复…",
                "accessrecover",
                BLUE,
            );
            return;
        }
        let d = selected.map(|i| &s.devices[i]);
        let managed = d.is_some_and(|d| d.restricted || d.paused);
        let (label, action) = primary(
            s.compat,
            ready,
            s.apps.is_ok(),
            d.map(|d| (d.restricted, d.paused)),
        );
        f.text(x + 20, y + 10, w - 314, 22, "当前选择", 12, DIM);
        f.text(
            x + 20,
            y + 34,
            w - 314,
            30,
            d.map_or("请选择一只实体手柄", |d| d.name.as_str()),
            16,
            WHITE,
        )
        .bold = true;
        let detail = match d {
            _ if owner.is_some() => "恢复原设置将取消记忆。直接退出会恢复全局设置并保留记忆。",
            Some(d) if d.restricted => "正在限制访问。可暂停限制，或释放这只手柄。",
            Some(d) if d.paused => "已暂停限制。恢复后继续使用原有应用名单。",
            _ if !ready => "请检查上方驱动状态。组件管理仅安装 USB/IP。",
            _ if s.apps.is_err() => "无法确认应用路径，请检查 Steam 安装位置后重新检测。",
            None if s.compat => "选择手柄后可查看并确认将要临时修改的全局设置。",
            None => "仅对选中的手柄启用访问限制。其他手柄保持原状。",
            Some(d) => &d.detail,
        };
        f.text(x + 20, y + 69, w - 314, 26, detail, 12, DIM);
        if managed {
            f.btn(
                x + w - if s.compat { 149 } else { 258 },
                y + 40,
                if s.compat { 130 } else { 97 },
                37,
                if s.compat {
                    "恢复原设置"
                } else {
                    "释放手柄"
                },
                "accessrelease",
                KEY,
            );
        }
        if !action.is_empty() {
            f.btn(x + w - 149, y + 40, 130, 37, label, action, BLUE);
        } else if !managed {
            f.btn(
                x + w - 149,
                y + 40,
                130,
                37,
                if ready {
                    label
                } else {
                    "访问限制不可用"
                },
                "",
                ROW,
            )
            .ink = col(MUTED);
        }
    }

    pub(super) fn overlay(&self, f: &mut Frame, kind: &str) {
        let Some(s) = &self.state else { return };
        if kind == "accessrecoverconfirm" {
            let (x, y) = f.dialog(624, 238, "恢复上次会话的 HidHide 全局设置");
            f.text(
                x + 20,
                y + 55,
                584,
                24,
                "将核对上次兼容模式的恢复记录和驱动当前设置。",
                14,
                INK,
            );
            f.text(
                x + 20,
                y + 85,
                584,
                24,
                "确认一致后，恢复原来的设备名单、应用名单、过滤开关和反向模式。",
                13,
                INK,
            );
            f.text(
                x + 20,
                y + 115,
                584,
                24,
                "如果其他程序改动了设置，将停止恢复，避免覆盖新规则。",
                13,
                AMBER,
            );
            f.btn(x + 380, y + 180, 90, 34, "取消", "dismiss", KEY);
            f.btn(x + 482, y + 180, 122, 34, "确认恢复", "accessrestore", BLUE);
            return;
        }
        let Ok(apps) = &s.apps else { return };
        let confirm = kind == "accessconfirm";
        let width = (f.w - 130).min(940);
        let extra = if s.compat { 54 } else { 0 };
        let (x, y) = f.dialog(
            width,
            340 + extra,
            if s.compat && confirm {
                "确认临时更改 HidHide 全局设置"
            } else if s.compat {
                "HidHide 兼容模式的临时全局允许名单"
            } else if confirm {
                "确认启用访问限制"
            } else {
                "启用时允许访问的应用"
            },
        );
        let device = self.selection().map(|i| &s.devices[i]);
        if confirm && let Some(d) = device {
            f.text(
                x + 20,
                y + 51,
                width - 40,
                24,
                format!("{}   ·   {}", d.name, d.detail),
                14,
                CYAN,
            )
            .bold = true;
        } else {
            f.text(
                x + 20,
                y + 51,
                width - 40,
                24,
                if s.compat {
                    "以下两个应用将临时加入 HidHide 全局允许名单。"
                } else {
                    "以下路径用于新启用的手柄。已启用的手柄将继续使用各自的应用名单。"
                },
                13,
                DIM,
            );
        }
        for (i, app) in apps.iter().enumerate().take(2) {
            let dy = y + 86 + i as i32 * 66;
            f.boxy(x + 19, dy, width - 38, 58, SURF);
            f.text(
                x + 31,
                dy + 3,
                width - 65,
                24,
                if i == 0 { "Steam" } else { crate::PRODUCT_NAME },
                13,
                WHITE,
            )
            .bold = true;
            f.text(x + 31, dy + 27, width - 65, 24, app, 12, DIM);
        }
        if s.compat {
            for (i,line) in [
                "仅当设备名单和应用名单均为空时才能启用。兼容模式一次只能管理一只实体手柄。",
                "将临时写入系统共用的设备和应用名单，开启过滤。如果已启用反向模式，也会暂时将其关闭。",
                "其他应用新打开此手柄时会受限。已打开的连接可能需要重启对应应用。",
                "退出时还原全局设置，下次启动按记忆自动启用。点击「恢复原设置」可取消该手柄的记忆。",
            ].iter().enumerate(){
                f.text(x+20,y+224+i as i32*26,width-40,24,line,13,if i==1 || i==3 {AMBER}else{INK});
            }
        } else {
            f.text(
                x + 20,
                y + 226,
                width - 40,
                22,
                "启用后，仅允许以上应用新打开所选实体手柄。已打开的连接不受影响。",
                13,
                INK,
            );
            f.text(
                x + 20,
                y + 251,
                width - 40,
                22,
                "退出时释放限制，下次启动自动为已记住的实体手柄启用。暂停或释放可取消该手柄的记忆。",
                12,
                DIM,
            );
        }
        let buttons = y + 288 + extra;
        if confirm {
            f.btn(x + width - 244, buttons, 90, 34, "取消", "dismiss", KEY);
            f.btn(
                x + width - 142,
                buttons,
                122,
                34,
                if s.compat {
                    "确认临时更改"
                } else {
                    "确认启用"
                },
                "accesscommit",
                BLUE,
            );
        } else {
            f.btn(x + width - 122, buttons, 102, 34, "关闭", "dismiss", KEY);
        }
    }

    pub(super) fn process(
        &mut self,
        u: &Studio,
        k: &str,
        j: usize,
        old: &str,
        menu: &mut String,
    ) -> Result<(), String> {
        match k {
            "accessforget" => {
                self.forget(None)?;
                notify(u, 1, "已取消所有手柄下次自动启用，当前限制保持不变");
            }
            "accessrefresh" => self.refresh(),
            "accessprev" | "accessnext" => {
                self.scroll(u.get_frame_h(), if k == "accessprev" { -1 } else { 1 })
            }
            "accesspad" => {
                self.confirm = None;
                if let Some(s) = &self.state
                    && !s.pending
                    && compat_owner(s).is_none()
                    && let Some(d) = s.devices.get(j)
                {
                    self.selected = (self.selected.as_ref() != Some(&d.id)).then(|| d.id.clone());
                }
            }
            "accessrules" if self.state.as_ref().is_some_and(|s| s.apps.is_ok()) => {
                *menu = "accessrules".into()
            }
            "accessrecover" if self.state.as_ref().is_some_and(needs_recovery) => {
                self.confirm = None;
                *menu = "accessrecoverconfirm".into()
            }
            "accessrestore" if old == "accessrecoverconfirm" => {
                self.refresh();
                if !self.state.as_ref().is_some_and(needs_recovery) {
                    return Err("恢复记录或驱动已变化，请重新检查".into());
                }
                let result = self.session.recover();
                self.refresh();
                result?;
                if self.state.as_ref().is_some_and(|s| s.pending) {
                    return Err("原设置尚未确认恢复，请检查驱动状态".into());
                }
                notify(u, 1, "已恢复上次会话前的 HidHide 设置");
            }
            "shield" => {
                let i = self.selection().ok_or("请选择一只实体手柄")?;
                let s = self.state.as_ref().ok_or("请重新检测手柄")?;
                let d = &s.devices[i];
                s.current.as_ref().map_err(Clone::clone)?;
                let apps = s.apps.as_ref().map_err(Clone::clone)?;
                if s.pending || compat_owner(s).is_some() {
                    return Err("请先恢复 HidHide 原设置".into());
                }
                if d.restricted || d.paused {
                    return Err("该手柄已由本程序管理".into());
                }
                self.confirm = Some((d.id.clone(), apps.clone(), s.compat));
                *menu = "accessconfirm".into();
            }
            "accesscommit" if old == "accessconfirm" => {
                let (id, apps, compat) = self.confirm.take().ok_or("请重新选择手柄")?;
                self.refresh();
                if self.selected.as_ref() != Some(&id)
                    || !self.state.as_ref().is_some_and(|s| {
                        s.compat == compat
                            && !s.pending
                            && compat_owner(s).is_none()
                            && s.current.is_ok()
                            && s.apps.as_ref().ok() == Some(&apps)
                    })
                {
                    return Err("手柄、驱动或应用路径已变化，请重新确认".into());
                }
                let result = self.session.enable(&id, &apps, compat);
                self.refresh();
                result?;
                self.verify_state(&id, true)?;
                self.remember(&id, compat)?;
                notify(u, 1, "已启用所选手柄的访问限制");
            }
            "accesspause" | "accessresume" | "accessrelease" => {
                let compat = self.state.as_ref().is_some_and(|s| s.compat);
                if compat && k != "accessrelease" {
                    return Err("兼容模式仅支持恢复原设置".into());
                }
                let selected = self.selected.clone().ok_or("请选择一只实体手柄")?;
                let id = selected.as_str();
                let (result, message) = match k {
                    "accessrelease" if compat => {
                        (self.session.release(id), "已恢复 HidHide 全局设置")
                    }
                    "accessrelease" => (self.session.release(id), "已释放所选手柄"),
                    "accesspause" => (
                        self.session.set_active(id, false),
                        "已暂停所选手柄的访问限制",
                    ),
                    _ => (
                        self.session.set_active(id, true),
                        "已恢复所选手柄的访问限制",
                    ),
                };
                self.refresh();
                // A user asking to disable must not re-arm a stale preference,
                // even if a disconnected device or a conflicting rule blocked release.
                let cancelled = if k != "accessresume" {
                    self.forget(Some(id))
                } else {
                    Ok(())
                };
                result?;
                cancelled?;
                if k != "accessrelease" {
                    self.verify_state(id, k == "accessresume")?;
                }
                if k == "accessresume" {
                    self.remember(id, compat)?;
                }
                notify(u, 1, message);
            }
            _ => (),
        }
        Ok(())
    }
}

#[test]
fn only_regular_launches_can_recall_access() {
    let allowed = |args: &[&str]| normal_launch(args.iter().copied().map(std::ffi::OsString::from));
    assert!(allowed(&[]));
    assert!(allowed(&["--engine", "--studio-relay"]));
    for mode in [
        "--qa-cycle",
        "--probe",
        "--smoke",
        "--holdtest",
        "--check-motion",
        "layout.vdf",
    ] {
        assert!(!allowed(&[mode]));
        assert!(!allowed(&["--studio-relay", mode]));
    }
}

#[test]
fn access_requires_a_selected_device_and_working_driver() {
    for compat in [false, true] {
        assert_eq!(primary(compat, true, true, None).1, "");
        assert_eq!(primary(compat, false, true, Some((false, false))).1, "");
        assert_eq!(primary(compat, true, false, Some((false, false))).1, "");
        assert_eq!(
            primary(compat, true, true, Some((false, false))).1,
            "shield"
        );
    }
    assert_eq!(
        primary(false, true, false, Some((true, false))).1,
        "accesspause"
    );
    assert_eq!(
        primary(false, true, false, Some((false, true))).1,
        "accessresume"
    );
    assert_eq!(primary(true, true, true, Some((true, false))).1, "");
    assert_eq!(primary(true, true, true, Some((false, true))).1, "");
}

#[test]
fn recovery_confirmation_is_available_without_a_controller_or_driver() {
    let mut panel = Panel::default();
    panel.state = Some(hid::Status {
        compat: true,
        pending: true,
        devices: vec![],
        current: Err("blocked".into()),
        apps: Err("unavailable".into()),
    });
    let mut frame = Frame {
        w: 1120,
        h: 720,
        ..Frame::default()
    };
    panel.draw(&mut frame);
    assert!(frame.v.iter().any(|t| t.action == "accessrecover"));
    assert!(
        !frame
            .v
            .iter()
            .any(|t| t.action == "shield" || t.action == "accessrestore")
    );
    panel.overlay(&mut frame, "accessrecoverconfirm");
    assert!(frame.v.iter().any(|t| t.action == "accessrestore"));
}

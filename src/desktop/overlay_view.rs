use super::*;

impl Frame {
    fn menu_shield(&mut self) {
        let hit = self.tile(0, 0, self.w, self.h, 0);
        hit.kind = 19;
        hit.action = "dismiss".into();
    }
}

impl Desk {
    pub(super) fn overlays(&self, f: &mut Frame, u: &Studio, p: &Profile) {
        if u.get_timeline() {
            self.macro_view(f, u, &self.timeline.borrow(), p);
        } else if self.right_commands(u) {
            self.mapping_panel(f, u, p, Self::side_panel);
            return;
        }
        match self.popup.as_str() {
            // Keep the transparent outside-click surface in the same
            // model slot. Adding it on every menu would dirty the full scene.
            "" if self.edit.is_empty() && !self.ms_calib_open => f.menu_shield(),
            "" => {}
            "help" => self.guide_view(f, u),
            "lastissue" => {
                let (x,y)=f.dialog(710,318,"上次错误");
                f.text(x+22,y+42,665,44,"保留最近一次错误，当前状态请查看对应页面。关闭此窗口仍可再次查看。",13,DIM).kind=21;
                f.boxy(x+20,y+91,670,149,ROW);
                f.text(x+36,y+96,639,138,u.get_last_issue(),14,INK).kind=21;
                f.btn(x+20,y+260,152,35,"复制错误详情","copyinfo:issue",KEY);
                f.btn(x+180,y+260,152,35,"清除此条记录","clearissue",ROW);
                f.btn(x+536,y+260,154,35,"返回","dismiss",BLUE);
            }
            "duplicatehelp" => {
                let (x, y) = f.dialog(716, 374, "排查重复输入");
                for (i, (title, note)) in [
                    ("先检查是否真的重复", "只连接一只手柄，按一次方向键。列表里出现多个接口并不代表游戏收到了两次输入。"),
                    ("先用直接访问", "暂时关闭其他映射工具。若仍然按一次跳两格，请检查游戏是否同时读取实体和虚拟手柄。"),
                    ("确认重复后再选择屏蔽", "HidHide 对未获准访问的程序隐藏实体手柄。GIH 会更换有线手柄驱动，切换时请保持连接。"),
                    ("恢复直接访问", "返回手柄访问页，选择「恢复直接访问」并重新检测。若恢复未确认，请保持连接并重试。"),
                ].into_iter().enumerate() {
                    let y = y + 47 + i as i32 * 68;
                    f.text(x + 20, y, 676, 22, title, 14, CYAN).bold = true;
                    f.text(x + 20, y + 22, 676, 42, note, 13, INK).kind = 21;
                }
                f.btn(x + 438, y + 325, 120, 32, "关闭", "dismiss", KEY);
                f.btn(x + 566, y + 325, 130, 32, "重新检测", "accessrefresh", BLUE);
            }
            "details" | "syncinfo" => self.layout_details(f, u),
            "themes" => Theme::picker(u, f),
            "newlayout" => self.templates.draw(f),
            "associations" => self.draw_associations(f),
            "customgames" => {
                let size = game_panel::PAGE_SIZE;
                let count = self.custom_games.len();
                let start = self.custom_first.min(count.saturating_sub(size));
                let end = (start + size).min(count);
                let (x, y) = f.dialog(824, 554, "管理游戏");
                f.text(x + 20, y + 45, 580, 32, "全局模式下生效 · 点击游戏查看完整路径", 12, DIM);
                f.btn(x + 630, y + 43, 174, 32, "添加自定义游戏", "gameadd", BLUE);
                f.boxy(x + 20, y + 88, 784, 406, BASE);
                if count == 0 {
                    f.text(x + 40, y + 272, 744, 36, "尚未添加自定义游戏", 15, DIM).align = 1;
                }
                for (row, path) in self.custom_games[start..end].iter().enumerate() {
                    let i = start + row;
                    let top = y + 88 + row as i32 * 58;
                    let name = Path::new(path).file_name().and_then(|s| s.to_str()).unwrap_or(path);
                    let tile = f.boxy(x + 20, top, 774, 56, SURF);
                    tile.action = format!("gamepath:{i}").into();
                    let title = f.text(x + 34, top + 5, 516, 22, name, 14, WHITE);
                    title.bold = true;
                    title.verbatim = true;
                    title.action = format!("gamepath:{i}").into();
                    let line = f.text(x + 34, top + 27, 516, 22, path, 12, DIM);
                    line.verbatim = true;
                    line.action = format!("gamepath:{i}").into();
                    f.btn(x + 561, top + 12, 128, 32, "关联布局", format!("links:{i}"), KEY);
                    f.btn(x + 697, top + 12, 82, 32, "移除", format!("gameremove:{i}"), KEY).ink = col(0xff8978);
                }
                if count > size {
                    let h = (406 * size / count).max(18);
                    let top = start * (406 - h) / (count - size);
                    f.boxy(x + 798, y + 88 + top as i32, 5, h as i32, CYAN).radius = 2;
                }
                let range = if count == 0 { "0 / 0".to_owned() } else { format!("{}–{} / {}", start + 1, end, count) };
                f.text(x + 20, y + 506, 260, 32, range, 13, CYAN);
                f.btn(x + 300, y + 506, 104, 32, "上一页", if start > 0 { "gameprev" } else { "block" }, if start > 0 { KEY } else { SURF });
                f.btn(x + 412, y + 506, 104, 32, "下一页", if end < count { "gamenext" } else { "block" }, if end < count { KEY } else { SURF });
                f.btn(x + 690, y + 506, 114, 32, "关闭", "dismiss", KEY);
            }
            "confirmremove" => {
                if let Some(item) = &self.removal {
                    let (x,y,h)=match item {
                        Removal::File { plan, snapshot } => {
                            let h=200;
                            let title=if snapshot.is_some() {"从快照删除此文件？"} else {"删除此布局文件？"};
                            let (x,y)=f.dialog(520,h,title);
                            let path = &plan.entries[0].0;
                            let folder=path.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy();
                            f.text(x+20,y+47,480,22,folder,13,INK);
                            f.text(x+20,y+73,480,25,path.file_name().unwrap_or_default().to_string_lossy(),14,CYAN).bold=true;
                            let hint=if snapshot.is_some() {"只删除所选快照副本，当前布局不受影响。"}else{"只删除选中的 VDF。可在「已删除备份」中恢复。Steam 云可能重新下载文件。"};
                            f.text(x+20,y+h-94,480,24,hint,12,DIM);
                            (x,y,h)
                        }
                        Removal::Set { name, .. } => {
                            let (x,y)=f.dialog(484,206,"删除此操作集？");
                            f.text(x+19,y+48,446,26,name.clone(),15,CYAN).bold=true;
                            f.text(x+19,y+82,446,22,"指向此操作集的切换指令和光标规则将一并清除。",13,INK);
                            f.text(x+19,y+107,446,22,"其他操作集将保留原编号。按 Ctrl+Z 可撤销。",12,DIM);
                            (x,y,206)
                        }
                    };
                    let offset=if matches!(item,Removal::File{..}){36}else{0};
                    f.btn(x+224+offset,y+h-51,112,32,"取消","dismiss",KEY);
                    f.btn(x+346+offset,y+h-51,119,32,"确认删除","confirmdelete",0xba4334);
                }
            }
            "props" | "group" => self.drawer(f, u, p),
            "picker" => {}
            "shift" => self.shifts.draw(f,u,p),
            "overview" => {
                if let Some(view) = &self.summary { view.draw(f,u); }
            }
            "layoutedit" => {
                if let Some(editor)=&self.layout { editor.draw(f, u, p); }
            }
            requested => {
                let cascade_parent = match requested {
                    "qlink" => Some("qbehavior"),
                    "linked" | "linkadd" | "linkremove" if u.get_panel_app()!=-1 => Some("files"),
                    _ => None,
                };
                let cascade = cascade_parent.is_some();
                let mut anchor:Option<(i32,i32,i32)>=None;
                for kind in [cascade_parent, Some(requested)].into_iter().flatten() {
                let parent=cascade_parent==Some(kind);
                let mut scroll=if parent {self.group_scroll} else {self.menu_scroll};
                let mut entries = Vec::new();
                let mut add = |s: &str, id: &str| entries.push((s.to_owned(), id.to_owned()));
                let mut x = self.menu_xy.0;
                let mut y = self.menu_xy.1;
                let mut width = 227;
                match kind {
                    "panelscope" => {
                        width = 205;
                        for (i, name) in game_panel::SCOPES.iter().enumerate() {
                            add(name, &format!("scopechoice:{i}"));
                        }
                    }
                    "languages" => {
                        width=230;
                        entries=crate::i18n::menu();
                    }
                    "psmodels" => {
                        x -= 31;
                        width = 202;
                        ps_model::options(&mut add);
                    }
                    "nsmodels" => {
                        x -= 31;
                        width = 228;
                        ps_model::ns_options(&mut add);
                    }
                    "files" | "linked" | "linkadd" | "linkremove" => {
                        width=411;
                        entries=self.layout_page(u,kind,scroll,((f.h-140)/30) as usize,parent);
                        scroll=0;
                    }
                    "mode" => {
                        add("全局模式", "global");
                        add("Steam 游戏模式", "game");
                        if !self.running_games.is_empty() {
                            width = 411;
                            let current = if u.get_game_mode() { u.get_layout_game_id() } else { 0 };
                            game_menu_rows(&self.running_games, current, &mut add);
                        }
                    }
                    "sets" | "fromset" => {
                        let limit = p.sets.len();
                        for (i, n) in u.get_sets().iter().take(limit).enumerate() {
                            if kind == "fromset" && i == u.get_set_index() as usize
                            {
                                continue;
                            }
                            let id = match kind {
                                "fromset" => format!("copyfrom:{i}"),
                                _ => format!("set:{i}"),
                            };
                            let n=crate::i18n::set_title(n.as_str());
                            if kind == "sets" {
                                add(&format!("{n}  ·  #{}", p.sets[i].id), &id)
                            } else {
                                add(&n, &id)
                            }
                        }
                        if kind == "sets" {
                            width = 209;
                            add(
                                &format!(
                                    "操作集  ·  {}  ·  #{}",
                                    p.sets[u.get_set_index() as usize].title,
                                    p.sets[u.get_set_index() as usize].id
                                ),
                                "setmenu",
                            );
                            for (s, id) in [
                                ("重命名操作集", "rename"),
                                ("新建空白操作集", "newset"),
                                ("复制为新操作集", "cloneset"),
                                ("从其他操作集复制到此操作集", "fromset"),
                                ("重置为默认手柄", "resetpad"),
                                ("重置为标准fps手柄", "resetfps"),
                                ("清空操作集映射", "clearset"),
                                if p.sets[u.get_set_index() as usize].id != "0" && p.sets.len() > 1
                                {
                                    ("删除当前操作集…", "delset")
                                } else if p.sets.len() > 1 {
                                    ("选择要删除的操作集…", "pickdelete")
                                } else {
                                    ("默认操作集不可删除", "dismiss")
                                },
                            ] {
                                add(s, id);
                            }
                        }
                    }
                    "setmenu" => {
                        width = 236;
                        let index = self.context_set.unwrap_or(u.get_set_index() as usize);
                        if let Some(set) = p.sets.get(index) {
                            add(&format!("操作集  ·  {}", set.title), "dismiss");
                            for (s, id) in [
                                ("重命名操作集", "rename"),
                                ("新建空白操作集", "newset"),
                                ("复制为新操作集", "cloneset"),
                                ("从其他操作集复制到此操作集", "fromset"),
                                ("重置为默认手柄", "resetpad"),
                                ("重置为标准fps手柄", "resetfps"),
                                ("清空操作集映射", "clearset"),
                            ] {
                                add(s, &format!("{id}:{index}"));
                            }
                            if set.id == "0" || p.sets.len() < 2 {
                                add("默认操作集不可删除", "dismiss");
                            } else {
                                add("删除此操作集…", &format!("delset:{index}"));
                            }
                        }
                    }
                    "pickdelete" => {
                        for (index, set) in p.sets.iter().enumerate().filter(|(_, set)| {
                            set.id != "0" && p.layer.as_deref() != Some(set.id.as_str())
                        }) {
                            add(
                                &format!("删除「{}」…", set.title),
                                &format!("delset:{index}"),
                            );
                        }
                    }
                    "gyroopts" => {
                        for (n, l) in ["关闭", "陀螺仪转鼠标", "转摇杆视角", "转视角", "鼠标区域", "转摇杆偏移", "十字键", "方向性滑动"]
                            .iter()
                            .enumerate()
                        {
                            add(l, &format!("gmode:{n}"));
                        }
                    }
                    "qbehavior" | "qdevice" | "qlink" => {
                        width = if kind == "qdevice" { 159 } else { 265 };
                        entries = behavior::options(p, u, &self.group, kind);
                    }
                    "groupmode" => {
                        width = 189;
                        for (j, (_, s)) in advanced::MODES.iter().enumerate() {
                            add(s, &format!("groupvalue:{j}"));
                        }
                    }
                    "vibration" => {
                        width = 124;
                        for (j, s) in group_values("haptic_intensity").iter().enumerate() {
                            add(s, &format!("vibrate:{j}"));
                        }
                    }
                    "option" => {
                        for (j, s) in group_values(&self.option).iter().enumerate() {
                            add(s, &format!("option_to:{j}"));
                        }
                    }
                    "chord" => {
                        let mode = input_mode(u);
                        for j in 0..CHORD.len() {
                            add(modifier_label(mode, j), &format!("modifier:{j}"));
                        }
                    }
                    "actkind" => {
                        for (n, l) in edit::LABELS.iter().enumerate() {
                            add(l, &format!("changeact:{n}"));
                        }
                    }
                    "filemenu" => {
                        width = 274;
                        if let Some(path) = self.copied.and_then(|i| self.layout_path(i).ok()) {
                            add(
                                &path.file_name().unwrap_or_default().to_string_lossy(),
                                "dismiss",
                            );
                            add("应用此布局", "applyfile");
                            add("打开所在目录", "openlayoutdir");
                            add("删除布局…", "trash");
                        }
                    }
                    "snapgames" => {
                        for (i, (_, title, _)) in self.snapshot_groups.iter().enumerate() {
                            add(title, &format!("snapgroup:{i}"));
                        }
                    }
                    "onefile" => {
                        add("只读预览", "readbackup");
                        add("复制", "copysnap");
                        add("粘贴", "pastesnap");
                        add("仅还原此布局", "restoreone");
                        add("打开所在目录", "revealbackup");
                        add("从快照删除此 VDF…", "trash");
                    }
                    "copy" => {
                        add("应用到当前映射", "applyfile");
                        add("仅备份此布局", "backupone");
                        add("复制", "copylive");
                        add("粘贴", "pastelive");
                        add("打开所在目录", "reveal");
                        add("删除布局…", "trash");
                    }
                    "pastelive" => {
                        add("粘贴", "pastelive");
                    }
                    "pastesnap" => {
                        add("粘贴", "pastesnap");
                    }
                    "vmbind" => {
                        for (s, g) in [
                            ("左摇杆", "joystick"),
                            ("右摇杆", "right_joystick"),
                            ("左触控板", "left_trackpad"),
                            ("中触控板（整板）", "center_trackpad"),
                            ("右触控板", "right_trackpad"),
                        ] {
                            add(s, &format!("vmto:{g}"));
                        }
                        for (s,g) in [("十字键","dpad"),("面键","button_diamond"),("陀螺仪","gyro"),("左侧陀螺仪","left_gyro")] {
                            if behavior::compatible(p,g).iter().any(|(i,_)| *i==self.selected_menu) {
                                add(s,&format!("vmto:{g}"));
                            }
                        }
                    }
                    _ => {}
                }
                if !entries.is_empty() {
                    if kind == "setmenu" && self.menu_xy.0 < 1 {
                        x = 524;
                        y = 85;
                    }
                    let n = entries.len().min(((f.h - 140) / 30) as usize);
                    let height = match kind {
                        "sets" => n as i32 * 30 - 1,
                        "setmenu" => n as i32 * 28 + 10,
                        _ => n as i32 * 30 + 8,
                    };
                    let rh = (height - 8) / n as i32;
                    if matches!(
                        kind,
                        "filemenu" | "copy" | "onefile" | "pastelive" | "pastesnap" | "snapgames"
                    ) {
                        (x, y) = context_origin(self.menu_xy, (width, height), (f.w, f.h));
                    } else {
                        x = x.clamp(1, f.w - width - 2);
                        y = y.clamp(1, f.h - height - 2);
                    }
                    if cascade && !parent {
                        let Some((left,top,right))=anchor else {continue};
                        x=if right+width+2<=f.w {right} else {(left-width-3).max(1)};
                        y=(top-4).clamp(1,f.h-height-2);
                    } else {
                        f.menu_shield();
                    }
                    f.boxy(x, y, width, height, SURF).edge = col(0x444b57);
                    for (i, (s, id)) in entries
                        .iter()
                        .skip(((scroll / 30).max(0) as usize).min(entries.len().saturating_sub(n)))
                        .take(n)
                        .enumerate()
                    {
                        let gap = kind == "sets"
                            && i + (self.menu_scroll / 30).max(0) as usize
                                >= entries.len().saturating_sub(9);
                        let top = y + if matches!(kind, "sets" | "setmenu") {
                            let position = if gap {
                                i.saturating_add((self.menu_scroll / 30).max(0) as usize)
                                    .saturating_sub(entries.len() - 9)
                            } else {
                                i
                            };
                            let adjust =
                                if (gap && position > 0) || (kind == "setmenu" && position > 1) {
                                    1
                                } else {
                                    0
                                };
                            5 + i as i32 * 28 + (if gap { 5 } else { 0 }) - adjust
                        } else {
                            4 + i as i32 * rh
                        };
                        if kind == "qbehavior" {
                            if id == "qlink" {
                                if parent { anchor = Some((x, top, x + width + 3)); }
                                let label = if x + width * 2 + 5 <= f.w { s.clone() }
                                    else { "‹  使用现有虚拟菜单".to_owned() };
                                let start = f.v.len();
                                behavior::draw_option(f, x, top, width, rh, &label, id);
                                if parent { f.v[start].bg = col(0x244966); }
                            } else {
                                behavior::draw_option(f, x, top, width, rh, s, id);
                            }
                            continue;
                        }
                        let header = id == "setmenu";
                        if header {
                            f.tile(x + 35, top - 3, width - 40, 1, 0xb3bac1);
                        }
                        let disabled = header
                            || id == "dismiss"
                            || (id == "delset" && p.sets[u.get_set_index() as usize].id == "0")
                            || (id.starts_with("fromset") && u.get_sets().row_count() < 2)
                            || (id == "pastelive" && !self.can_paste_live(u))
                            || (id == "pastesnap" && !self.can_paste_snapshot());
                        let a = f.btn(
                            x + 3,
                            top,
                            width - 6,
                            if matches!(kind, "sets" | "setmenu") {
                                28
                            } else {
                                rh
                            },
                            format!("   {s}"),
                            if disabled { "block" } else { id.as_str() },
                            SURF,
                        );
                        a.align = 0;
                        a.verbatim=id.starts_with("usegroup:") || matches!(kind,"languages"|"snapgames"|"qlink") || (kind=="filemenu" && id=="dismiss")
                            || matches!(id.split(':').next(),Some("set"|"pair"|"copyfrom"|"pickdelete")) && id.contains(':');
                        if parent && id.strip_prefix("gamegroup:").and_then(|v|v.parse::<usize>().ok())
                            .and_then(|i|self.custom_games.get(i)).is_some_and(|p|game_panel::normalized(p)==self.group_exe) {
                            anchor=Some((x,top,x+width+3));
                            a.bg=col(0x213c52);
                            a.ink=col(CYAN);
                        }
                        if (kind=="languages" && s.starts_with('●')) || id == &format!("scopechoice:{}", u.get_panel_scope()) {
                            a.ink=col(CYAN);
                            a.bg=col(0x213c52);
                            a.bold=true;
                        }
                        if matches!(kind, "sets" | "setmenu") {
                            a.font = 13;
                            a.kind = 8;
                        }
                        a.font = 13;
                        if id == "trash" || id.starts_with("delset") || id == "pickdelete" {
                            a.ink = col(0xff8978);
                        }
                        if disabled {
                            a.ink = col(0x58616e);
                        }
                    }
                }
            }
            }
        }
        if self.inline_entry(u) || self.inline_number().is_some() { return; }
        if !self.edit.is_empty() {
            if self.shift_docked() {
                let (x, y) = (f.w - 422, f.h - 162);
                f.tile(x - 12, y - 6, 434, 103, SURF).action = "block".into();
                f.text(x, y, 408, 30, &self.edit, 13, WHITE).verbatim = true;
                f.field(x, y + 36, 246, 36);
                f.btn(x + 253, y + 36, 75, 36, "确定", "ok", BLUE);
                f.btn(x + 334, y + 36, 74, 36, "取消", "cancelentry", KEY);
                return;
            }
            if matches!(
                self.edit_cmd.as_str(),
                "rename" | "newset" | "cloneset" | "addlayer"
            ) {
                let (x, y) = ((f.w - 360) / 2, (f.h - 134) / 2);
                f.tile(0, 0, f.w, f.h, 0x66000000).action = "dismiss".into();
                f.tile(x, y, 360, 134, BASE).action = "block".into();
                f.text(
                    x + 18,
                    y + 8,
                    298,
                    28,
                    if self.edit_cmd == "rename" {
                        "输入新名称"
                    } else {
                        &self.edit
                    },
                    12,
                    DIM,
                );
                f.field(x + 18, y + 38, 324, 38);
                f.btn(x + 221, y + 91, 57, 28, "确定", "ok", BLUE);
                f.btn(x + 288, y + 91, 53, 28, "取消", "cancelentry", KEY);
            } else {
                let buttons = 108;
                let (x, y) = f.dialog(406, buttons + 58, &self.edit);
                f.field(x + 16, y + 48, 374, 36);
                f.btn(x + 16, y + buttons, 181, 34, "确定", "ok", BLUE);
                f.btn(x + 207, y + buttons, 183, 34, "取消", "cancelentry", KEY);
            }
        }
    }
}

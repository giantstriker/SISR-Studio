use super::*;

impl Desk {
    pub(super) fn overlays(&self, f: &mut Frame, u: &Studio, p: &Profile) {
        if u.get_timeline() {
            self.macro_view(f, u, &self.timeline.borrow());
        }
        match self.popup.as_str() {
            "" => {}
            "newlayout" => self.templates.draw(f),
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
            "picker" => self.picker(f, u),
            "qsystem" => system_view::dialog(f, u, p),
            "cursor" => {
                let (x, y) = ((f.w - 558) / 2, (f.h - 263) / 2);
                f.tile(0, 0, f.w, f.h, 0x88000000).action = "dismiss".into();
                f.tile(x, y, 558, 263, ROW).action = "block".into();
                f.text(x + 22, y + 17, 424, 33, "全局操作集选项", 19, WHITE)
                    .bold = true;
                f.text(
                    x + 22,
                    y + 52,
                    516,
                    21,
                    "游戏显示或隐藏鼠标光标时，Steam 可自动切换操作集。",
                    12,
                    INK,
                );
                f.text(
                    x + 22,
                    y + 69,
                    513,
                    21,
                    "此设置适用于当前布局的所有操作集。",
                    12,
                    INK,
                );
                for (i, n) in self.showing.iter().enumerate() {
                    let top = y + 104 + i as i32 * 44;
                    f.text(
                        x + 22,
                        top,
                        218,
                        34,
                        if i == 0 {
                            "光标显示时切换到"
                        } else {
                            "光标隐藏时切换到"
                        },
                        12,
                        INK,
                    );
                    f.btn(
                        x + 240,
                        top,
                        295,
                        34,
                        format!(
                            "  {}",
                            u.get_targets().row_data(*n as usize).unwrap_or_default()
                        ),
                        format!("target:{i}"),
                        KEY,
                    )
                    .align = 0;
                    f.icon(x + 511, top, 21, 34, "\u{e70d}", "", DIM).font = 10;
                }
                f.btn(x + 25, y + 204, 252, 34, "确认", "cursorok", BLUE);
                f.btn(x + 281, y + 204, 252, 34, "取消", "dismiss", KEY);
            }
            kind => {
                let mut entries = Vec::new();
                let mut add = |s: &str, id: &str| entries.push((s.to_owned(), id.to_owned()));
                let mut x = self.menu_xy.0;
                let mut y = self.menu_xy.1;
                let mut width = 227;
                match kind {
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
                    "files" => {
                        width = 411;
                        if u.get_game_mode() {
                            game_menu_rows(&self.running_games, u.get_layout_game_id(), &mut add);
                        }
                        add("在 Steam 中选择布局…", "native");
                        add("导入本地布局并应用…", "import");
                        add("创建默认手柄映射…", "create");
                        for (i, s) in u.get_catalog().iter().enumerate() {
                            if !self.visible_layout(u, i, &s) {
                                continue;
                            }
                            add(&layout_caption(&s), &format!("pick:{i}"));
                        }
                        add("查看全部配置…", "nav:2");
                    }
                    "more" => {
                        for (s, id) in [
                            ("打开本地布局文件…", "open"),
                            ("另存副本", "save"),
                            ("应用改动   Ctrl+S", "apply"),
                            ("在 Steam 中编辑", "native"),
                            ("恢复上次保存的布局", "revert"),
                            ("控制器设置", "manage:4"),
                            ("通过 Steam 启动本应用…", "register"),
                        ] {
                            add(s, id);
                        }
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
                    "sets" | "pair" | "target" | "fromset" => {
                        if kind == "target" {
                            add("无", "choosecursor:0");
                            add("上一操作集", "choosecursor:1");
                        }
                        let limit = if kind == "target" {
                            p.base_set_count()
                        } else {
                            p.sets.len()
                        };
                        for (i, n) in u.get_sets().iter().take(limit).enumerate() {
                            if matches!(kind, "pair" | "fromset") && i == u.get_set_index() as usize
                            {
                                continue;
                            }
                            let id = match kind {
                                "pair" => format!("pairto:{i}"),
                                "target" => format!("choosecursor:{}", i + 2),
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
                        if kind == "pair" {
                            width = 405;
                            if u.get_sets().row_count() < 2 {
                                add("请先新建操作集", "newset")
                            } else {
                                add("取消按住切换", "unpair");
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
                    "qbehavior" | "qdevice" | "qshift" | "qlink" | "qalt" => {
                        width = if kind == "qdevice" { 159 } else { 265 };
                        entries = behavior::options(p, u, &self.group, kind, self.quick_modifier);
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
                        for (j, (_, s)) in CHORD.iter().enumerate() {
                            add(s, &format!("modifier:{j}"));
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
                        add("复制", "copysnap");
                        add("粘贴", "pastesnap");
                        add("仅还原此布局", "restoreone");
                        add("打开所在目录", "revealbackup");
                        add("从快照删除此 VDF…", "trash");
                    }
                    "copy" => {
                        add("应用到当前映射", "applyfile");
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
                    "layers" => {
                        for (id, name) in p.layers(&p.sets[u.get_set_index() as usize].id) {
                            add(&name, &format!("use_layer:{id}"));
                        }
                        if p.layers(&p.sets[u.get_set_index() as usize].id).is_empty() {
                            add("请先创建操作集层", "native");
                        }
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
                        "setmenu" => 206,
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
                    f.tile(0, 0, f.w, f.h, 0).action = "dismiss".into();
                    f.boxy(x, y, width, height, SURF).edge = col(0x444b57);
                    for (i, (s, id)) in entries
                        .iter()
                        .skip((self.menu_scroll / 30).max(0) as usize)
                        .take(n)
                        .enumerate()
                    {
                        let gap = kind == "sets"
                            && i + (self.menu_scroll / 30).max(0) as usize
                                >= entries.len().saturating_sub(7);
                        let top = y + if matches!(kind, "sets" | "setmenu") {
                            let position = if gap {
                                i.saturating_add((self.menu_scroll / 30).max(0) as usize)
                                    .saturating_sub(entries.len() - 7)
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
                        if matches!(kind, "qbehavior" | "qalt") {
                            behavior::draw_option(f, x, top, width, rh, s, id);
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
                            || (kind == "pair" && id == "newset")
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
                        a.verbatim=matches!(kind,"languages"|"snapgames") || (kind=="filemenu" && id=="dismiss")
                            || matches!(id.split(':').next(),Some("set"|"pair"|"copyfrom"|"target"|"pickdelete")) && id.contains(':');
                        if kind=="languages" && s.starts_with('●') {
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
        if !self.edit.is_empty() {
            if matches!(self.edit_cmd.as_str(), "ms" | "delaybase") {
                let (x, y) = ((f.w - 300) / 2, (f.h - 86) / 2);
                f.tile(0, 0, f.w, f.h, 0x66000000).action = "dismiss".into();
                f.tile(x, y, 300, 86, BG).action = "block".into();
                f.field(x + 14, y + 14, 88, 36);
                if let Some(t) = f.v.last_mut() {
                    t.font = 15;
                    t.align = 1;
                    t.edge = col(0x2b3139);
                }
                f.btn(x + 114, y + 16, 70, 32, "确定", "ok", BLUE);
                f.btn(x + 189, y + 16, 70, 32, "取消", "cancelentry", KEY);
                f.text(x + 14, y + 52, 265, 21, format!("延迟范围 0–{} ms", self.timeline.borrow().limit()), 12, INK);
            } else if matches!(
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
                let (x, y) = f.dialog(406, 166, &self.edit);
                f.field(x + 16, y + 48, 374, 36);
                if matches!(self.edit_cmd.as_str(), picker::MOUSE_POSITION | picker::MOUSE_DELTA) {
                    let (tip, ink) = match picker::mouse_pair(&u.get_entry()) {
                        Err(reason) => (reason, 0xffbf64),
                        Ok(_) if self.edit_cmd == picker::MOUSE_DELTA =>
                            ("输入水平、垂直偏移量，用逗号分隔，可填负数", DIM),
                        Ok(_) => ("输入 X、Y 两个整数坐标，用逗号分隔", DIM),
                    };
                    f.text(x + 16, y + 85, 374, 21, tip, 12, ink);
                }
                f.btn(x + 16, y + 108, 181, 34, "确定", "ok", BLUE);
                f.btn(x + 207, y + 108, 183, 34, "取消", "cancelentry", KEY);
            }
        }
    }
}

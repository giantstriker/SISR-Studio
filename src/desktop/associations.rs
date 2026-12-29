//! Manage local game associations without selecting or applying a layout.
use super::*;
use crate::i18n::tr;
use game_panel::PAGE_SIZE;
type List = Result<(PathBuf, Vec<PathBuf>), String>;

#[derive(Default)]
pub(super) struct Picker {
    worker: Option<std::thread::JoinHandle<List>>,
    exe: String,
    folder: PathBuf,
    files: Vec<PathBuf>,
    first: usize,
    found: usize,
    note: String,
}

impl Picker {
    pub(super) fn scroll(&mut self, delta: isize) {
        self.first = self
            .first
            .saturating_add_signed(delta)
            .min(self.files.len().saturating_sub(PAGE_SIZE));
    }

    fn load(&mut self, list: List, bindings: &serde_json::Value) {
        self.files.clear();
        self.first = 0;
        self.found = 0;
        self.folder.clear();
        self.note.clear();
        match list {
            Err(e) => self.note = e,
            Ok((dir, files)) => {
                self.folder = dir;
                self.files = files;
                self.found = self.files.len();
                // Show a broken association only for the current account, and
                // only to remove it. Do not try to open a path from preferences.
                if let Some(links) = bindings[&self.exe].as_array() {
                    for path in links.iter().filter_map(|v| v.as_str()).map(Path::new) {
                        if path.parent() == Some(&self.folder)
                            && !self.files.iter().any(|p| p == path)
                        {
                            self.files.push(path.to_owned());
                        }
                    }
                }
            }
        }
    }
}

fn changed(mut current: serde_json::Value, exe: &str, path: &Path, add: bool) -> serde_json::Value {
    if !current.is_object() {
        current = serde_json::json!({});
    }
    let mut paths = current[exe].as_array().cloned().unwrap_or_default();
    let is_target = |v: &serde_json::Value| v.as_str().is_some_and(|s| Path::new(s) == path);
    if add {
        if !paths.iter().any(is_target) {
            paths.push(serde_json::json!(path));
        }
    } else {
        paths.retain(|p| !is_target(p));
    }
    current[exe] = paths.into();
    current
}

impl Desk {
    pub(super) fn set_association(
        &mut self,
        exe: &str,
        path: &Path,
        add: bool,
    ) -> Result<(), String> {
        let next = changed(self.bindings.clone(), exe, path, add);
        update_setting(&root().join("Data"), "GamePanelBindings", next.clone())?;
        self.pages.clear();
        self.bindings = next;
        Ok(())
    }

    pub(super) fn open_associations(&mut self, index: usize) -> Result<(), String> {
        let image = self
            .custom_games
            .get(index)
            .ok_or("游戏列表已变化，请重新选择")?;
        let exe = game_panel::normalized(image);
        // A scan reads the same single Studio directory for all games.
        let worker = self.links.worker.take();
        self.links = Picker {
            worker,
            exe,
            ..Picker::default()
        };
        if self.background_scan {
            if self.links.worker.is_none() {
                self.links.worker = Some(
                    std::thread::Builder::new()
                        .name("studio-layouts".into())
                        .spawn(catalog::studio::choices)
                        .map_err(|e| e.to_string())?,
                );
            }
        } else {
            // Isolated UI replays have no access to the signed-in account.
            let files: Vec<_> = self
                .files
                .borrow()
                .iter()
                .filter(|(label, p)| library::in_folder(label, p, None, None))
                .map(|(_, p)| p.clone())
                .collect();
            let dir = files
                .first()
                .and_then(|p| p.parent())
                .unwrap_or(Path::new(""))
                .to_owned();
            self.links.load(Ok((dir, files)), &self.bindings);
        }
        Ok(())
    }

    pub(super) fn poll_associations(&mut self) {
        if !self
            .links
            .worker
            .as_ref()
            .is_some_and(|job| job.is_finished())
        {
            return;
        }
        if let Some(job) = self.links.worker.take() {
            let list = job
                .join()
                .unwrap_or_else(|_| Err("读取布局失败，请重新打开".into()));
            if self.popup == "associations" {
                let list = list.and_then(|(dir, files)| {
                    if Some(&dir) == catalog::target(false).as_ref() {
                        Ok((dir, files))
                    } else {
                        Err("当前游戏或布局目录已变化，请重新选择".into())
                    }
                });
                self.links.load(list, &self.bindings);
                self.last.clear();
            }
        }
    }

    pub(super) fn edit_association(
        &mut self,
        u: &Studio,
        key: &str,
        arg: &str,
    ) -> Result<(), String> {
        let i = arg
            .parse::<usize>()
            .map_err(|_| "列表已改变，请重新选择布局")?;
        let path = self
            .links
            .files
            .get(i)
            .ok_or("列表已改变，请重新选择布局")?
            .clone();
        let exe = self.links.exe.clone();
        let current = || catalog::target(false).as_deref() == path.parent();
        if !game_panel::listed(&self.custom_games, &exe)
            || !current()
            || self.links.worker.is_some()
            || (key != "detach"
                && (i >= self.links.found || !catalog::is_current_layout(&path, false)))
        {
            return Err("当前游戏或布局目录已变化，请重新选择".into());
        }
        if key == "separate" {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if !ask(&format!(
                "{}\n\n{name}",
                tr("复制这份已保存的布局并关联到此游戏？原布局和现有关联都会保留。")
            )) {
                return Ok(());
            }
            let copied = catalog::studio::copy_saved(&path)?;
            u.set_scan_requested(true);
            if !current() || self.set_association(&exe, &copied, true).is_err() {
                return Err("副本已创建，关联未保存。请重新打开列表检查。".into());
            }
            self.links.files.insert(self.links.found, copied);
            self.links.found += 1;
            self.links.first = self.links.found.saturating_sub(PAGE_SIZE);
            self.links.note = "独立副本已关联。需要使用时，请在布局菜单中选中副本。".into();
        } else {
            let add = key == "attach";
            self.set_association(&exe, &path, add)?;
            if !add && i >= self.links.found {
                self.links.files.remove(i);
                self.links.scroll(0);
            }
            self.links.note = if add {
                "已关联，当前布局保持不变"
            } else {
                "已解除关联，布局文件已保留"
            }
            .into();
        }
        Ok(())
    }

    pub(super) fn association_action(&mut self, u: &Studio, key: &str, arg: &str) {
        match key {
            "linkprev" => self.links.scroll(-(PAGE_SIZE as isize)),
            "linknext" => self.links.scroll(PAGE_SIZE as isize),
            "attach" | "detach" | "separate" => {
                if let Err(error) = self.edit_association(u, key, arg) {
                    self.links.note = error;
                }
            }
            _ => {}
        }
    }

    pub(super) fn association_count(&self, path: &Path) -> usize {
        self.custom_games
            .iter()
            .filter(|game| self.linked_to(&game_panel::normalized(game), path))
            .count()
    }

    pub(super) fn draw_associations(&self, f: &mut Frame) {
        let p = &self.links;
        let (x, y) = f.dialog(844, 580, "关联布局");
        let title = self
            .custom_games
            .iter()
            .find(|s| game_panel::normalized(s) == p.exe)
            .and_then(|s| Path::new(s).file_name())
            .unwrap_or_default()
            .to_string_lossy();
        f.text(x + 20, y + 43, 800, 24, title, 14, CYAN).verbatim = true;
        f.text(
            x + 20,
            y + 67,
            808,
            28,
            "只管理 Studio 布局。共用布局的修改会影响所有关联游戏，解除关联不会删除文件。",
            13,
            DIM,
        )
        .kind = 21;
        f.boxy(x + 20, y + 101, 804, 350, BASE);
        if p.files.is_empty() {
            let label = if p.worker.is_some() {
                "正在读取布局列表…"
            } else if !p.note.is_empty() {
                p.note.as_str()
            } else {
                "尚无可用的 Studio 布局，请先在全局模式创建布局"
            };
            f.text(x + 38, y + 253, 766, 44, label, 14, DIM).align = 1;
        }
        let end = (p.first + PAGE_SIZE).min(p.files.len());
        for (row, path) in p.files[p.first..end].iter().enumerate() {
            let i = p.first + row;
            let top = y + 101 + row as i32 * 50;
            let linked = self.linked_to(&p.exe, path);
            let present = i < p.found;
            f.boxy(x + 20, top, 804, 48, SURF);
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let t = f.text(x + 34, top, 365, 48, name, 14, WHITE);
            t.verbatim = true;
            t.bold = linked;
            let n = self.association_count(path);
            let status = if !present {
                tr("文件不可用")
            } else if n > 1 {
                format!("{} · {n}", tr("共用游戏数"))
            } else if linked {
                tr("已关联")
            } else if n == 1 {
                tr("其他游戏已关联")
            } else {
                tr("未关联")
            };
            f.text(
                x + 403,
                top,
                142,
                48,
                status,
                12,
                if linked { CYAN } else { DIM },
            )
            .align = 1;
            if present {
                f.btn(
                    x + 552,
                    top + 8,
                    136,
                    32,
                    "创建独立副本",
                    format!("separate:{i}"),
                    KEY,
                )
                .font = 12;
            }
            let (text, op) = if linked {
                ("解除关联", "detach")
            } else {
                ("关联", "attach")
            };
            f.btn(
                x + 696,
                top + 8,
                113,
                32,
                text,
                format!("{op}:{i}"),
                if linked { KEY } else { BLUE },
            );
        }
        if !p.files.is_empty() {
            let text = if p.note.is_empty() {
                "仅兼容当前输出手柄的布局会出现在游戏浮窗。浮窗范围请在应用设置中选择。"
            } else {
                p.note.as_str()
            };
            f.text(x + 22, y + 462, 804, 40, text, 13, CYAN).kind = 21;
            f.text(
                x + 20,
                y + 523,
                200,
                32,
                format!("{}–{end} / {}", p.first + 1, p.files.len()),
                12,
                DIM,
            );
        }
        for (dx, label, id, enabled) in [
            (294, "上一页", "linkprev", p.first > 0),
            (410, "下一页", "linknext", end < p.files.len()),
        ] {
            f.btn(
                x + dx,
                y + 521,
                108,
                34,
                label,
                if enabled { id } else { "block" },
                if enabled { KEY } else { SURF },
            );
        }
        f.btn(x + 644, y + 521, 180, 34, "返回游戏列表", "backgames", KEY);
    }
}

#[test]
fn adding_and_removing_links_preserves_last_selection_and_other_games() {
    let base = serde_json::json!({"one":["last","another"], "two":["last"]});
    let link = changed(base.clone(), "one", Path::new("new"), true);
    assert_eq!(link["one"], serde_json::json!(["last", "another", "new"]));
    assert_eq!(changed(link.clone(), "one", Path::new("last"), true), link);
    assert_eq!(changed(link, "one", Path::new("new"), false), base);
}

#[test]
fn unavailable_entries_are_scoped_to_the_current_account_and_removable() {
    let dir = Path::new("account/Studio").to_owned();
    let mut p = Picker {
        exe: "one".into(),
        ..Picker::default()
    };
    let bindings = serde_json::json!({"one": ["account/Studio/1.vdf", "account/Studio/old.vdf", "other/Studio/private.vdf"]});
    p.load(
        Ok((
            dir.clone(),
            (1..=12).map(|i| dir.join(format!("{i}.vdf"))).collect(),
        )),
        &bindings,
    );
    assert_eq!(p.found, 12);
    assert_eq!(p.files.len(), 13);
    assert_eq!(p.files[12], dir.join("old.vdf"));
    p.scroll(7);
    assert_eq!(p.first, 13 - PAGE_SIZE);
    p.scroll(-8);
    assert_eq!(p.first, 0);
}

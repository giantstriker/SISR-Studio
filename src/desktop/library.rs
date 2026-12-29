//! VDF inventory refreshes for browsing. Commands that mutate files keep
//! their synchronous refresh so they can immediately locate the new path.
use super::*;
use std::thread::JoinHandle;
type Entries = Vec<(String, PathBuf)>;

struct Listing {
    dirs: Entries,
    files: Entries,
    games: Vec<(u32, String)>,
    account: u32,
}

impl Listing {
    fn read() -> Option<Self> {
        let account = catalog::input_account();
        let games = catalog::running_games();
        let (dirs, files) = catalog::inventory();
        (account == catalog::input_account()).then_some(Self {
            dirs,
            files,
            games,
            account,
        })
    }
}

struct Scan {
    worker: JoinHandle<Option<Listing>>,
    model: ModelRc<SharedString>,
}

#[derive(Default)]
pub(super) struct Reader {
    scan: Option<Scan>,
    recent: Option<(Instant, u32)>,
}

impl Reader {
    fn request(&mut self, u: &Studio) {
        if self.scan.is_some() {
            // Reopening the menu while a scan is in progress shares the
            // result. A real layout change still sets scan_requested.
            return;
        }
        let force = u.get_scan_requested();
        if !force
            && self.recent.is_some_and(|(t, user)| {
                t.elapsed() < std::time::Duration::from_millis(750)
                    && user == catalog::input_account()
            })
        {
            return;
        }
        #[cfg(not(test))]
        let read = Listing::read;
        #[cfg(test)]
        let read = {
            let fixture = catalog::GAME_FIXTURE.with_borrow(Clone::clone);
            move || {
                // The private Steam root is thread-local to the QA desktop.
                catalog::GAME_FIXTURE.replace(fixture);
                Listing::read()
            }
        };
        match std::thread::Builder::new()
            .name("layout-index".into())
            .spawn(read)
        {
            Ok(worker) => {
                u.set_scan_requested(false);
                self.scan = Some(Scan {
                    worker,
                    model: u.get_catalog(),
                })
            }
            Err(err) => {
                u.set_scan_requested(false);
                self.recent = None;
                u.set_status(err.to_string().into());
            }
        }
    }
}

impl Desk {
    pub(super) fn request_files(&mut self, u: &Studio) {
        if self.background_scan {
            self.reader.request(u);
        } else {
            // Smoke tests use their own in-memory catalog and must never
            // start a scan of the signed-in user's Steam library.
            self.running_games = if u.get_game_mode() {
                catalog::running_games()
            } else {
                vec![]
            };
            u.invoke_refresh();
        }
    }

    pub(super) fn poll_files(&mut self, u: &Studio) {
        if !self.background_scan {
            return;
        }
        if self.reader.scan.is_none() && u.get_scan_requested() && u.get_page() == 0 {
            self.reader.request(u);
        }
        if !self
            .reader
            .scan
            .as_ref()
            .is_some_and(|s| s.worker.is_finished())
        {
            return;
        }
        // Keep the indices under a pointer, file confirmation or backup
        // operation stable until the interaction has finished.
        // While the initial inventory is empty a game submenu has no
        // selectable file indices yet. Allow it to receive the first list.
        let initial = self.files.borrow().is_empty();
        let popup = self.popup.as_str();
        let browsing = matches!(popup, "" | "files" | "mode" | "help")
            || (initial && matches!(popup, "linked" | "linkadd" | "linkremove"));
        if u.get_pointer_owner() != 0 || u.get_page() != 0 || !self.edit.is_empty() || !browsing {
            return;
        }
        let Some(scan) = self.reader.scan.take() else {
            return;
        };
        if initial {
            self.last.clear();
        }
        let list = match scan.worker.join() {
            Ok(Some(list)) => list,
            Ok(None) => {
                // Steam switched accounts during the read.
                self.reader.recent = None;
                u.set_scan_requested(true);
                return;
            }
            Err(_) => {
                self.reader.recent = None;
                return;
            }
        };
        if u.get_scan_requested()
            || scan.model != u.get_catalog()
            || list.account != catalog::input_account()
        {
            // A save, new account or synchronous refresh superseded us.
            self.reader.recent = None;
            u.set_scan_requested(true);
            return;
        }
        self.reader.recent = Some((Instant::now(), list.account));
        if self.running_games != list.games {
            self.running_games = list.games;
            if u.get_game_mode() || matches!(self.popup.as_str(), "mode" | "help") {
                self.last.clear();
            }
        }
        let mut files = list.files;
        if u.get_game_mode() {
            // Global is already the first folder in inventory order.
            prioritize(&mut files, &u.get_layout_game_id().to_string());
        }
        if *self.destinations.borrow() == list.dirs && *self.files.borrow() == files {
            return;
        }
        self.pages.clear();
        self.visible_files.get_mut().rows.clear();
        publish(u, &self.destinations, &self.files, list.dirs, files);
        self.last.clear();
    }
}

pub(crate) fn prioritize(list: &mut Entries, target: &str) {
    list.sort_by_key(|(_, p)| {
        !p.parent()
            .and_then(Path::file_name)
            .is_some_and(|n| n.eq_ignore_ascii_case(target))
    });
}
pub(crate) fn publish(
    ui: &Studio,
    folders: &LayoutFiles,
    files: &LayoutFiles,
    dest: Entries,
    list: Entries,
) {
    let labels = |rows: &Entries| {
        ModelRc::from(
            rows.iter()
                .map(|(n, _)| SharedString::from(n))
                .collect::<Vec<_>>()
                .as_slice(),
        )
    };
    ui.set_folders(labels(&dest));
    ui.set_catalog(labels(&list));
    *folders.borrow_mut() = dest;
    *files.borrow_mut() = list;
}

// Keep the original catalog indices. Paging should format only the visible
// labels, even when a user has thousands of VDFs or many game associations.
pub(super) fn in_folder(
    label: &str,
    path: &Path,
    game: Option<&str>,
    shared: Option<&Path>,
) -> bool {
    if let Some(id) = game {
        id != "0"
            && !id.starts_with('-')
            && path
                .parent()
                .and_then(Path::file_name)
                .is_some_and(|n| n == id)
    } else if let Some(folder) = shared {
        path.parent() == Some(folder)
    } else {
        label
            .split_once("   /   ")
            .is_some_and(|(name, _)| display_title(name) == crate::PRODUCT_NAME)
    }
}

#[derive(PartialEq)]
struct Filter {
    catalog: ModelRc<SharedString>,
    kind: String,
    mode: i32,
    game: bool,
    app: i32,
    overlay: i32,
    exe: String,
    shared: Option<PathBuf>,
}

#[derive(Default)]
pub(super) struct Pages {
    root: RefCell<Option<(Filter, Rc<Vec<usize>>)>>,
    child: RefCell<Option<(Filter, Rc<Vec<usize>>)>>,
    pub(super) count: std::cell::Cell<i32>,
}

impl Pages {
    pub(super) fn clear(&mut self) {
        self.root.get_mut().take();
        self.child.get_mut().take();
    }
}

fn visible_range(start: usize, capacity: usize, rows: usize) -> std::ops::Range<usize> {
    let begin = start.min(rows.saturating_sub(capacity));
    begin..(begin + capacity).min(rows)
}

impl Desk {
    fn menu_indices(&self, u: &Studio, kind: &str) -> Rc<Vec<usize>> {
        let root = kind == "files";
        let exe = if root {
            &self.overlay_exe
        } else {
            &self.group_exe
        };
        let key = Filter {
            catalog: u.get_catalog(),
            kind: kind.into(),
            mode: u.get_mode(),
            game: u.get_game_mode(),
            app: u.get_layout_game_id(),
            overlay: u.get_panel_app(),
            exe: exe.clone(),
            shared: catalog::shared::folder(),
        };
        let mut cache = if root {
            self.pages.root.borrow_mut()
        } else {
            self.pages.child.borrow_mut()
        };
        if let Some((k, indices)) = cache.as_ref()
            && k == &key
        {
            return indices.clone();
        }
        let mut linked = std::collections::HashSet::new();
        let mut collect = |id: &str| {
            if let Some(paths) = self.bindings[id].as_array() {
                linked.extend(paths.iter().filter_map(|v| v.as_str()).map(Path::new));
            }
        };
        let only_links = !root || key.overlay == -1;
        if only_links {
            collect(exe);
        } else if !key.game && key.shared.is_none() {
            for path in &self.custom_games {
                collect(&game_panel::normalized(path));
            }
        }
        let want_linked = only_links && kind != "linkadd";
        let game = key.game.then(|| key.app.to_string());
        let rows = self.files.borrow();
        let list = Rc::new(
            rows.iter()
                .enumerate()
                .filter_map(|(i, (label, path))| {
                    if linked.contains(path.as_path()) != want_linked
                        || !in_folder(label, path, game.as_deref(), key.shared.as_deref())
                        || !catalog::visible_for_mode(path, key.mode)
                    {
                        return None;
                    }
                    Some(i)
                })
                .collect::<Vec<_>>(),
        );
        *cache = Some((key, list.clone()));
        list
    }

    pub(super) fn layout_page(
        &self,
        u: &Studio,
        kind: &str,
        scroll: i32,
        capacity: usize,
        parent: bool,
    ) -> Vec<(String, String)> {
        let indices = self.menu_indices(u, kind);
        let loading = self.background_scan
            && self.files.borrow().is_empty()
            && (u.get_scan_requested() || self.reader.scan.is_some());
        let panel = u.get_panel_app();
        let mut headers = vec![];
        let mut add = |s: &str, action: &str| headers.push((s.to_owned(), action.to_owned()));
        let mut footer = false;
        let cmd = match kind {
            "linkadd" | "linkremove" => {
                add("返回游戏布局", if panel == -1 { "files" } else { "linked" });
                if kind == "linkadd" {
                    "bindfile"
                } else {
                    "unbindfile"
                }
            }
            "linked" => {
                add("返回配置列表", "files");
                add("添加关联", "linkadd");
                add("移除关联", "linkremove");
                "usegroup"
            }
            _ if panel == -1 => {
                add("添加关联", "linkadd");
                add("移除关联", "linkremove");
                if indices.is_empty() && !loading {
                    add("点击添加关联，选择已有布局", "block");
                }
                "usegroup"
            }
            _ => {
                if panel == 0 {
                    if u.get_game_mode() {
                        game_menu_rows(&self.running_games, u.get_layout_game_id(), &mut add);
                    } else if !catalog::shared::attached() {
                        for (i, path) in self.custom_games.iter().enumerate() {
                            let title = Path::new(path)
                                .file_stem()
                                .unwrap_or_default()
                                .to_string_lossy();
                            add(&format!("{title}    ›"), &format!("gamegroup:{i}"));
                        }
                    }
                    footer = true;
                }
                add("在 Steam 中选择布局…", "native");
                add("导入本地布局并应用…", "import");
                add("创建默认手柄映射…", "create");
                "pick"
            }
        };
        if loading {
            add("正在读取布局列表…", "block");
        }
        let total = headers.len() + indices.len() + usize::from(footer);
        if !parent {
            self.pages.count.set(total as i32);
        }
        let files = self.files.borrow();
        visible_range((scroll.max(0) / 30) as usize, capacity, total)
            .map(|slot| {
                if let Some(header) = headers.get(slot) {
                    return header.clone();
                }
                let Some(&i) = indices.get(slot - headers.len()) else {
                    return ("查看全部配置…".into(), "nav:2".into());
                };
                let Some((label, path)) = files.get(i) else {
                    return ("列表已改变，请重新选择布局".into(), "block".into());
                };
                // Remember only the paths we draw. A cached page must
                // re-register its rows after reopening the menu.
                if !self.visible_layout(u, i, label) {
                    return (
                        "手柄类型或配置列表已改变，请重新选择布局".into(),
                        "block".into(),
                    );
                }
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                let text = match cmd {
                    "pick" => layout_caption(label),
                    "usegroup" if panel == -1 => format!("{}   /   {name}", u.get_panel_name()),
                    _ => name.into_owned(),
                };
                (text, format!("{cmd}:{i}"))
            })
            .collect()
    }
}

#[test]
fn layout_scroll_keeps_the_last_real_item_reachable() {
    assert_eq!(visible_range(12, 20, 3), 0..3);
    assert_eq!(visible_range(25, 20, 10000), 25..45);
    assert_eq!(visible_range(20000, 20, 10000), 9980..10000);
    assert_eq!(visible_range(20, 20, 0), 0..0);
}

#[cfg(test)]
pub(super) fn check_async_inventory(u: &Studio) {
    let account = catalog::input_account();
    let old_catalog = u.get_catalog();
    let old_folders = u.get_folders();
    let requested = u.get_scan_requested();
    let mut d = Desk {
        background_scan: true,
        ..Default::default()
    };
    let queue = |d: &mut Desk, account| {
        let worker = std::thread::spawn(move || {
            Some(Listing {
                files: (0..2000)
                    .map(|i| {
                        (
                            format!("SISR Studio   /   test-{i}.vdf"),
                            PathBuf::from(format!("test-{i}.vdf")),
                        )
                    })
                    .collect(),
                games: Vec::new(),
                dirs: Vec::new(),
                account,
            })
        });
        let started = Instant::now();
        while !worker.is_finished() {
            assert!(started.elapsed().as_secs() < 3);
            std::thread::yield_now();
        }
        d.reader.scan = Some(Scan {
            worker,
            model: u.get_catalog(),
        });
    };
    u.set_scan_requested(false);
    queue(&mut d, account.wrapping_add(1));
    d.poll_files(u);
    assert!(u.get_scan_requested() && d.files.borrow().is_empty());
    u.set_scan_requested(false);
    queue(&mut d, account);
    u.set_catalog(ModelRc::from([SharedString::from("newer")].as_slice()));
    d.poll_files(u);
    assert!(u.get_scan_requested() && d.files.borrow().is_empty());
    assert_eq!(u.get_catalog().row_data(0).unwrap(), "newer");
    u.set_scan_requested(false);
    queue(&mut d, account);
    d.request_files(u);
    assert!(!u.get_scan_requested());
    // A real mode change beats a job that started for the previous layout.
    u.set_scan_requested(true);
    d.poll_files(u);
    assert!(u.get_scan_requested() && d.files.borrow().is_empty());
    u.set_scan_requested(false);
    queue(&mut d, account);
    u.set_pointer_owner(1);
    d.poll_files(u);
    assert!(d.files.borrow().is_empty());
    u.set_pointer_owner(0);
    d.popup = "linkadd".into();
    assert!(
        d.layout_page(u, "linkadd", 0, 14, false)
            .iter()
            .any(|(s, _)| s == "正在读取布局列表…")
    );
    d.poll_files(u);
    assert_eq!(d.files.borrow().len(), 2000);
    assert!(
        !d.layout_page(u, "linkadd", 0, 14, false)
            .iter()
            .any(|(s, _)| s == "正在读取布局列表…")
    );
    queue(&mut d, account);
    d.popup = "linkremove".into();
    d.poll_files(u);
    assert!(d.reader.scan.is_some());
    d.popup.clear();
    d.poll_files(u);
    assert!(d.reader.scan.is_none());
    d.visible_files.get_mut().rows.clear();
    let page = d.layout_page(u, "files", i32::MAX, 14, false);
    assert!(d.visible_files.borrow().rows.len() <= 14);
    assert!(d.check_layout_pick(u, 0).is_err());
    let indices = d.menu_indices(u, "files");
    d.visible_files.get_mut().rows.clear();
    assert!(d.check_layout_pick(u, 1999).is_err());
    assert_eq!(d.layout_page(u, "files", i32::MAX, 14, false), page);
    assert!(Rc::ptr_eq(&indices, &d.menu_indices(u, "files")));
    assert_eq!(page.len(), 14);
    assert!(page.iter().any(|(_, cmd)| cmd == "pick:1999"));
    assert!(d.check_layout_pick(u, 1999).is_ok());
    d.files.borrow_mut().swap(0, 1999);
    assert!(d.check_layout_pick(u, 1999).is_err());
    u.set_catalog(old_catalog);
    u.set_folders(old_folders);
    u.set_scan_requested(requested);
}

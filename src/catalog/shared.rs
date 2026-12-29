//! The game VDF owns bindings. The shortcut needs a local transport VDF with
//! its own URL and controller type. Never use that file as a game preference.
use super::*;
use crate::{Studio, desktop, steam};
use std::cell::RefCell;

fn preferences() -> serde_json::Value {
    #[cfg(test)]
    if let Some(dir) = GAME_FIXTURE.with_borrow(|f| f.as_ref().map(|f| f.0.clone())) {
        return fs::read(dir.join("settings.json"))
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default();
    }
    desktop::prefs()
}

fn key(user: u32, app: u32) -> String {
    format!("ActiveVdf.{user}.{app}")
}

fn remembered(dir: &Path, name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.contains(['/', '\\', ':']) || is_link(dir) {
        return None;
    }
    let path = dir.join(name);
    let profile = read_mapping(&path).ok()?;
    (!blank_game_autosave(&path, &profile.text)).then_some(path)
}

pub(super) fn preferred(dir: &Path) -> Option<PathBuf> {
    let app = dir.file_name()?.to_str()?.parse::<u32>().ok()?;
    game_id(app)?;
    let user = input_account();
    if user == 0 || dir.parent()? != apps()? {
        return None;
    }
    remembered(dir, preferences()[key(user, app)].as_str()?)
}

pub(crate) fn confirmed(app: u32, path: &Path) {
    let user = input_account();
    if user == 0 || game_id(app).is_none() {
        return;
    }
    let Some(dir) = apps().map(|p| p.join(app.to_string())) else {
        return;
    };
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return;
    };
    if path.parent() != Some(dir.as_path()) || runtime(path) {
        return;
    }
    let k = key(user, app);
    if preferences()[&k].as_str() == Some(name) || remembered(&dir, name).is_none() {
        return;
    }
    if input_account() == user {
        #[cfg(test)]
        let dir = GAME_FIXTURE.with_borrow(|f| f.as_ref().map(|f| f.0.clone()));
        #[cfg(not(test))]
        let dir: Option<PathBuf> = Some(crate::root().join("Data"));
        if let Some(dir) = dir {
            let _ = desktop::update_setting(&dir, &k, name.into());
        }
    }
}

pub(crate) fn runtime(path: &Path) -> bool {
    path.file_stem().and_then(|v| v.to_str()).is_some_and(|s| {
        s.strip_prefix("_sisr_live_")
            .is_some_and(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
    })
}

struct Link {
    game: GameIdentity,
    title: String,
    original: PathBuf,
    source: String,
    output: PathBuf,
    sent: String,
    home: PathBuf,
}

thread_local! {
    static LINK: RefCell<Option<Link>> = const { RefCell::new(None) };
}

// Keep account, title, URL, controller family and unrecognised root metadata
// on the original. Only swap sections that carry the actual layout.
fn bindings(source: &str, edited: &str) -> Result<String, String> {
    let src = crate::vdf::read(source)?;
    let edit = crate::vdf::read(edited)?;
    let mut text = source.to_owned();
    let mut changes = Vec::new();
    let mut extra = String::new();
    for name in [
        "group",
        "preset",
        "actions",
        "action_layers",
        "settings",
        "localization",
        "virtual_menus",
    ] {
        let mut incoming = edit.all(name);
        for entry in src.all(name) {
            if let Some(new) = incoming.next() {
                let value = &edited[new.span.clone()];
                if value != &source[entry.span.clone()] {
                    changes.push((entry.span.clone(), value.to_owned()));
                }
            } else {
                changes.push((entry.key_start..entry.span.end, String::new()));
            }
        }
        for new in incoming {
            extra.push('\n');
            extra.push_str(&edited[new.key_start..new.span.end]);
        }
    }
    text.insert_str(src.span.end - 1, &extra);
    changes.sort_by_key(|(range, _)| range.start);
    for (range, value) in changes.into_iter().rev() {
        text.replace_range(range, &value);
    }
    require_mapping(&crate::profile::Profile::parse(text.clone())?)?;
    Ok(text)
}

impl Link {
    fn valid(&self) -> bool {
        self.game.user == input_account()
            && apps().is_some_and(|base| {
                self.original.parent() == Some(base.join(self.game.app.to_string()).as_path())
                    && !is_link(&base)
            })
            && self.original.parent().is_some_and(|p| !is_link(p))
            && !is_link(&self.original)
            && is_current_layout(&self.output, false)
    }

    fn publish(&mut self, next: &str, backups: &Path) -> Result<(), String> {
        if self.sent == next {
            return Ok(());
        }
        if !self.valid() {
            return Err("Steam 账号或布局目录已改变".into());
        }
        let merged = if bindings(&self.sent, next)? == self.sent {
            self.source.clone()
        } else {
            bindings(&self.source, next)?
        };
        if merged != self.source {
            batch::commit(
                vec![(
                    self.original.clone(),
                    Some(self.source.clone()),
                    merged.clone(),
                )],
                backups,
            )?;
            self.source = merged;
        }
        self.sent = next.to_owned();
        Ok(())
    }
}

pub(super) fn save(path: &Path, next: &str, backups: &Path) -> Result<(), String> {
    if !runtime(path) {
        return Ok(());
    }
    LINK.with_borrow_mut(|slot| {
        slot.as_mut()
            .filter(|s| s.output == path)
            .ok_or("共享布局已失效，请重新进入游戏")?
            .publish(next, backups)
    })
}

pub(crate) fn activated(path: &Path) {
    LINK.with_borrow(|slot| {
        if let Some(s) = slot.as_ref().filter(|s| s.output == path && s.valid()) {
            confirmed(s.game.app, &s.original);
        }
    });
}

pub(crate) fn title() -> Option<String> {
    LINK.with_borrow(|s| s.as_ref().map(|link| link.title.clone()))
}

pub(crate) fn matches_focus(game: Option<GameIdentity>) -> bool {
    LINK.with_borrow(|s| s.as_ref().is_none_or(|link| Some(link.game) == game))
}

pub(crate) fn attached() -> bool {
    LINK.with_borrow(|slot| slot.is_some())
}

/// Display only. Saving still validates account, live game and both on-disk versions.
pub(crate) fn source_details(path: &Path) -> Option<(PathBuf, PathBuf, u32)> {
    LINK.with_borrow(|s| {
        let link = s.as_ref().filter(|s| s.output == path)?;
        Some((link.original.clone(), link.home.clone(), link.game.app))
    })
}

pub(crate) fn source_name(path: &Path) -> Option<String> {
    LINK.with_borrow(|s| {
        let link = s.as_ref().filter(|s| s.output == path)?;
        Some(link.original.file_name()?.to_string_lossy().into_owned())
    })
}

fn focused(game: GameIdentity) -> bool {
    #[cfg(test)]
    if GAME_FIXTURE.with_borrow(|f| f.is_some()) {
        return GAME_FIXTURE.with_borrow(|f| {
            f.as_ref()
                .is_some_and(|(_, user, apps)| *user == game.user && apps.contains(&game.app))
        });
    }
    crate::desktop::game_panel::foreground_game() == Some(game)
}

fn open(
    game: GameIdentity,
    mode: i32,
    home: PathBuf,
    selected: Option<&Path>,
) -> Result<(Link, Editor), String> {
    if game_id(game.app).is_none() || game.user != input_account() {
        return Err("Steam 账号或布局目录已改变".into());
    }
    let base = apps().ok_or("请先登录 Steam")?;
    let folder = base.join(game.app.to_string());
    if is_link(&base) || is_link(&folder) {
        return Err("无效的布局目录".into());
    }
    let valid = || {
        game.user == input_account()
            && target(false).as_deref() == home.parent()
            && (selected.is_some() || focused(game))
    };
    if !valid() {
        return Err("前台游戏已改变，请重试".into());
    }
    let original = if let Some(path) = selected {
        if path.parent() != Some(folder.as_path()) || runtime(path) {
            return Err("所选布局不属于当前游戏".into());
        }
        path.to_owned()
    } else if let Some(path) = preferred_in(&folder, true) {
        path
    } else {
        if !focused(game) {
            return Err("前台游戏已改变，请重试".into());
        }
        select_foreground(game)?;
        let (doc, _) = ensure_default_game_vdf(game.app, mode)?;
        doc.path.ok_or("未找到可用的游戏布局")?
    };
    let source = read_mapping(&original)?.text;
    if blank_game_autosave(&original, &source) {
        return Err("Steam 正在更新布局，请稍后重试".into());
    }
    let dir = target(false).ok_or("请先登录 Steam")?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let name = format!("_sisr_live_{stamp:032x}");
    let (doc, _) = output::create(&dir, &name, &source, mode, || {
        valid() && target(false).as_ref() == Some(&dir)
    })?;
    let output = doc.path.clone().ok_or("缺少布局路径")?;
    let title = super::title(&game.app.to_string());
    Ok((
        Link {
            game,
            title,
            original,
            source,
            output,
            sent: doc.base.clone(),
            home,
        },
        doc,
    ))
}

pub(crate) fn folder() -> Option<PathBuf> {
    LINK.with_borrow(|s| s.as_ref()?.original.parent().map(Path::to_owned))
}

pub(crate) fn choose(
    u: &Studio,
    ed: &mut Editor,
    sync: &mut steam::Sync,
    path: &Path,
) -> Result<(), String> {
    if ed.sync_blocked
        || ed.profile.text != ed.base
        || sync.editing_in_steam()
        || sync.pending_write()
    {
        return Err("请先完成当前布局的编辑和同步".into());
    }
    let (game, home) = LINK
        .with_borrow(|slot| {
            let link = slot.as_ref()?;
            (ed.path.as_ref() == Some(&link.output)
                && link.valid()
                && link.sent == ed.base
                && fs::read_to_string(&link.output).ok().as_ref() == Some(&link.sent))
            .then(|| (link.game, link.home.clone()))
        })
        .ok_or("共享布局已失效，请重新进入游戏")?;
    if u.get_panel_app() != game.app as i32 && !focused(game) {
        return Err("前台游戏已改变，请重试".into());
    }
    let (link, next) = open(game, u.get_mode(), home, Some(path))?;
    if let Some(old) = LINK.replace(Some(link)) {
        batch::discard_runtime(&old.output, &old.sent);
    }
    *ed = next;
    ed.draw(u, 0);
    #[cfg(test)]
    if GAME_FIXTURE.with_borrow(|f| f.is_some()) {
        return Ok(());
    }
    sync.select(u, ed, false);
    Ok(())
}

pub(crate) fn detach() {
    if let Some(old) = LINK.with(|cell| cell.take()) {
        batch::discard_runtime(&old.output, &old.sent);
    }
}

pub(crate) fn follow(
    u: &Studio,
    ed: &mut Editor,
    sync: &mut steam::Sync,
    focus: Option<GameIdentity>,
) -> Result<(), String> {
    let starting_path = ed.path.clone();
    let mut current = LINK.with(|cell| cell.take());
    if u.get_game_mode()
        || current
            .as_ref()
            .is_some_and(|s| ed.path.as_ref() != Some(&s.output))
    {
        if let Some(old) = current {
            batch::discard_runtime(&old.output, &old.sent);
        }
        return Ok(());
    }
    if !u.get_running()
        || u.get_stopping()
        || u.get_paused()
        || ed.sync_blocked
        || ed.profile.text != ed.base
        || sync.editing_in_steam()
        || sync.pending_write()
        || !crate::desktop::game_panel::can_follow(u)
    {
        LINK.set(current);
        return Ok(());
    }
    let result = (|| {
        if current.is_none() && focus.is_none() {
            return Ok(());
        }
        let Some(path) = ed.path.clone().filter(|p| is_current_layout(p, false)) else {
            if focus.is_some() {
                return Err("请先选择并保存一个全局布局，再自动跟随游戏".into());
            }
            return Ok(());
        };
        if let Some(link) = current.as_mut() {
            if !link.valid() {
                return Err("Steam 账号或布局目录已改变".into());
            }
            // Only accept an external runtime edit after the normal editor has
            // consumed it. Refuse to merge two independent revisions.
            if fs::read_to_string(&path).map_err(|e| e.to_string())? != ed.base {
                return Ok(());
            }
            if link.sent != ed.base {
                link.publish(&ed.base, &desktop::backup_dir().join("session"))?;
            }
            if focus == Some(link.game)
                && fs::read_to_string(&link.original).map_err(|e| e.to_string())? == link.source
            {
                return Ok(());
            }
        } else if focus.is_none() || runtime(&path) {
            return Ok(());
        }
        let home = current.as_ref().map_or(path, |s| s.home.clone());
        if !is_current_layout(&home, false) {
            return Err("原全局布局已改变".into());
        }
        let next = if let Some(game) = focus {
            match open(game, u.get_mode(), home.clone(), None) {
                Ok(pair) => Some(pair),
                Err(e) if current.is_none() => return Err(e),
                Err(_) => None,
            }
        } else {
            None
        };
        let (link, doc) = match next {
            Some((link, doc)) => (Some(link), doc),
            None => (None, for_output(&mapped(&home)?, u.get_mode(), false)?.0),
        };
        let previous = current.take();
        current = link;
        *ed = doc;
        if let Some(old) = previous {
            batch::discard_runtime(&old.output, &old.sent);
        }
        Ok::<_, String>(())
    })();
    let changed = ed.path != starting_path;
    LINK.set(current);
    result?;
    if changed {
        ed.draw(u, 0);
        u.set_scan_requested(true);
        #[cfg(test)]
        if GAME_FIXTURE.with_borrow(|f| f.is_some()) {
            return Ok(());
        }
        sync.select(u, ed, false);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const PAD: &str = include_str!("../../templates/gamepad.vdf");

    #[test]
    fn projection_keeps_game_metadata_and_edits_the_binding() {
        let changed = PAD.replace("xinput_button A,", "key_press Z,");
        let runtime = output::render(
            &changed,
            Path::new("global/runtime.vdf"),
            "controller_switch_pro",
        )
        .unwrap();
        assert_eq!(bindings(PAD, &runtime).unwrap(), changed);
        assert_eq!(bindings(PAD, PAD).unwrap(), PAD);
        assert_ne!(key(1, 480), key(2, 480));
        assert_ne!(key(1, 480), key(1, 730));
    }

    #[test]
    fn remembered_filename_cannot_escape_and_missing_or_broken_is_ignored() {
        let root = std::env::temp_dir().join(format!(
            "sisr-shared-{}-{}",
            std::process::id(),
            crate::version()
        ));
        fs::create_dir(&root).unwrap();
        let file = root.join("chosen.vdf");
        fs::write(&file, PAD).unwrap();
        assert_eq!(remembered(&root, "chosen.vdf"), Some(file.clone()));
        for invalid in [
            "../chosen.vdf",
            "C:/chosen.vdf",
            "missing.vdf",
            "a:chosen.vdf",
        ] {
            assert!(remembered(&root, invalid).is_none());
        }
        fs::write(&file, "invalid").unwrap();
        assert!(remembered(&root, "chosen.vdf").is_none());
        fs::remove_file(file).unwrap();
        fs::remove_dir(root).unwrap();
    }
}

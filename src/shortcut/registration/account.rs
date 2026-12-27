//! Resolve the interactive user's Steam installation once. Do not use Studio
//! preferences or guess the account by enumerating userdata directories.
use super::super::{catalog, running};
use super::Status;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

const PUBLIC_INDIVIDUAL: u64 = 76561197960265728;

#[derive(PartialEq, Eq)]
pub(super) struct Account {
    pub root: PathBuf,
    pub id: u32,
    pub name: String,
}
impl Account {
    pub fn file(&self) -> PathBuf {
        self.root
            .join("userdata")
            .join(self.id.to_string())
            .join("config/shortcuts.vdf")
    }
    pub fn same(&self, online: bool) -> bool {
        resolve(online).is_ok_and(|now| now == *self)
    }
}
fn local(dir: &Path) -> bool {
    matches!(dir.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
        && dir.is_absolute()
        && !dir
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
}
pub(super) fn resolve(online: bool) -> Result<Account, Status> {
    let root = catalog::steam_user_setting("SteamPath")
        .map(|s| PathBuf::from(s.replace('/', "\\")))
        .filter(|p| local(p) && p.join("steam.exe").is_file())
        .ok_or(Status::NoSteam)?;
    let settings = root.join("config");
    let _pins = catalog::pin_directories(&settings, false).map_err(|_| Status::NoAccount)?;
    let raw = super::read_optional(&settings.join("loginusers.vdf"), 2 * 1024 * 1024)
        .map_err(|_| Status::NoAccount)?
        .ok_or(Status::NoAccount)?;
    let text = std::str::from_utf8(&raw).map_err(|_| Status::NoAccount)?;
    let active = catalog::input_account();
    if online && active == 0 {
        return Err(Status::NoAccount);
    }
    let auto = catalog::steam_user_setting("AutoLoginUser");
    let (id, name) = choose(text, active, online, auto.as_deref()).ok_or(Status::NoAccount)?;
    let account = Account { root, id, name };
    let config = account.file();
    let dir = config.parent().ok_or(Status::NoAccount)?;
    if !dir.is_dir() || running() != online {
        return Err(Status::NoAccount);
    }
    Ok(account)
}

// Accept a unique old MostRecent or newer AutoLogin preference. A unique
// timestamp alone is not permission to edit one of several people's libraries.
pub(super) fn choose(
    raw: &str,
    active: u32,
    online: bool,
    auto: Option<&str>,
) -> Option<(u32, String)> {
    let roots = crate::vdf::read_all(raw.trim_start_matches('\u{feff}')).ok()?;
    let [users] = roots.as_slice() else {
        return None;
    };
    if !users.name.eq_ignore_ascii_case("users") || users.children.is_empty() {
        return None;
    }
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    let mut selected = HashSet::new();
    let mut rows = Vec::new();
    let mut registry_match = false;
    for row in &users.children {
        let id = u32::try_from(
            row.name
                .parse::<u64>()
                .ok()?
                .checked_sub(PUBLIC_INDIVIDUAL)?,
        )
        .ok()?;
        if id == 0 || !ids.insert(id) || row.value.is_some() {
            return None;
        }
        for key in ["AccountName", "MostRecent", "AutoLogin", "timestamp"] {
            if row.all(key).count() > 1 || row.get(key).is_some_and(|v| v.value.is_none()) {
                return None;
            }
        }
        let name = row.text("AccountName").to_ascii_lowercase();
        if name.is_empty() || !names.insert(name.clone()) {
            return None;
        }
        if !online {
            for key in ["MostRecent", "AutoLogin"] {
                match row.text(key) {
                    "1" => {
                        selected.insert(id);
                    }
                    "" | "0" => {}
                    _ => return None,
                }
            }
            if auto.is_some_and(|a| a.eq_ignore_ascii_case(&name)) {
                selected.insert(id);
                registry_match = true;
            }
        }
        rows.push((id, name));
    }
    if online {
        return rows.into_iter().find(|r| r.0 == active);
    }
    if auto.is_some() && !registry_match {
        return None;
    }
    if active != 0 {
        selected.insert(active);
    }
    if rows.len() == 1 {
        selected.insert(rows[0].0);
    }
    if selected.len() != 1 {
        return None;
    }
    rows.into_iter().find(|r| selected.contains(&r.0))
}

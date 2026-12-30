//! Browse local directories in the installer itself. Navigation only reads
//! metadata, never creates a folder or follows a junction or network share.
use super::*;
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Prefix};

pub(super) const LOADED: u32 = 0x8002;
pub(super) const SELECT: u32 = 1;
pub(super) const OPEN: u32 = 2;
const MAX_FOLDERS: usize = 8192;

#[derive(Default)]
struct Listing {
    dir: Option<PathBuf>,
    rows: Vec<PathBuf>,
    overflow: bool,
}

fn local(dir: &Path) -> bool {
    let mut parts = dir.components();
    let Some(Component::Prefix(p)) = parts.next() else {
        return false;
    };
    let Prefix::Disk(letter) = p.kind() else {
        return false;
    };
    if parts.next() != Some(Component::RootDir) || parts.any(|c| !matches!(c, Component::Normal(_))) {
        return false;
    }
    let root = wide(&format!("{}:\\", letter as char));
    matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 6)
}

fn list(dir: Option<PathBuf>) -> Result<Listing, String> {
    let mut entries = Listing::default();
    let Some(mut dir) = dir.filter(|d| local(d)) else {
        let mask = unsafe { GetLogicalDrives() };
        for n in 0..26 {
            if mask & (1 << n) != 0 {
                let root = PathBuf::from(format!("{}:\\", (b'A' + n) as char));
                if local(&root) {
                    entries.rows.push(root);
                }
            }
        }
        return Ok(entries);
    };
    // An uncreated target normally points into Program Files. Start at its
    // nearest existing parent, checking every component from the drive down.
    for path in dir.ancestors().collect::<Vec<_>>().into_iter().rev() {
        if !existing(path, true)? {
            dir = path.parent().ok_or("无法读取此磁盘")?.to_owned();
            break;
        }
    }
    let children = fs::read_dir(&dir).map_err(|_| "无法读取该目录，请返回后输入完整路径。")?;
    for child in children.flatten() {
        if child.file_type().is_ok_and(|t| t.is_dir())
            && child
                .metadata()
                .is_ok_and(|m| m.file_attributes() & (REPARSE_POINT | 0x2 | 0x4) == 0)
        {
            let path = child.path();
            if path.to_str().is_none() {
                continue;
            }
            if entries.rows.len() >= MAX_FOLDERS {
                entries.overflow = true;
                break;
            }
            entries.rows.push(path);
        }
    }
    entries
        .rows
        .sort_by_cached_key(|p| p.to_string_lossy().to_lowercase());
    entries.dir = Some(dir);
    Ok(entries)
}
fn destination(path: &Path) -> PathBuf {
    if path
        .file_name()
        .is_some_and(|s| s.eq_ignore_ascii_case("SISR Studio"))
        || path.join(APP).is_file()
        || (path.join("Uninstall.exe").is_file() && path.join("GIH.Switch.exe").is_file())
    {
        path.to_owned()
    } else {
        path.join("SISR Studio")
    }
}

#[derive(Default)]
pub(super) struct Browser {
    listing: Listing,
    pending: Option<mpsc::Receiver<Result<Listing, String>>>,
}

pub(super) fn begin(h: HWND, path: Option<PathBuf>) {
    let (tx, rx) = mpsc::channel();
    let origin = h as usize;
    alter(|u| {
        u.view.page = Page::Browse;
        u.view.location = path
            .as_ref()
            .map_or_else(|| "此电脑".to_owned(), |s| s.to_string_lossy().into_owned());
        u.view.has_parent = path.is_some();
        u.view.can_choose = false;
        u.view.loading = true;
        u.view.destination.clear();
        u.view.feedback = "正在读取目录…".into();
        u.view.error = false;
        u.browser.pending = Some(rx);
    });
    unsafe {
        SendMessageW(item(h, FOLDERS), 0x184, 0, 0);
    }
    host::layout(h, BACK);
    if std::thread::Builder::new()
        .name("folders".into())
        .spawn(move || {
            let result = list(path);
            if tx.send(result).is_ok() {
                unsafe {
                    PostMessageW(origin as HWND, LOADED, 0, 0);
                }
            }
        })
        .is_err()
    {
        loaded(h);
    }
}

pub(super) fn loaded(h: HWND) {
    let labels = alter(|u| {
        let current = u.browser.pending.as_ref()?;
        let rows = match current.try_recv() {
            Ok(value) => value,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err("无法读取目录，请返回后输入完整路径。".into()),
        };
        u.browser.pending = None;
        u.view.loading = false;
        u.view.has_parent = false;
        u.browser.listing = match rows {
            Err(msg) => {
                u.view.error = true;
                u.view.feedback = msg;
                Listing::default()
            }
            Ok(entries) => {
                u.view.location = entries
                    .dir
                    .as_ref()
                    .map_or_else(|| "此电脑".into(), |p| p.to_string_lossy().into_owned());
                u.view.has_parent = entries.dir.is_some();
                u.view.feedback = if entries.overflow {
                    "目录过多，找不到时可返回输入完整路径。"
                } else if entries.rows.is_empty() {
                    "此处没有可浏览的子文件夹。"
                } else {
                    "单击选择，双击打开。下方显示最终安装位置。"
                }
                .into();
                entries
            }
        };
        Some(
            u.browser
                .listing
                .rows
                .iter()
                .map(|p| {
                    p.file_name()
                        .unwrap_or(p.as_os_str())
                        .to_string_lossy()
                        .into_owned()
                })
                .collect::<Vec<String>>(),
        )
    });
    let Some(labels) = labels else { return };
    let list = item(h, FOLDERS);
    unsafe {
        SendMessageW(list, 0x000b, 0, 0);
        for label in labels {
            if SendMessageW(list, 0x180, 0, wide(&label).as_ptr() as isize) < 0 {
                break;
            }
        }
        SendMessageW(list, 0x000b, 1, 0);
    }
    select(h);
    host::layout(h, FOLDERS);
}

fn selected(h: HWND) -> Option<PathBuf> {
    let index = unsafe { SendMessageW(item(h, FOLDERS), 0x188, 0, 0) } as usize;
    alter(|u| u.browser.listing.rows.get(index).cloned())
}

pub(super) fn select(h: HWND) {
    let folder = selected(h).or_else(|| alter(|u| u.browser.listing.dir.clone()));
    let dest = folder.as_deref().map(destination);
    alter(|u| {
        u.view.can_choose = dest.is_some();
        u.view.destination = dest.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    });
    unsafe {
        EnableWindow(item(h, ACTION), i32::from(folder.is_some()));
    }
    invalidate(h);
}
pub(super) fn open(h: HWND) {
    if let Some(path) = selected(h) {
        begin(h, Some(path));
    }
}
pub(super) fn up(h: HWND) {
    let p = alter(|u| {
        u.browser
            .listing
            .dir
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_owned)
    });
    begin(h, p);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_parent_adds_the_product_folder_only_once() {
        let dir = std::env::temp_dir().join(unique_name());
        let dest = dir.join("SISR Studio");
        assert_eq!(destination(&dir), dest);
        assert_eq!(destination(&dest), dest);
        assert!(!local(Path::new(r"\\server\private")));
        assert!(!local(Path::new(r"C:\One\..\Two")));
        assert!(!local(Path::new("relative")));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join(APP), b"fixture").unwrap();
        assert_eq!(destination(&dir), dir);
        fs::create_dir(&dest).unwrap();
        let listing = list(Some(dir.join("not created"))).unwrap();
        assert_eq!(listing.dir.as_ref(), Some(&dir));
        assert_eq!(listing.rows, [dest.clone()]);
        fs::remove_dir(dest).unwrap();
        fs::remove_file(dir.join(APP)).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}

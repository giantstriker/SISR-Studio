//! The package manifest is the entire deletion scope. Never enumerate user
//! directories, follow links or pass a path to a command interpreter.
use super::payload::FILES;
use std::{
    collections::BTreeSet,
    ffi::c_void,
    fs::{File, OpenOptions},
    io,
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Component, Path, PathBuf, Prefix},
};

const REPARSE: u32 = 0x400;
const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
const BACKUP_SEMANTICS: u32 = 0x0200_0000;
const DELETE: u32 = 0x10000;
const READ_ATTRIBUTES: u32 = 0x80;
const SELF: &str = "Uninstall.exe";

#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetFileInformationByHandle(
        file: *mut c_void,
        class: i32,
        data: *const c_void,
        len: u32,
    ) -> i32;
    fn GetFileInformationByHandleEx(
        file: *mut c_void,
        class: i32,
        data: *mut c_void,
        len: u32,
    ) -> i32;
    fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
}

fn validate_root(root: &Path) -> io::Result<()> {
    let mut parts = root.components();
    if !matches!(parts.next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        || !matches!(parts.next(), Some(Component::RootDir))
        || root.parent().is_none()
        || !parts.all(
            |part| matches!(part, Component::Normal(name) if !name.to_string_lossy().contains(':')),
        )
    {
        return Err(io::Error::other("卸载目录无效"));
    }
    Ok(())
}

fn plain_directory(attributes: u32) -> bool {
    const DIRECTORY: u32 = 0x10;
    attributes & (DIRECTORY | REPARSE) == DIRECTORY
}

fn directory(path: &Path, deleting: bool) -> io::Result<File> {
    let file = OpenOptions::new()
        .access_mode(READ_ATTRIBUTES | 1 | if deleting { DELETE } else { 0 })
        .share_mode(3) // No FILE_SHARE_DELETE. Pin parents against a rename or replacement.
        .custom_flags(OPEN_REPARSE_POINT | BACKUP_SEMANTICS)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_dir() || !plain_directory(meta.file_attributes()) {
        return Err(io::Error::other("目录包含链接或重解析点"));
    }
    Ok(file)
}

fn parents(path: &Path) -> io::Result<Vec<File>> {
    validate_root(path)?;
    path.ancestors()
        .skip(1)
        .filter(|p| p.parent().is_some())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(|p| directory(p, false))
        .collect()
}

fn regular(path: &Path, access: u32) -> io::Result<File> {
    let file = OpenOptions::new()
        .access_mode(access | READ_ATTRIBUTES)
        .share_mode(1)
        .custom_flags(OPEN_REPARSE_POINT)
        .open(path)?;
    #[repr(C)]
    #[derive(Default)]
    struct Standard {
        allocated: i64,
        length: i64,
        links: u32,
        pending: u8,
        directory: u8,
    }
    let mut info = Standard::default();
    if unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            1,
            (&mut info as *mut Standard).cast(),
            size_of::<Standard>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let meta = file.metadata()?;
    if !meta.is_file()
        || meta.file_attributes() & REPARSE != 0
        || info.links != 1
        || info.pending != 0
    {
        return Err(io::Error::other("程序文件包含链接或正在被删除"));
    }
    Ok(file)
}

// Windows FileDispositionInfo. This remains reversible while we hold the file.
fn disposition(file: &File, deleted: bool) -> io::Result<()> {
    let flag = u8::from(deleted);
    if unsafe {
        SetFileInformationByHandle(file.as_raw_handle(), 4, (&flag as *const u8).cast(), 1)
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn empty_directory(path: &Path) {
    // The kernel will reject removal of any nonempty directory. Missing, busy
    // or nonempty directories are intentionally left alone.
    if let Ok(_parents) = parents(path)
        && let Ok(dir) = directory(path, true)
    {
        let _ = disposition(&dir, true);
    }
}

fn app_folders() -> BTreeSet<&'static Path> {
    FILES
        .iter()
        .filter_map(|name| Path::new(*name).parent())
        .filter(|path| !path.as_os_str().is_empty())
        .collect()
}

pub(super) struct Installation {
    root: PathBuf,
    _parents: Vec<File>,
    _root: File,
    _switcher: File,
}

impl Installation {
    pub(super) fn check(root: &Path, exe: &Path) -> io::Result<Self> {
        if !exe
            .as_os_str()
            .eq_ignore_ascii_case(root.join(SELF).as_os_str())
        {
            return Err(io::Error::other("卸载程序路径与安装目录不一致"));
        }
        let _parents = parents(root)?;
        let _root = directory(root, false)?;
        let _switcher = regular(&root.join("GIH.Switch.exe"), 0)?;
        regular(exe, 0)?;
        regular(&root.join("SISR Studio.exe"), 0)?;
        // Validate all supplied file names and folders before touching a driver.
        let mut preflight = vec![];
        for dir in app_folders() {
            match directory(&root.join(dir), false) {
                Ok(held) => preflight.push(held),
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(e) => return Err(e),
            }
        }
        for &path in FILES {
            match regular(&root.join(path), 0) {
                Ok(_) => (),
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(e) => return Err(io::Error::new(e.kind(), format!("{path} · {e}"))),
            }
        }
        Ok(Self {
            root: root.to_owned(),
            _parents,
            _root,
            _switcher,
        })
    }

    pub(super) fn remove(self) -> io::Result<bool> {
        self.remove_with(remove_running_image)
    }

    fn remove_with(
        self,
        finish: impl FnOnce(&File, &Path) -> io::Result<bool>,
    ) -> io::Result<bool> {
        let Self {
            root,
            _parents,
            _root,
            _switcher,
        } = self;
        drop(_switcher);
        let mut held = vec![];
        let mut files = vec![];
        for &relative in FILES {
            if relative == SELF {
                continue;
            }
            let path = root.join(relative);
            let candidate = (|| {
                if let Some(parent) = path.parent().filter(|p| *p != root) {
                    held.push(directory(parent, false)?);
                }
                regular(&path, DELETE)
            })();
            match candidate {
                Ok(file) => files.push(file),
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(e) => return Err(io::Error::new(e.kind(), format!("{relative} · {e}"))),
            }
        }
        let image = regular(&root.join(SELF), DELETE)?;
        // Keep every handle until all deletes (including self) are accepted.
        let mut marked = 0;
        let result = (|| {
            for file in &files {
                disposition(file, true)?;
                marked += 1;
            }
            finish(&image, &root)
        })();
        if result.is_err() {
            for file in &files[..marked] {
                disposition(file, false)?;
            }
        }
        let delayed = result?;
        drop(image);
        drop(files);
        drop(held);
        for dir in app_folders() {
            empty_directory(&root.join(dir));
        }
        drop(_root);
        empty_directory(&root);
        Ok(delayed)
    }
}

// FileRenameInfo uses ReplaceIfExists=FALSE. Never overwrite a name that
// somebody created in the meantime.
fn rename_owned(file: &File, target: &Path) -> io::Result<()> {
    #[repr(C)]
    struct Rename {
        flags: u32,
        root: *mut c_void,
        bytes: u32,
        name: [u16; 32768],
    }
    let mut info = Rename {
        flags: 0,
        root: std::ptr::null_mut(),
        bytes: 0,
        name: [0; 32768],
    };
    for (i, ch) in target.as_os_str().encode_wide().enumerate() {
        if i >= info.name.len() - 1 || ch == 0 {
            return Err(io::Error::other("卸载目录路径过长"));
        }
        info.name[i] = ch;
        info.bytes += 2;
    }
    let len = std::mem::offset_of!(Rename, name) as u32 + info.bytes + 2;
    if unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            3,
            (&info as *const Rename).cast(),
            len,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn remove_running_image(file: &File, root: &Path) -> io::Result<bool> {
    // POSIX delete semantics unlink the name on supported Windows filesystems.
    let flags = 3u32; // DELETE | POSIX_SEMANTICS
    if unsafe {
        SetFileInformationByHandle(file.as_raw_handle(), 21, (&flags as *const u32).cast(), 4)
    } != 0
    {
        return Ok(false);
    }
    // If a mapped image prevents deletion, only schedule this unique renamed
    // copy for reboot. A future reinstall must never lose its Uninstall.exe.
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp = root.join(format!("SISR-Uninstall-{}-{stamp}.tmp", std::process::id()));
    rename_owned(file, &temp)?;
    let from: Vec<u16> = temp.as_os_str().encode_wide().chain([0]).collect();
    if unsafe { MoveFileExW(from.as_ptr(), std::ptr::null(), 4) } != 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    rename_owned(file, &root.join(SELF))?;
    Err(error)
}

// Only touch a known shortcut if its local Shell Link target is this exact
// installation. Do not resolve or execute the link. Unsupported formats stay.
fn local_target(data: &[u8]) -> Option<PathBuf> {
    fn word(data: &[u8], at: usize) -> Option<usize> {
        Some(u32::from_le_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
    }
    const CLASS_ID: &[u8] = &[1, 20, 2, 0, 0, 0, 0, 0, 192, 0, 0, 0, 0, 0, 0, 70];
    if word(data, 0)? != 76 || data.get(4..20)? != CLASS_ID {
        return None;
    }
    let flags = word(data, 20)?;
    if flags & 2 == 0 {
        return None;
    } // HasLinkInfo
    let start = if flags & 1 == 0 {
        76
    } else {
        78 + u16::from_le_bytes(data.get(76..78)?.try_into().ok()?) as usize
    };
    let block = data.get(start..)?;
    let info = block.get(..word(block, 0)?)?;
    let header = word(info, 4)?;
    if header < 28 || word(info, 8)? & 3 != 1 {
        return None;
    }
    let offset = if header >= 36 { word(info, 28)? } else { 0 };
    if offset >= header {
        let mut units = vec![];
        for bytes in info.get(offset..)?.chunks_exact(2) {
            let unit = u16::from_le_bytes([bytes[0], bytes[1]]);
            if unit == 0 {
                return String::from_utf16(&units).ok().map(PathBuf::from);
            }
            units.push(unit);
        }
        return None;
    }
    let offset = word(info, 16)?;
    if offset < header {
        return None;
    }
    let bytes = info.get(offset..)?;
    let path = bytes.get(..bytes.iter().position(|&c| c == 0)?)?;
    if !path.is_ascii() {
        return None;
    }
    Some(PathBuf::from(std::str::from_utf8(path).ok()?))
}

pub(super) fn remove_shortcut(path: &Path, target: &Path) -> io::Result<bool> {
    use std::io::Read;
    let _parents = parents(path)?;
    let mut file = regular(path, DELETE | 1)?;
    if file.metadata()?.len() > 1024 * 1024 {
        return Ok(false);
    }
    let mut bytes = vec![];
    file.read_to_end(&mut bytes)?;
    if !local_target(&bytes).is_some_and(|p| p.as_os_str().eq_ignore_ascii_case(target.as_os_str()))
    {
        return Ok(false);
    }
    disposition(&file, true)?;
    Ok(true)
}

pub(super) fn remove_start_folder(folder: &Path, app: &Path) {
    let _ = remove_shortcut(
        &folder.join("SISR Studio.lnk"),
        &app.join("SISR Studio.exe"),
    );
    let _ = remove_shortcut(&folder.join("卸载 SISR Studio.lnk"), &app.join(SELF));
    empty_directory(folder);
}

#[cfg(test)]
#[path = "cleanup_tests.rs"]
mod tests;

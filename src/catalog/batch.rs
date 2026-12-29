//! Same-directory batch publication. Hold the checked files until commit or
//! rollback. Never replace a path somebody else claimed while we were working.
use std::{
    collections::HashSet,
    ffi::c_void,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, Write},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
};

type Change = (PathBuf, Option<String>, String);
const DELETE: u32 = 0x10000;
const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
const REPARSE_POINT: u32 = 0x400;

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
}

// FILE_RENAME_INFO with ReplaceIfExists = FALSE. The handle, rather than a
// second lookup of the original path, identifies the object being renamed.
fn move_new(file: &File, dest: &Path) -> io::Result<()> {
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
    for (i, ch) in dest.as_os_str().encode_wide().enumerate() {
        if ch == 0 || i >= info.name.len() - 1 {
            return Err(io::Error::other("布局路径无效或过长"));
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
fn discard(file: &File) -> io::Result<()> {
    set_disposition(file, true)
}
fn set_disposition(file: &File, pending: bool) -> io::Result<()> {
    let delete = u8::from(pending); // FileDispositionInfo is reversible until close.
    if unsafe {
        SetFileInformationByHandle(file.as_raw_handle(), 4, (&delete as *const u8).cast(), 1)
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
fn regular(file: &File) -> io::Result<()> {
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
    let metadata = file.metadata()?;
    if !metadata.is_file()
        || metadata.file_attributes() & REPARSE_POINT != 0
        || info.links != 1
        || info.pending != 0
    {
        return Err(io::Error::other("不支持链接或非普通布局文件"));
    }
    Ok(())
}

// Pin directory components from the root down, opening junctions themselves.
// Omitting FILE_SHARE_DELETE prevents swapping already inspected parents.
pub(crate) fn directories(dir: &Path, create: bool) -> io::Result<Vec<File>> {
    let mut guards = vec![];
    for path in dir.ancestors().collect::<Vec<_>>().into_iter().rev() {
        if path.parent().is_none() {
            continue;
        }
        let open = || {
            OpenOptions::new()
                .read(true)
                .access_mode(0x81) // FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES
                .share_mode(3)
                .custom_flags(0x0200_0000 | OPEN_REPARSE_POINT)
                .open(path)
        };
        let file = match open() {
            Err(e) if create && e.kind() == io::ErrorKind::NotFound => {
                fs::create_dir(path)?;
                open()?
            }
            res => res?,
        };
        let m = file.metadata()?;
        if !m.is_dir() || m.file_attributes() & REPARSE_POINT != 0 {
            return Err(io::Error::other("不支持目录链接"));
        }
        guards.push(file);
    }
    Ok(guards)
}

struct Staged {
    file: File,
    keep: bool,
}
impl Drop for Staged {
    fn drop(&mut self) {
        if !self.keep {
            let _ = discard(&self.file);
        }
    }
}
fn stage(path: &Path, data: impl AsRef<[u8]>) -> io::Result<Staged> {
    let data = data.as_ref();
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .access_mode(0xC000_0000 | DELETE)
        .share_mode(1)
        .custom_flags(OPEN_REPARSE_POINT)
        .open(path)?;
    let mut pending = Staged { file, keep: false };
    regular(&pending.file)?;
    pending.file.write_all(data)?;
    pending.file.sync_all()?;
    pending.file.rewind()?;
    let mut verify = Vec::with_capacity(data.len());
    (&mut pending.file)
        .take(data.len() as u64 + 1)
        .read_to_end(&mut verify)?;
    if verify != data {
        return Err(io::Error::other("写入后校验失败"));
    }
    Ok(pending)
}

fn checked_source(path: &Path, expected: impl AsRef<[u8]>) -> io::Result<File> {
    pin_source(path, expected, true)
}

fn pin_source(path: &Path, expected: impl AsRef<[u8]>, moving: bool) -> io::Result<File> {
    let expected = expected.as_ref();
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .access_mode(0x8000_0000 | if moving { DELETE } else { 0 })
        .custom_flags(OPEN_REPARSE_POINT)
        .open(path)?;
    regular(&file)?;
    let mut actual = Vec::new();
    (&mut file)
        .take(expected.len() as u64 + 1)
        .read_to_end(&mut actual)?;
    if actual != expected {
        return Err(io::Error::other("源布局已改变，请重新打开后重试"));
    }
    Ok(file)
}

/// Rotate a complete snapshot as one directory, never replacing an older
/// archive with the same name. Pin both parents and the source directory
/// while rechecking its manifest and moving it on the backup volume.
pub(super) fn archive_snapshot(
    source: &Path,
    archive: &Path,
    verify: impl FnOnce() -> bool,
) -> io::Result<()> {
    let source = std::path::absolute(source)?;
    let archive = std::path::absolute(archive)?;
    let parent = source
        .parent()
        .ok_or_else(|| io::Error::other("快照路径无效"))?;
    let _src = directories(parent, false)?;
    let _dest = directories(&archive, true)?;
    let handle = OpenOptions::new()
        .read(true)
        .access_mode(0x81 | DELETE)
        .share_mode(3)
        .custom_flags(0x0200_0000 | OPEN_REPARSE_POINT)
        .open(&source)?;
    let meta = handle.metadata()?;
    if !meta.is_dir() || meta.file_attributes() & REPARSE_POINT != 0 || !verify() {
        return Err(io::Error::other("快照已改变，已停止归档"));
    }
    let name = source
        .file_name()
        .ok_or_else(|| io::Error::other("快照名称无效"))?;
    for n in 1..=999 {
        let mut dest = archive.join(name);
        if n > 1 {
            dest.as_mut_os_string().push(format!(" ({n})"));
        }
        if dest.try_exists()? || super::is_link(&dest) {
            continue;
        }
        match move_new(&handle, &dest) {
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            result => return result,
        }
    }
    Err(io::Error::other("没有可用的归档目录名"))
}

/// Publish the verified copy on its own volume before removing the original.
/// Keep the destination open through deletion so neither path can be swapped.
pub(super) fn archive(path: &Path, expected: &str, dest: &Path) -> Result<(), String> {
    fn transfer(path: &Path, expected: &str, dest: &Path) -> io::Result<()> {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| io::Error::other("源布局文件名无效"))?;
        if !name.to_ascii_lowercase().ends_with(".vdf")
            || super::named::stem(name).is_err()
            || dest.file_name() != path.file_name()
        {
            return Err(io::Error::other("归档必须保留原布局文件名"));
        }
        let source_path = std::path::absolute(path)?;
        let target = std::path::absolute(dest)?;
        let _source_parents = directories(
            source_path
                .parent()
                .ok_or_else(|| io::Error::other("源目录无效"))?,
            false,
        )?;
        let original = checked_source(&source_path, expected)?;
        if original.metadata()?.permissions().readonly() {
            return Err(io::Error::other("布局为只读"));
        }
        let parent = target
            .parent()
            .ok_or_else(|| io::Error::other("归档目录无效"))?;
        let _target_parents = directories(parent, true)?;
        let temp = parent.join(format!(
            ".archive-{}-{}.tmp",
            std::process::id(),
            crate::version()
        ));
        let mut copy = stage(&temp, expected)?;
        move_new(&copy.file, &target)?;
        copy.keep = true;
        regular(&copy.file)?;
        regular(&original)?;
        discard(&original)?;
        drop(original);
        Ok(())
    }
    transfer(path, expected, dest).map_err(|e| format!("归档失败，已保留原布局 · {e}"))
}

struct Job {
    path: PathBuf,
    old: Option<File>,
    next: Staged,
    displaced: bool,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Backup,
    Shortcut,
    Transient,
    Edit,
    Physical,
}

pub(super) fn commit(files: Vec<Change>, backups: &Path) -> Result<(), String> {
    run(files, backups, Purpose::Backup, || {}).map_err(|e| format!("批量保存布局失败 · {e}"))
}
pub(super) fn commit_transient(files: Vec<Change>, backups: &Path) -> Result<(), String> {
    run(files, backups, Purpose::Transient, || {}).map_err(|e| format!("切换手柄型号失败 · {e}"))
}

pub(super) fn save_editor(path: &Path, disk: String, next: &str) -> Result<(), String> {
    // The editor owns the per-session backup. Only replace an existing document.
    run(
        vec![(path.to_owned(), Some(disk), next.to_owned())],
        Path::new("."),
        Purpose::Edit,
        || {},
    )
    .map_err(|e| format!("保存布局失败 · {e}"))
}

// Construct the only allowable internal target here. Checking the source as
// an unchanged job keeps it pinned until publication or rollback completes.
pub(super) fn publish_physical(
    src: &Path,
    expected_src: &str,
    previous: Option<&str>,
    next: &str,
) -> Result<(), String> {
    run(
        vec![
            (
                src.to_owned(),
                Some(expected_src.to_owned()),
                expected_src.to_owned(),
            ),
            (
                src.with_file_name("_studio_physical.vdf"),
                previous.map(str::to_owned),
                next.to_owned(),
            ),
        ],
        Path::new("."),
        Purpose::Physical,
        || {},
    )
    .map_err(|e| format!("保存中转布局失败 · {e}"))
}

// The fingerprint only locates a candidate. Pin and compare every original
// byte before relying on it for recovery. Never alias writable VDF files.
fn reuse(dir: &Path, originals: &[(&Path, &[u8])]) -> io::Result<Vec<File>> {
    let mut guards = directories(dir, false)?;
    if fs::read_dir(dir)?.count() != originals.len() {
        return Err(io::Error::other("备份数量不同"));
    }
    for (path, data) in originals {
        let name = path
            .file_name()
            .ok_or_else(|| io::Error::other("缺少备份文件名"))?;
        guards.push(checked_source(&dir.join(name), data)?);
    }
    Ok(guards)
}

fn run(
    files: Vec<Change>,
    backups: &Path,
    purpose: Purpose,
    before_publish: impl FnOnce(),
) -> io::Result<()> {
    let jobs = files
        .into_iter()
        .map(|(path, old, next)| (path, old.map(String::into_bytes), next.into_bytes()))
        .collect();
    publish(jobs, backups, purpose, || {
        before_publish();
        Ok(())
    })
}

pub(crate) const DISPLACED_SHORTCUTS: &str = ".sisr-shortcuts.original";
fn shortcut_target(file: &Path) -> io::Result<&Path> {
    let dir = file
        .parent()
        .ok_or_else(|| io::Error::other("快捷方式缺少目录"))?;
    if !file.is_absolute()
        || file.file_name() != Some("shortcuts.vdf".as_ref())
        || dir.file_name() != Some("config".as_ref())
    {
        return Err(io::Error::other("Steam 快捷方式路径无效"));
    }
    Ok(dir)
}
fn backup_slot(root: &Path, originals: &[(&Path, &[u8])]) -> PathBuf {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    originals.hash(&mut hash);
    root.join(format!("Batch-{:016x}", hash.finish()))
}

// Recover only the gap between moving the original and publishing its
// replacement. Require the independent, byte-identical per-path backup.
// Never remove an existing library or consume an unrecognized marker.
pub(crate) fn restore_shortcuts(
    file: &Path,
    original: &[u8],
    backups: &Path,
    quiet: impl FnOnce() -> bool,
) -> io::Result<()> {
    let dir = shortcut_target(file)?;
    let _dirs = directories(dir, false)?;
    if file.try_exists()? {
        return Err(io::Error::other("现有 Steam 快捷方式与恢复文件并存"));
    }
    let saved = checked_source(&dir.join(DISPLACED_SHORTCUTS), original)?;
    let originals = [(file, original)];
    let folder = backup_slot(&std::path::absolute(backups)?, &originals);
    let _backup = reuse(&folder, &originals)?;
    if !quiet() {
        return Err(io::Error::other("Steam 已启动或账号已变化，无法恢复"));
    }
    move_new(&saved, file)
}

pub(crate) fn shortcut_recovery_pending(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path.with_file_name(DISPLACED_SHORTCUTS)) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// Steam's shortcuts.vdf is binary. Require this exact destination, pin all
/// ancestors and the before-image, and never replace a concurrent creation.
pub(crate) fn publish_shortcuts(
    file: &Path,
    old: Option<Vec<u8>>,
    next: Vec<u8>,
    backups: &Path,
    check: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    shortcut_target(file)?;
    if shortcut_recovery_pending(file)? {
        return Err(io::Error::other(
            "发现之前的 Steam 快捷方式恢复文件，未覆盖",
        ));
    }
    publish(
        vec![(file.to_owned(), old, next)],
        backups,
        Purpose::Shortcut,
        check,
    )
}

type BinaryChange = (PathBuf, Option<Vec<u8>>, Vec<u8>);
fn publish(
    files: Vec<BinaryChange>,
    backups: &Path,
    purpose: Purpose,
    before_publish: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let permanent = matches!(purpose, Purpose::Backup | Purpose::Shortcut);
    let Some((first, _, _)) = files.first() else {
        return Ok(());
    };
    let dir = first
        .parent()
        .ok_or_else(|| io::Error::other("缺少布局目录"))?;
    let mut names = HashSet::new();
    for (index, (path, old, next)) in files.iter().enumerate() {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| io::Error::other("布局文件名无效"))?;
        // Existing imported names may differ from Studio's naming rules.
        // Never permit alternate data streams or internal layouts as sources.
        let existing = old.is_some() && !name.contains(':') && !super::is_internal_layout(path);
        let allowed = match (purpose, index) {
            (Purpose::Shortcut, 0) => name == "shortcuts.vdf",
            (Purpose::Shortcut, _) => false,
            (Purpose::Edit, 0) => existing,
            (Purpose::Physical, 0) => existing && old.as_ref() == Some(next),
            (Purpose::Physical, 1) => name == "_studio_physical.vdf",
            (Purpose::Edit | Purpose::Physical, _) => false,
            _ => super::named::stem(name).is_ok(),
        };
        if path.parent() != Some(dir)
            || !path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("vdf"))
            || !allowed
            || !names.insert(name.to_lowercase())
        {
            return Err(io::Error::other("布局必须位于同一目录且名称不可重复"));
        }
    }
    let dir = std::path::absolute(if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    })?;
    let _parents = directories(&dir, files.iter().all(|(_, old, _)| old.is_none()))?;
    let mut checked = vec![];
    let mut unchanged = vec![];
    for (path, old, new) in files {
        let path = dir.join(
            path.file_name()
                .ok_or_else(|| io::Error::other("缺少文件名"))?,
        );
        let file = if let Some(expected) = &old {
            let file = pin_source(&path, expected, expected != &new)?;
            if expected == &new {
                unchanged.push(file);
                continue;
            }
            if file.metadata()?.permissions().readonly() {
                return Err(io::Error::other("布局为只读"));
            }
            Some(file)
        } else {
            match fs::symlink_metadata(&path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
                Ok(_) => return Err(io::Error::other("已有同名布局，未覆盖")),
            }
            None
        };
        checked.push((path, file, old, new));
    }
    if checked.is_empty() {
        return Ok(());
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let token = format!("{stamp}-{}", std::process::id());
    let mut jobs = vec![];
    for (i, (path, file, _, data)) in checked.iter_mut().enumerate() {
        jobs.push(Job {
            path: path.clone(),
            old: file.take(),
            displaced: false,
            next: stage(&dir.join(format!(".{token}-{i}.tmp")), data)?,
        });
    }
    let mut originals: Vec<_> = checked
        .iter()
        .filter_map(|(path, _, old, _)| old.as_deref().map(|data| (path.as_path(), data)))
        .collect();
    originals.sort_unstable_by_key(|(path, _)| *path);
    let root = std::path::absolute(backups)?;
    let mut backup_dir = root.join(format!("Batch-{token}"));
    let mut copies = vec![];
    let mut backup_guards = vec![];
    if permanent && !originals.is_empty() {
        backup_guards = directories(&root, true)?;
        let candidate = backup_slot(&root, &originals);
        if let Ok(verified) = reuse(&candidate, &originals) {
            backup_guards.extend(verified);
            backup_dir = candidate;
        } else {
            match fs::create_dir(&candidate) {
                Ok(()) => backup_dir = candidate,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => fs::create_dir(&backup_dir)?,
                Err(e) => return Err(e),
            }
            backup_guards.extend(directories(&backup_dir, false)?);
            for (path, text) in originals {
                let name = path
                    .file_name()
                    .ok_or_else(|| io::Error::other("缺少备份文件名"))?;
                copies.push(stage(&backup_dir.join(name), text)?);
            }
            for backup in &mut copies {
                backup.keep = true;
            }
        }
    }
    // Transient changes keep the original open under .old until every
    // replacement succeeds. Rollback uses that handle, never a fresh copy.
    before_publish()?;
    // A different writer can move the old library to its recovery name
    // between planning and publication. Never fill that gap as a first run.
    if purpose == Purpose::Shortcut && shortcut_recovery_pending(&dir.join("shortcuts.vdf"))? {
        return Err(io::Error::other("Steam 快捷方式正在恢复，未覆盖"));
    }
    for i in 0..jobs.len() {
        let job = &mut jobs[i];
        let result = (|| {
            if let Some(original) = &job.old {
                let displaced = if purpose == Purpose::Shortcut {
                    dir.join(DISPLACED_SHORTCUTS)
                } else {
                    dir.join(format!(".{token}-{i}.old"))
                };
                move_new(original, &displaced)?;
                job.displaced = true;
            }
            move_new(&job.next.file, &job.path)
        })();
        if let Err(err) = result {
            let mut incomplete = false;
            for prior in jobs.into_iter().rev() {
                // Closing our own new file removes it by handle, never by name.
                drop(prior.next);
                if prior.displaced
                    && let Some(original) = prior.old
                    && move_new(&original, &prior.path).is_err()
                {
                    incomplete = true;
                }
            }
            if incomplete && !permanent {
                return Err(io::Error::other(format!(
                    "回滚时目标被占用，原件保留在 {} 下的 .{token}-*.old · {err}",
                    dir.display()
                )));
            }
            if incomplete {
                return Err(io::Error::other(format!(
                    "回滚时目标已被占用，保留原件和备份 {} · {err}",
                    backup_dir.display()
                )));
            }
            return Err(err);
        }
    }
    for job in &mut jobs {
        job.next.keep = true;
    }
    for job in &jobs {
        if let Some(old) = &job.old {
            let _ = discard(old);
        }
    }
    drop(copies);
    drop(backup_guards);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "sisr-batch-{}-{}",
                std::process::id(),
                crate::version()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn backups(&self) -> PathBuf {
            self.0.join("backups")
        }
        fn assert_clean(&self) {
            assert!(
                fs::read_dir(&self.0)
                    .unwrap()
                    .flatten()
                    .all(|e| !e.file_name().to_string_lossy().starts_with('.'))
            );
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn physical_publication_checks_both_revisions_and_reserves_only_its_target() {
        let t = Fixture::new();
        let src = t.0.join("导入的布局 .VDF");
        let dst = t.0.join("_studio_physical.vdf");
        fs::write(&src, "T").unwrap();
        let publish = crate::catalog::publish_physical;
        assert!(publish(&src, "Z", None, "wrong").is_err());
        assert!(!dst.exists());
        publish(&src, "T", None, "old").unwrap();
        for wrong in [None, Some("bad")] {
            assert!(publish(&src, "T", wrong, "new").is_err());
        }
        assert!(publish(&src, "Z", Some("old"), "new").is_err());
        assert_eq!(fs::read_to_string(&dst).unwrap(), "old");
        publish(&src, "T", Some("old"), "new").unwrap();
        publish(&src, "T", Some("new"), "new").unwrap();
        assert!(publish(&dst, "new", Some("new"), "nested").is_err());
        assert!(save_editor(&dst, "new".into(), "manual").is_err());
        assert!(
            commit_transient(
                vec![(dst.clone(), Some("new".into()), "alias".into())],
                &t.backups(),
            )
            .is_err()
        );
        assert_eq!(fs::read_to_string(&dst).unwrap(), "new");
        assert_eq!(fs::read_to_string(&src).unwrap(), "T");
        assert_eq!(fs::read_dir(&t.0).unwrap().count(), 2);
        t.assert_clean();
    }

    #[test]
    fn physical_publication_rejects_linked_source_or_target() {
        let t = Fixture::new();
        let src = t.0.join("src.vdf");
        let dst = t.0.join("_studio_physical.vdf");
        let alias = t.0.join("alias.vdf");
        fs::write(&src, "T").unwrap();
        fs::write(&dst, "Z").unwrap();
        for path in [&src, &dst] {
            fs::hard_link(path, &alias).unwrap();
            assert!(publish_physical(&src, "T", Some("Z"), "changed").is_err());
            fs::remove_file(&alias).unwrap();
        }
        assert_eq!(fs::read_to_string(&src).unwrap(), "T");
        assert_eq!(fs::read_to_string(&dst).unwrap(), "Z");
        t.assert_clean();
    }

    #[test]
    fn physical_and_editor_publication_pin_files_until_the_final_move() {
        let t = Fixture::new();
        let src = t.0.join("src.vdf");
        let dst = t.0.join("_studio_physical.vdf");
        fs::write(&src, "T").unwrap();
        fs::write(&dst, "Z").unwrap();
        run(
            vec![
                (src.clone(), Some("T".into()), "T".into()),
                (dst.clone(), Some("Z".into()), "T".into()),
            ],
            &t.backups(),
            Purpose::Physical,
            || {
                for pinned in [&src, &dst] {
                    assert!(fs::write(pinned, "race").is_err());
                    assert!(fs::rename(pinned, t.0.join("replaced.vdf")).is_err());
                }
            },
        )
        .unwrap();
        assert_eq!(fs::read_to_string(&dst).unwrap(), "T");
        run(
            vec![(src.clone(), Some("T".into()), "Z".into())],
            &t.backups(),
            Purpose::Edit,
            || {
                assert!(fs::write(&src, "race").is_err());
                assert!(fs::remove_file(&src).is_err());
            },
        )
        .unwrap();
        assert_eq!(fs::read_to_string(&src).unwrap(), "Z");
        assert!(save_editor(&src, "T".into(), "stale").is_err());
        fs::write(&src, "external").unwrap();
        t.assert_clean();
    }

    #[test]
    fn archive_publishes_exact_bytes_under_the_original_name() {
        let t = Fixture::new();
        let src = t.0.join("原名.VDF");
        let out = t.backups().join("其他目录/原名.VDF");
        let text = "\u{feff}// 保留原文\r\n\"version\" \"3\"\r\n";
        fs::write(&src, text).unwrap();
        archive(&src, text, &out).unwrap();
        assert!(!src.exists());
        assert_eq!(fs::read(&out).unwrap(), text.as_bytes());
        assert_eq!(fs::read_dir(out.parent().unwrap()).unwrap().count(), 1);
    }
    #[test]
    fn archive_refuses_stale_source_renames_links_and_existing_backups() {
        let t = Fixture::new();
        let src = t.0.join("original.vdf");
        let out = t.backups().join("original.vdf");
        fs::write(&src, "current").unwrap();
        assert!(archive(&src, "old", &out).is_err());
        assert!(archive(&src, "current", &out.with_file_name("other.vdf")).is_err());
        let alias = t.0.join("alias.vdf");
        fs::hard_link(&src, &alias).unwrap();
        assert!(archive(&src, "current", &out).is_err());
        fs::remove_file(alias).unwrap();
        assert!(!out.exists());
        fs::create_dir_all(t.backups()).unwrap();
        fs::write(&out, "prior").unwrap();
        assert!(archive(&src, "current", &out).is_err());
        assert_eq!(fs::read_to_string(&src).unwrap(), "current");
        assert_eq!(fs::read_to_string(&out).unwrap(), "prior");
        assert_eq!(fs::read_dir(t.backups()).unwrap().count(), 1);
    }
    #[test]
    fn model_switch_rolls_back_without_session_copies() {
        let t = Fixture::new();
        let a = t.0.join("布局__PS.vdf");
        let b = t.0.join("布局__NS.vdf");
        fs::write(&a, "ps4").unwrap();
        let changes = vec![
            (a.clone(), Some("ps4".into()), "ps5".into()),
            (b.clone(), None, "ns".into()),
        ];
        assert!(
            run(changes, &t.backups(), Purpose::Transient, || fs::write(
                &b, "other"
            )
            .unwrap())
            .is_err()
        );
        assert_eq!(fs::read_to_string(a).unwrap(), "ps4");
        assert_eq!(fs::read_to_string(b).unwrap(), "other");
        assert!(!t.backups().exists());
        t.assert_clean();
    }
    #[test]
    fn repeated_backup_checks_bytes_and_name_before_reuse() {
        let t = Fixture::new();
        let a = t.0.join("布局__PS.vdf");
        let save = || {
            fs::write(&a, "before").unwrap();
            commit(
                vec![(a.clone(), Some("before".into()), "after".into())],
                &t.backups(),
            )
            .unwrap();
        };
        save();
        save();
        let dirs = || {
            fs::read_dir(t.backups())
                .unwrap()
                .map(|e| e.unwrap().path())
                .collect::<Vec<_>>()
        };
        assert_eq!(dirs().len(), 1);
        let copy = dirs()[0].join(a.file_name().unwrap());
        fs::write(&copy, "tamper").unwrap();
        save();
        assert_eq!(dirs().len(), 2);
        assert_eq!(fs::read_to_string(copy).unwrap(), "tamper");
    }
    #[test]
    fn batch_saves_only_changed_originals_and_preserves_names() {
        let t = Fixture::new();
        let a = t.0.join("训练.vdf");
        let b = t.0.join("手柄.VDF");
        let c = t.0.join("保持.vdf");
        fs::write(&a, "\u{feff}one\r\n").unwrap();
        fs::write(&c, "same").unwrap();
        commit(
            vec![
                (a.clone(), Some("\u{feff}one\r\n".into()), "changed".into()),
                (b.clone(), None, "new".into()),
                (c, Some("same".into()), "same".into()),
            ],
            &t.backups(),
        )
        .unwrap();
        assert_eq!(fs::read_to_string(a).unwrap(), "changed");
        assert_eq!(fs::read_to_string(b).unwrap(), "new");
        let dir = fs::read_dir(t.backups())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        assert_eq!(
            fs::read_to_string(dir.join("训练.vdf")).unwrap(),
            "\u{feff}one\r\n"
        );
        t.assert_clean();
    }
    #[test]
    fn batch_rejects_collisions_links_and_stale_input_before_publishing() {
        let t = Fixture::new();
        let a = t.0.join("a.vdf");
        let b = t.0.join("b.vdf");
        fs::write(&a, "steam").unwrap();
        for old in [None, Some("stale".into())] {
            assert!(
                commit(
                    vec![
                        (b.clone(), None, "new".into()),
                        (a.clone(), old, "edited".into())
                    ],
                    &t.backups()
                )
                .is_err()
            );
        }
        assert!(
            commit(
                vec![
                    (b.clone(), None, "new".into()),
                    (t.0.join("B.VDF"), None, "dup".into())
                ],
                &t.backups()
            )
            .is_err()
        );
        assert!(!b.exists());
        fs::hard_link(&a, &b).unwrap();
        assert!(
            commit(
                vec![(b.clone(), Some("steam".into()), "bad".into())],
                &t.backups()
            )
            .is_err()
        );
        assert_eq!(fs::read_to_string(&a).unwrap(), "steam");
        assert_eq!(fs::read_to_string(&b).unwrap(), "steam");
        assert!(!t.backups().exists());
        t.assert_clean();
    }
    #[test]
    fn batch_rolls_back_earlier_creation_and_update_on_late_race() {
        let t = Fixture::new();
        let a = t.0.join("a.vdf");
        let b = t.0.join("b.vdf");
        let c = t.0.join("c.vdf");
        fs::write(&a, "was").unwrap();
        let result = run(
            vec![
                (a.clone(), Some("was".into()), "edited".into()),
                (b.clone(), None, "new".into()),
                (c.clone(), None, "new".into()),
            ],
            &t.backups(),
            Purpose::Backup,
            || {
                assert!(fs::write(&a, "other").is_err());
                fs::write(&c, "raced").unwrap();
            },
        );
        assert!(result.is_err());
        assert_eq!(fs::read_to_string(&a).unwrap(), "was");
        assert!(!b.exists());
        assert_eq!(fs::read_to_string(&c).unwrap(), "raced");
        t.assert_clean();
    }
}

// Only discard our private transport file if its contents are still ours.
pub(super) fn discard_runtime(path: &Path, expected: &str) {
    if !super::shared::runtime(path) { return; }
    let Some(dir) = path.parent() else { return };
    let Ok(_guards) = directories(dir, false) else { return };
    if let Ok(file) = pin_source(path, expected, true) {
        let _ = discard(&file);
    }
}

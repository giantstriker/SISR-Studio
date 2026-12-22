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
fn directories(dir: &Path, create: bool) -> io::Result<Vec<File>> {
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
fn stage(path: &Path, data: &str) -> io::Result<Staged> {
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
    pending.file.write_all(data.as_bytes())?;
    pending.file.sync_all()?;
    pending.file.rewind()?;
    let mut verify = String::new();
    pending.file.read_to_string(&mut verify)?;
    if verify != data {
        return Err(io::Error::other("写入后校验失败"));
    }
    Ok(pending)
}

fn checked_source(path: &Path, expected: &str) -> io::Result<File> {
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .access_mode(0x8000_0000 | DELETE)
        .custom_flags(OPEN_REPARSE_POINT)
        .open(path)?;
    regular(&file)?;
    let mut actual = Vec::new();
    (&mut file)
        .take(expected.len() as u64 + 1)
        .read_to_end(&mut actual)?;
    if actual != expected.as_bytes() {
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

/// The caller reserves a snapshot root. This function owns the new app
/// subdirectory and publishes a complete, original-name group there.
pub(super) fn archive_group(files: &[(PathBuf, String)], dest_dir: &Path) -> Result<(), String> {
    transfer_group(files, dest_dir, |_| Ok(())).map_err(|e| format!("归档手柄布局失败 · {e}"))
}
fn transfer_group(
    files: &[(PathBuf, String)],
    dest_dir: &Path,
    mut before_remove: impl FnMut(usize) -> io::Result<()>,
) -> io::Result<()> {
    let parent = files
        .first()
        .and_then(|(p, _)| p.parent())
        .ok_or_else(|| io::Error::other("没有待归档的布局"))?;
    let dir = std::path::absolute(parent)?;
    let _parents = directories(&dir, false)?;
    let mut names = HashSet::new();
    let mut originals = Vec::with_capacity(files.len());
    for (path, text) in files {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| io::Error::other("源布局文件名无效"))?;
        if path.parent() != Some(parent)
            || !name.to_ascii_lowercase().ends_with(".vdf")
            || super::named::stem(name).is_err()
            || !names.insert(name.to_lowercase())
        {
            return Err(io::Error::other("归档文件须同目录且不可重名"));
        }
        let original = checked_source(&dir.join(name), text)?;
        if original.metadata()?.permissions().readonly() {
            return Err(io::Error::other("布局为只读"));
        }
        originals.push(original);
    }
    let dest_dir = std::path::absolute(dest_dir)?;
    let _target_parents = directories(
        dest_dir
            .parent()
            .ok_or_else(|| io::Error::other("无效归档目录"))?,
        true,
    )?;
    fs::create_dir(&dest_dir)?;
    let _target = directories(&dest_dir, false)?;
    let mut copies = Vec::with_capacity(files.len());
    for (path, text) in files {
        copies.push(stage(&dest_dir.join(path.file_name().unwrap()), text)?);
    }
    for copy in &copies {
        regular(&copy.file)?;
    }
    for file in &originals {
        regular(file)?;
    }
    // A crash after the first disposition must always leave all backups.
    for copy in &mut copies {
        copy.keep = true;
    }
    for (i, file) in originals.iter().enumerate() {
        if let Err(error) = before_remove(i).and_then(|_| discard(file)) {
            // Do not short-circuit cancellation. All handles are still open.
            let mut restored = true;
            for prior in originals[..i].iter().rev() {
                restored &= set_disposition(prior, false).is_ok();
            }
            if !restored {
                return Err(io::Error::other(format!(
                    "未能完全撤销删除，整组原件已备份至 {} · {error}",
                    dest_dir.display()
                )));
            }
            for copy in &mut copies {
                copy.keep = false;
            }
            return Err(error);
        }
    }
    drop(originals);
    Ok(())
}

struct Job {
    path: PathBuf,
    old: Option<File>,
    next: Staged,
    displaced: bool,
}
pub(super) fn commit(files: Vec<Change>, backups: &Path) -> Result<(), String> {
    run(files, backups, true, || {}).map_err(|e| format!("批量保存布局失败 · {e}"))
}
pub(super) fn commit_transient(files: Vec<Change>, backups: &Path) -> Result<(), String> {
    run(files, backups, false, || {}).map_err(|e| format!("切换手柄型号失败 · {e}"))
}

// The fingerprint only locates a candidate. Pin and compare every original
// byte before relying on it for recovery. Never alias writable VDF files.
fn reuse(dir: &Path, originals: &[(&Path, &str)]) -> io::Result<Vec<File>> {
    let mut guards = directories(dir, false)?;
    if fs::read_dir(dir)?.count() != originals.len() {
        return Err(io::Error::other("备份数量不同"));
    }
    for (path, data) in originals {
        guards.push(checked_source(&dir.join(path.file_name().unwrap()), data)?);
    }
    Ok(guards)
}

fn run(
    files: Vec<Change>,
    backups: &Path,
    permanent: bool,
    before_publish: impl FnOnce(),
) -> io::Result<()> {
    let Some((first, _, _)) = files.first() else {
        return Ok(());
    };
    let dir = first
        .parent()
        .ok_or_else(|| io::Error::other("缺少布局目录"))?;
    let mut names = HashSet::new();
    for (path, _, _) in &files {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| io::Error::other("布局文件名无效"))?;
        if path.parent() != Some(dir)
            || !name.to_ascii_lowercase().ends_with(".vdf")
            || super::named::stem(name).is_err()
            || !names.insert(name.to_lowercase())
        {
            return Err(io::Error::other("布局必须位于同一目录且名称不可重复"));
        }
    }
    let dir = std::path::absolute(dir)?;
    let _parents = directories(&dir, files.iter().all(|(_, old, _)| old.is_none()))?;
    let mut checked = vec![];
    let mut unchanged = vec![];
    for (path, old, new) in files {
        let path = dir.join(path.file_name().unwrap());
        let file = if let Some(expected) = &old {
            let file = checked_source(&path, expected)?;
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
        use std::hash::{DefaultHasher, Hash, Hasher};
        backup_guards = directories(&root, true)?;
        let mut hash = DefaultHasher::new();
        originals.hash(&mut hash);
        let candidate = root.join(format!("Batch-{:016x}", hash.finish()));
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
                copies.push(stage(&backup_dir.join(path.file_name().unwrap()), text)?);
            }
            for backup in &mut copies {
                backup.keep = true;
            }
        }
    }
    // Model-only changes keep the original open under .old until every
    // replacement succeeds. Rollback uses that handle, never a fresh copy.
    before_publish();
    for i in 0..jobs.len() {
        let job = &mut jobs[i];
        let result = (|| {
            if let Some(original) = &job.old {
                move_new(original, &dir.join(format!(".{token}-{i}.old")))?;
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
    fn archive_group_checks_all_inputs_before_writing_and_keeps_each_filename() {
        let t = Fixture::new();
        let files = [
            (t.0.join("甲__PS4.VDF"), "ps".to_owned()),
            (t.0.join("甲__Xbox.vdf"), "xb".to_owned()),
            (t.0.join("甲__NS.vdf"), "ns".to_owned()),
        ];
        let dir = t.backups().join("group");
        for (path, text) in &files {
            fs::write(path, text).unwrap();
        }
        let mut stale = files.clone();
        stale[2].1.push('!');
        assert!(archive_group(&stale, &dir).is_err());
        assert!(archive_group(&[files[0].clone(), files[0].clone()], &dir).is_err());
        assert!(!dir.exists());
        for (path, text) in &files {
            assert_eq!(fs::read_to_string(path).unwrap(), *text);
        }
        archive_group(&files, &dir).unwrap();
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 3);
        for (path, text) in &files {
            assert!(!path.exists());
            assert_eq!(
                fs::read_to_string(dir.join(path.file_name().unwrap())).unwrap(),
                *text
            );
        }
    }
    #[test]
    fn archive_group_reverses_pending_deletions_on_last_failure() {
        let t = Fixture::new();
        let files = ["a", "b", "c"].map(|key| (t.0.join(format!("{key}.vdf")), key.to_owned()));
        for (path, text) in &files {
            fs::write(path, text).unwrap();
        }
        let dir = t.backups().join("group");
        let mut seen = 0;
        let result = transfer_group(&files, &dir, |i| {
            seen += 1;
            assert_eq!(fs::read_dir(&dir)?.count(), files.len());
            if i == 2 {
                Err(io::Error::other("simulated failure"))
            } else {
                Ok(())
            }
        });
        assert!(result.is_err());
        assert_eq!(seen, 3);
        for (path, text) in &files {
            assert_eq!(fs::read_to_string(path).unwrap(), *text);
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        fs::write(dir.join("a.vdf"), "existing").unwrap();
        assert!(archive_group(&files, &dir).is_err());
        assert_eq!(fs::read_to_string(dir.join("a.vdf")).unwrap(), "existing");
        assert!(files.iter().all(|(p, _)| p.exists()));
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
            run(changes, &t.backups(), false, || fs::write(&b, "other")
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
            true,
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

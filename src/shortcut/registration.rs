//! The installer delegates this to the interactive user's Studio process.
//! An online client is the only writer of its live library. Offline publication
//! is byte-preserving, backed up and conditional on the original revision.
mod account;
mod format;
mod online;
#[cfg(test)]
mod tests;
use super::{Res, art, catalog, running, status::Status};
use std::{
    fs,
    io::{self, Read},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

fn read_optional(path: &Path, limit: u64) -> io::Result<Option<Vec<u8>>> {
    let f = match fs::OpenOptions::new()
        .read(true)
        .custom_flags(0x00200000)
        .open(path)
    {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let m = f.metadata()?;
    if !m.is_file() || m.file_attributes() & 0x400 != 0 || m.len() > limit {
        return Err(io::Error::other("配置文件过大、不是普通文件或为链接"));
    }
    let mut data = Vec::with_capacity(m.len() as usize);
    f.take(limit + 1).read_to_end(&mut data)?;
    if data.len() as u64 > limit {
        return Err(io::Error::other("配置文件已变化"));
    }
    Ok(Some(data))
}

pub(super) fn read_library(file: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    read_optional(file.as_ref(), format::MAX_BYTES)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "未找到 Steam 快捷方式文件"))
}

fn backups() -> Res<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or("找不到本地备份目录")?;
    Ok(local.join("SISR Studio/ShortcutBackups"))
}
fn publish(
    file: &Path,
    old: Option<Vec<u8>>,
    plan: format::Plan,
    exe: &Path,
    dir: &Path,
    can_write: impl Fn() -> bool,
) -> Res<()> {
    if !can_write() {
        return Err("Steam 正在运行或账号已变化".into());
    }
    catalog::publish_shortcuts(file, old, plan.after, dir, || {
        if can_write() {
            Ok(())
        } else {
            Err(io::Error::other("Steam 已启动或账号已变化，未覆盖"))
        }
    })
    .map_err(|e| e.to_string())?;
    let bytes = read_optional(file, format::MAX_BYTES)
        .map_err(|e| e.to_string())?
        .ok_or("未找到写入后的快捷方式")?;
    format::verify(&bytes, exe, plan.app, &plan.title)
}

// Existing manual update after Studio asked the user to close Steam. Never
// turn a vanished or replaced shortcut into an implicit additional entry.
pub(super) fn update_existing(file: &Path, exe: &Path, expected: &(u32, String)) -> Res<()> {
    let _pins = catalog::pin_directories(file.parent().ok_or("无快捷方式目录")?, false)
        .map_err(|e| e.to_string())?;
    let old = read_optional(file, format::MAX_BYTES)
        .map_err(|e| e.to_string())?
        .ok_or("入口已删除")?;
    manual_update(file, old, exe, expected, &backups()?, || !running())
}
fn manual_update(
    file: &Path,
    old: Vec<u8>,
    exe: &Path,
    expected: &(u32, String),
    dir: &Path,
    quiet: impl Fn() -> bool,
) -> Res<()> {
    let (id, next) = super::update(&old, exe)?;
    if id != expected.0 || super::slot(&old)?.title != expected.1 {
        return Err("Steam 快捷方式已更改，请重新尝试".into());
    }
    if next == old {
        return Ok(());
    }
    if !quiet() {
        return Err("Steam 尚未退出".into());
    }
    catalog::publish_shortcuts(file, Some(old), next, dir, || {
        if quiet() {
            Ok(())
        } else {
            Err(io::Error::other("Steam 已重启"))
        }
    })
    .map_err(|e| e.to_string())?;
    let bytes = read_optional(file, format::MAX_BYTES)
        .map_err(|e| e.to_string())?
        .ok_or("入口已删除")?;
    let (saved, canonical) = super::update(&bytes, exe)?;
    if saved != expected.0 || super::slot(&bytes)?.title != expected.1 || canonical != bytes {
        return Err("未能确认原入口更新".into());
    }
    Ok(())
}
fn recover_interrupted(file: &Path, dir: &Path, quiet: impl Fn() -> bool) -> Result<(), Status> {
    use Status::RecoveryRequired;
    if !quiet() || file.try_exists().map_err(|_| RecoveryRequired)? {
        return Err(RecoveryRequired);
    }
    let prior = read_library(file.with_file_name(catalog::DISPLACED_SHORTCUTS))
        .map_err(|_| RecoveryRequired)?;
    format::validate_library(&prior).map_err(|_| RecoveryRequired)?;
    catalog::restore_shortcuts(file, &prior, dir, quiet).map_err(|_| RecoveryRequired)?;
    if read_library(file).map_err(|_| RecoveryRequired)? != prior {
        return Err(RecoveryRequired);
    }
    Ok(())
}

// Decide what may change on one snapshot. Even an online acknowledgement
// without the matching saved entry is not a successful installation.
fn register_file(
    file: &Path,
    exe: &Path,
    submit: impl FnOnce(Option<Vec<u8>>, format::Plan) -> Result<u32, Status>,
) -> Result<(Status, u32), Status> {
    use Status::*;
    if catalog::shortcut_recovery_pending(file).map_err(|_| Failed)? {
        return Err(RecoveryRequired);
    }
    let before = read_optional(file, format::MAX_BYTES).map_err(|_| Failed)?;
    let plan = format::plan(before.as_deref(), exe).map_err(|_| Conflict)?;
    let title = plan.title.clone();
    let (state, id) = if before.as_deref() == Some(plan.after.as_slice()) {
        (Present, plan.app)
    } else {
        let state = if plan.old_exe.is_some() {
            Updated
        } else {
            Added
        };
        (state, submit(before, plan)?)
    };
    let persisted = read_library(file).map_err(|_| Unverified)?;
    format::verify(&persisted, exe, id, &title).map_err(|_| Unverified)?;
    Ok((state, id))
}
fn register_for(
    user: &account::Account,
    online: bool,
    allow_online: bool,
) -> Result<(Status, u32), Status> {
    use Status::*;
    if !user.same(online) {
        return Err(NoAccount);
    }
    let file = user.file();
    let exe = std::env::current_exe().map_err(|_| Failed)?;
    let _pins =
        catalog::pin_directories(file.parent().ok_or(NoAccount)?, false).map_err(|_| Failed)?;
    if !online && catalog::shortcut_recovery_pending(&file).map_err(|_| Failed)? {
        recover_interrupted(&file, &backups().map_err(|_| RecoveryRequired)?, || {
            !running() && user.same(false)
        })?;
    }
    let result = register_file(&file, &exe, |before, plan| {
        if online {
            if !allow_online {
                return Err(Busy);
            }
            online::submit(user, &file, &exe, &plan, before.as_deref())
        } else {
            let dir = backups().map_err(|_| Failed)?;
            let id = plan.app;
            publish(&file, before, plan, &exe, &dir, || {
                !running() && user.same(false)
            })
            .map_err(|_| {
                if catalog::shortcut_recovery_pending(&file).unwrap_or(true) {
                    RecoveryRequired
                } else if running() {
                    Busy
                } else {
                    Failed
                }
            })?;
            Ok(id)
        }
    })?;
    if !user.same(online) {
        return Err(Unverified);
    }
    match art::install_at(&file, &exe) {
        Ok(_) => Ok(result),
        Err(_) => Ok((Artwork, result.1)),
    }
}
fn ask_retry(status: Status) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IDRETRY, MB_ICONQUESTION, MB_RETRYCANCEL, MB_SETFOREGROUND, MessageBoxW,
    };
    let prefix = if status == Status::RecoveryRequired {
        "检测到上次登记中断。请暂勿添加新入口，退出 Steam 后可核对备份并恢复原库。"
    } else if status == Status::Busy {
        "Steam 正在运行，暂时无法直接添加或更新入口。"
    } else {
        "尚未确认 Steam 已保存入口。请先检查库中是否已有 SISR Studio。"
    };
    let msg = format!(
        "{prefix}\n\n请先保存游戏并从 Steam 菜单正常退出客户端，再点击「重试」。\n点击「取消」可跳过登记，程序已经安装。"
    );
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide(&msg).as_ptr(),
            wide("添加到 Steam 库").as_ptr(),
            MB_RETRYCANCEL | MB_ICONQUESTION | MB_SETFOREGROUND,
        ) == IDRETRY
    }
}

// Keep the original interactive account and Steam root for the lifetime of the
// installer, even when ActiveUser becomes zero after a normal client exit.
fn transaction(
    started_online: bool,
    user: &account::Account,
    mut run: impl FnMut(&account::Account, bool) -> Status,
    mut retry: impl FnMut(Status) -> bool,
    mut online: impl FnMut() -> bool,
) -> Status {
    let mut status = run(user, started_online);
    let mut offline_attempted = !started_online;
    while (matches!(status, Status::Busy | Status::Unverified)
        || (status == Status::RecoveryRequired && !offline_attempted))
        && retry(status)
    {
        if online() {
            if status != Status::RecoveryRequired {
                status = Status::Busy;
            }
        } else {
            offline_attempted = true;
            status = run(user, false);
        }
    }
    status
}
pub fn setup() -> i32 {
    let online = running();
    let user = match account::resolve(online) {
        Ok(user) => user,
        Err(s) => return s as i32,
    };
    transaction(
        online,
        &user,
        |owner, live| match register_for(owner, live, true) {
            Ok((status, _)) | Err(status) => status,
        },
        ask_retry,
        running,
    ) as i32
}
pub fn register_offline() -> Res<u64> {
    let online = running();
    match account::resolve(online).and_then(|user| register_for(&user, online, false)) {
        Ok((_, id)) => Ok(((id as u64) << 32) | (2 << 24)),
        Err(Status::Busy) => Err("请完全退出 Steam 后再添加入口".into()),
        Err(Status::NoSteam) => Err("未在当前 Windows 用户下找到 Steam".into()),
        Err(Status::NoAccount) => Err("未确认目标账号，请先登录 Steam".into()),
        Err(Status::RecoveryRequired) => {
            Err("检测到 .sisr-shortcuts.original，请退出 Steam 并核对原库备份，暂勿重建入口".into())
        }
        Err(Status::Conflict) => Err("快捷方式文件损坏、入口冲突或有自定义设置，未覆盖".into()),
        Err(_) => Err("未能验证 Steam 快捷方式，请检查文件权限或账号".into()),
    }
}

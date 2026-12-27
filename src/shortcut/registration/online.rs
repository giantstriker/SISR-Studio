//! Use the running client only when its existing bridge is available. Never
//! enable debugging, retry AddShortcut, or patch a live shortcuts.vdf.
use super::{Status, account::Account, backups, format, read_optional};
use crate::catalog;
use serde_json::json;
use std::{fs, io::Write, path::Path, time::Duration};

fn owner_tag(name: &str) -> u32 {
    name.bytes().fold(2166136261u32, |n, b| {
        (n ^ u32::from(b)).wrapping_mul(16777619)
    })
}

pub(super) fn submit(
    user: &Account,
    file: &Path,
    exe: &Path,
    plan: &format::Plan,
    old: Option<&[u8]>,
) -> Result<u32, Status> {
    use Status::*;
    if !user.root.join(".cef-enable-remote-debugging").is_file()
        || !catalog::steam()
            .is_some_and(|s| s.as_os_str().eq_ignore_ascii_case(user.root.as_os_str()))
        || catalog::active() != 0
        || !user.name.is_ascii()
    {
        return Err(Busy);
    }
    if let Some(bytes) = old {
        let dir = backups().map_err(|_| Failed)?;
        let _guards = catalog::pin_directories(&dir, true).map_err(|_| Failed)?;
        let dst = dir.join(format!(
            "shortcuts-online-{}-{}.vdf",
            std::process::id(),
            crate::version()
        ));
        let mut out = fs::File::create_new(&dst).map_err(|_| Failed)?;
        out.write_all(bytes)
            .and_then(|()| out.sync_all())
            .map_err(|_| Failed)?;
        if read_optional(&dst, format::MAX_BYTES)
            .map_err(|_| Failed)?
            .as_deref()
            != Some(bytes)
        {
            return Err(Failed);
        }
    }
    if !user.same(true)
        || read_optional(file, format::MAX_BYTES)
            .map_err(|_| Busy)?
            .as_deref()
            != old
    {
        return Err(Busy);
    }
    let args = json!({
        "owner":owner_tag(&user.name),"ids":plan.ids,"aliases":super::super::TITLES,
        "name":plan.title,"exe":exe.to_str().ok_or(Failed)?,
        "folder":exe.parent().and_then(Path::to_str).ok_or(Failed)?,
        "previous":plan.old_exe.as_ref().map(|e|json!({"id":plan.app,"exe":e,"folder":plan.old_start,"args":plan.old_args})),
    });
    let result = crate::steam::submit_shortcut(user.id, args).map_err(|_| Unverified)?;
    if result["skipped"] == true {
        return Err(Busy);
    }
    let id = result["app"]
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .filter(|&i| i >= 0x80000000)
        .ok_or(Unverified)?;
    if result["ok"] != true
        || plan.old_exe.is_some() && id != plan.app
        || plan.old_exe.is_none() && plan.ids.contains(&id)
    {
        return Err(Unverified);
    }
    for attempt in 0..21 {
        if attempt != 0 {
            std::thread::sleep(Duration::from_millis(180));
        }
        if catalog::input_account() != user.id {
            return Err(Unverified);
        }
        if let Ok(Some(bytes)) = read_optional(file, format::MAX_BYTES)
            && format::verify(&bytes, exe, id, &plan.title).is_ok()
        {
            return Ok(id);
        }
    }
    Err(Unverified)
}

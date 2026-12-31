//! Give a connected Gordon its own empty Steam desktop selection. Never
//! rewrite a user's layout, the Steam installation, or a type-wide default.
use super::{Res, Studio, Value, catalog, desktop, json, request_input};
use crate::{hid::gordon, vdf};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

const APP: u32 = 413080;
const STEM: &str = "_studio_gordon_empty";
const EMPTY: &str = r#""controller_mappings"
{
    "version" "3"
    "revision" "1"
    "title" "SISR Studio - Empty Desktop"
    "controller_type" "controller_steamcontroller_gordon"
    "group" { "id" "0" "mode" "switches" "inputs" {} }
    "preset" {
        "id" "0" "name" "Default"
        "group_source_bindings" { "0" "switch active" }
    }
    "settings" {}
}
"#;

fn already_empty(text: &str) -> Res<bool> {
    let root = vdf::read(text)?;
    let kind = root.text("controller_type");
    if !kind.is_empty() && kind != gordon::TYPE {
        return Err("桌面布局手柄类型不匹配".into());
    }
    if root.get("preset").is_none() {
        return Err("未找到桌面布局操作集".into());
    }
    for set in root.all("preset") {
        if set.get("switch_bindings").is_some() {
            return Ok(false);
        }
        let links = set
            .get("group_source_bindings")
            .ok_or("桌面布局输入组无效")?;
        for entry in &links.children {
            let words = entry
                .value
                .as_deref()
                .unwrap_or("")
                .split_whitespace()
                .collect::<Vec<_>>();
            if words.get(1) == Some(&"inactive") {
                continue;
            }
            if words != ["switch", "active"] {
                return Ok(false);
            }
            let Some(group) = root.all("group").find(|g| g.text("id") == entry.name) else {
                return Ok(false);
            };
            if group.text("mode") != "switches" || has_binding(group) {
                return Ok(false);
            }
        }
    }
    Ok(true)
}
fn has_binding(entry: &vdf::Entry) -> bool {
    (entry.name.eq_ignore_ascii_case("binding") && !entry.value.as_deref().unwrap_or("").is_empty())
        || entry.children.iter().any(has_binding)
}

// Only resolve files in this account's desktop folder, or Valve's built-in template.
fn source(dir: &Path, url: &str, steam: &Path) -> Res<PathBuf> {
    let raw = url.trim().replace('\\', "/").to_lowercase();
    if matches!(
        raw.as_str(),
        "default://desktop"
            | "default://413080"
            | "local://controller_base/desktop_steamcontroller_gordon.vdf"
    ) {
        return Ok(steam.join("controller_base/desktop_steamcontroller_gordon.vdf"));
    }
    let decoded = super::decode_layout_url(&raw)
        .ok_or("无效的桌面布局地址")?
        .to_lowercase();
    let stem = super::layout_url_stem(&decoded, "413080", dir).ok_or("无法确认当前桌面布局文件")?;
    if stem == "." || stem == ".." || stem.contains('%') || stem.contains('/') {
        return Err("无效的桌面布局文件名".into());
    }
    Ok(dir.join(format!("{stem}.vdf")))
}

// Content-addressed snapshots: never truncate a file, even on a hash collision.
fn publish(path: &Path, bytes: &[u8]) -> Res<()> {
    if !catalog::snapshot::safe_path(path) {
        return Err("桌面布局路径不安全".into());
    }
    if !path.exists() {
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut f = fs::File::create_new(&tmp).map_err(|e| e.to_string())?;
        let result = f.write_all(bytes).and_then(|_| f.sync_all());
        drop(f);
        if let Err(e) = result.and_then(|_| catalog::publish_absent(&tmp, path)) {
            let _ = fs::remove_file(tmp);
            if !path.exists() {
                return Err(e.to_string());
            }
        }
    }
    if !catalog::snapshot::safe_path(path) || fs::read(path).map_err(|e| e.to_string())? != bytes {
        return Err("桌面布局文件已变化，未覆盖".into());
    }
    Ok(())
}
fn prepare(dir: &Path, backups: &Path, original: &Path) -> Res<bool> {
    if !catalog::snapshot::safe_path(original)
        || !catalog::snapshot::safe_path(dir)
        || !catalog::snapshot::safe_path(backups)
    {
        return Err("桌面布局路径不安全".into());
    }
    let bytes = fs::read(original).map_err(|e| e.to_string())?;
    let text = std::str::from_utf8(&bytes).map_err(|_| "桌面布局编码无效")?;
    if already_empty(text)? {
        return Ok(false);
    }
    fs::create_dir_all(backups).map_err(|e| e.to_string())?;
    let backup = backups.join(format!(
        "controller_steamcontroller_gordon-{:08x}.vdf",
        crc32fast::hash(&bytes)
    ));
    publish(&backup, &bytes)?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    publish(&dir.join(format!("{STEM}.vdf")), EMPTY.as_bytes())?;
    if fs::read(original).map_err(|e| e.to_string())? != bytes {
        return Err("桌面布局已变化".into());
    }
    Ok(true)
}
fn apply(account: u32, id: &str) -> Res<bool> {
    let _lock = super::SUBMIT.lock().map_err(|_| "Steam 同步已中断")?;
    let stable = || {
        account != 0
            && catalog::input_account() == account
            && gordon::devices().iter().any(|d| d.0 == id)
    };
    if !stable() {
        return Err("手柄列表已变化".into());
    }
    let call = |mut gate: Value| {
        gate["deviceCheck"] = json!({"vid":0x28de,"pid":0x1102,"token":id,"serial":""});
        gate["protectEditor"] = json!(true);
        gate["gordonDesktop"] = json!(true);
        gate["desktopAccount"] = json!(account);
        request_input(APP, None, None, Some(gate), None)
    };
    let check = call(json!({"inspectMirror":true}))?;
    if check["disabled"] == true {
        return Ok(false);
    }
    let guard = &check["mirrorGuard"];
    if check["gordon"] != true || !guard["identity"].is_string() || !stable() {
        return Err("未确认一代手柄桌面布局".into());
    }
    let url = guard["url"].as_str().ok_or("缺少桌面布局地址")?;
    let dir = catalog::apps().ok_or("Steam 账号不可用")?.join("413080");
    let original = source(&dir, url, &catalog::steam().ok_or("找不到 Steam")?)?;
    let backups = desktop::backup_dir()
        .join("SteamDesktop")
        .join(account.to_string());
    if !stable() || dir.parent() != catalog::apps().as_deref() {
        return Err("Steam 账号已切换".into());
    }
    if !prepare(&dir, &backups, &original)? {
        return Ok(false);
    }
    if !stable() {
        return Err("手柄列表已变化".into());
    }
    let reply = call(
        json!({"physicalMirror":true,"mirrorGuard":guard,"controllerType":gordon::TYPE,
        "stem":STEM,"cloud":format!("usercloud://413080/{STEM}")}),
    )?;
    if reply["applied"] == true && reply["verified"] == true {
        Ok(true)
    } else {
        Err("Steam 未确认空白桌面布局".into())
    }
}

#[derive(Default)]
pub(crate) struct Watch {
    key: Option<(u32, String)>,
    task: Option<thread::JoinHandle<Res<bool>>>,
    next: Option<Instant>,
    tries: u8,
    done: bool,
}
impl Watch {
    pub(crate) fn poll(&mut self, w: &Studio) {
        let now = Instant::now();
        if self.next.is_some_and(|next| now < next) {
            return;
        }
        self.next = Some(now + Duration::from_secs(1));
        if self.task.as_ref().is_some_and(|t| !t.is_finished()) {
            return;
        }
        let pads = gordon::devices();
        let key = if let [(id, _)] = pads.as_slice() {
            let account = catalog::input_account();
            (account != 0).then(|| (account, id.clone()))
        } else {
            None
        };
        if key != self.key {
            self.key = key;
            self.done = false;
            self.tries = 0;
            self.task = None;
        }
        let Some((account, id)) = self.key.clone() else {
            return;
        };
        if self.done {
            return;
        }
        if let Some(t) = self.task.take() {
            match t.join() {
                Ok(Ok(changed)) => {
                    self.done = true;
                    if changed {
                        crate::notify(w, 1, "一代手柄桌面布局已备份并停用")
                    }
                    return;
                }
                _ if self.tries >= 5 => {
                    self.done = true;
                    crate::notify(
                        w,
                        -1,
                        "未能停用一代手柄桌面布局，请关闭 Steam 布局编辑器并重新连接",
                    );
                    return;
                }
                _ => {
                    self.next = Some(now + Duration::from_secs(3));
                    return;
                }
            }
        }
        self.tries += 1;
        self.task = Some(thread::spawn(move || apply(account, &id)));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_resolve_desktop_paths() {
        let dir = Path::new("D:/Steam/config/413080");
        let steam = Path::new("D:/Steam");
        assert_eq!(
            source(
                dir,
                "autosave://D:/Steam/config/413080/controller_steamcontroller_gordon.vdf",
                steam
            )
            .unwrap(),
            dir.join("controller_steamcontroller_gordon.vdf")
        );
        for url in [
            "usercloud://413090/test",
            "usercloud://413080/../test",
            "usercloud://413080/a%2fb",
            "autosave://D:/Other/config/413080/test.vdf",
            "local://controller_base/other.vdf",
        ] {
            assert!(source(dir, url, steam).is_err());
        }
    }
    #[test]
    fn dormant_mappings_and_empty_switch_are_already_blank() {
        let manual = r#"controller_mappings {
            group { id 10 mode gyro_to_mouse inputs { a { binding "key_press F" } } }
            group { id 7 mode switches inputs { left_bumper { activators {} } } }
            preset { id 0 group_source_bindings { 7 "switch active" 10 "gyro inactive" } }
        }"#;
        assert!(already_empty(manual).unwrap());
        assert!(!already_empty(&manual.replace("gyro inactive", "gyro active")).unwrap());
        assert!(
            !already_empty(&manual.replace("activators {}", "activators { binding X }")).unwrap()
        );
        assert!(already_empty(EMPTY).unwrap());
        assert!(already_empty(&EMPTY.replace(gordon::TYPE, "controller_ps4")).is_err());
    }
    #[test]
    fn backup_before_publish_and_never_replace_original_or_edited_copy() {
        let base = std::env::temp_dir().join(format!(
            "sisr-gordon-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&base).unwrap();
        let dir = base.join("413080");
        let backup = base.join("backup");
        let orig = base.join("original.vdf");
        let data = EMPTY.replace("switch active", "gyro active");
        fs::write(&orig, &data).unwrap();
        fs::write(&backup, "blocked").unwrap();
        assert!(prepare(&dir, &backup, &orig).is_err());
        assert!(!dir.exists());
        fs::remove_file(&backup).unwrap();
        assert!(prepare(&dir, &backup, &orig).unwrap());
        assert!(prepare(&dir, &backup, &orig).unwrap());
        let copy = dir.join(format!("{STEM}.vdf"));
        assert!(!prepare(&dir, &backup, &copy).unwrap());
        let files = fs::read_dir(&backup)
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(fs::read_to_string(files[0].path()).unwrap(), data);
        fs::write(&copy, "customized").unwrap();
        assert!(prepare(&dir, &backup, &orig).is_err());
        assert_eq!(fs::read_to_string(&copy).unwrap(), "customized");
        assert_eq!(fs::read_to_string(&orig).unwrap(), data);
        fs::remove_dir_all(base).unwrap();
    }
}

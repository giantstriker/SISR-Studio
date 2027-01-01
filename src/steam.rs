//! Steam Input bridge. Only talk to Steam's local SharedJSContext when already enabled.
use crate::{catalog, desktop, ui::Studio};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

mod controller;
pub(crate) mod gordon_desktop;
// 二代仅开放离线解析，尚未接入设备枚举或自动应用。见 docs/TRITON.md。
pub(crate) mod triton;
#[cfg(test)]
mod focus_test;
mod mirror;
mod output_retry;
pub(crate) mod relay_xbox;
pub(crate) mod polling;
mod retry;
mod transport;
use controller::{controller_type_mismatched, friendly_controller_type, target_controller_type};
use mirror::{cleanup_stale_internal_files, is_physical_mirror_stem};
use transport::request_input;
type Res<T> = Result<T, String>;

pub(crate) fn submit_shortcut(account:u32, registration:Value)->Res<Value>{
    request_input(account,None,None,Some(json!({"studioShortcut":registration})),None)
}
// Compare the saved VDF with the active groups exposed by Steam's configurator.
// These are source/mode enum values, not the capability bit masks. Send only
// numeric identifiers, never commands, labels, or other layout contents.
fn source_modes(text: &str) -> Res<Vec<(u32, u8, u8, bool)>> {
    let root = crate::vdf::read(text)?;
    let groups: std::collections::HashMap<_, _> = root
        .all("group")
        .map(|g| (g.text("id"), g.text("mode")))
        .collect();
    let mut modes = Vec::new();
    for preset in root.all("preset") {
        let Ok(id) = preset.text("id").parse::<u32>() else {
            continue;
        };
        let Some(links) = preset.get("group_source_bindings") else {
            continue;
        };
        for link in &links.children {
            let mut parts = link.value.as_deref().unwrap_or_default().split_whitespace();
            let source = match parts.next() {
                Some("left_trackpad") => 1,
                Some("right_trackpad") => 2,
                Some("joystick") => 3,
                Some("center_trackpad") => 11,
                Some("right_joystick") => 12,
                _ => continue,
            };
            // Only emit trackpad modes for trackpad-equipped controller types
            // (empty controller_type in synthetic test VDFs is left unfiltered).
            let ct = root.text("controller_type").trim().to_ascii_lowercase();
            if matches!(source, 1 | 2 | 11)
                && !ct.is_empty()
                && !matches!(
                    ct.as_str(),
                    "controller_ps4"
                        | "controller_ps5"
                        | "controller_ps5_edge"
                        | "controller_steamcontroller_gordon"
                        | "controller_neptune"
                )
            {
                continue;
            }
            if parts.next() != Some("active") {
                continue;
            }
            let shifted = match (parts.next(), parts.next()) {
                (None, None) => false,
                (Some("modeshift"), None) => true,
                _ => continue,
            };
            let mode = match groups.get(link.name.as_str()).copied() {
                Some("dpad") => 1,
                Some("four_buttons") => 3,
                Some("absolute_mouse") => 4,
                Some("joystick_move") => 6,
                Some("joystick_mouse") => 7,
                Some("joystick_camera") => 8,
                Some("scrollwheel") => 9,
                Some("touch_menu") => 11,
                Some("mouse_joystick") => 12,
                Some("mouse_region") => 13,
                Some("radial_menu") => 14,
                Some("single_button") => 15,
                Some("flickstick") => 17,
                Some("2dscroll") => 18,
                Some("hotbar" | "hotbar_menu") => 19,
                Some("disabled") => 20,
                _ => continue,
            };
            modes.push((id, source, mode, shifted));
        }
    }
    Ok(modes)
}
fn preset_names(text: &str) -> Res<std::collections::HashMap<String, String>> {
    let root = crate::vdf::read(text)?;
    let mut names = std::collections::HashMap::new();
    for preset in root.all("preset") {
        if let Ok(id) = preset.text("id").parse::<u32>() {
            let name = preset.text("name").trim();
            if !name.is_empty() {
                names.insert(id.to_string(), name.to_owned());
            }
        }
    }
    Ok(names)
}
// Only accept a fresh activation for this controller, app and exact layout.
fn activation(lines: &str, app: u32, index: u64, url: &str) -> bool {
    let normalized = url.replace('\\', "/").to_lowercase();
    let Some(file) = normalized
        .strip_prefix("autosave://")
        .or_else(|| normalized.strip_prefix("usercloud://"))
    else {
        return false;
    };
    let mut matched = false;
    let mut active = false;
    for line in lines.lines() {
        if let Some(row) = line
            .split_once("SetSelectedConfigForApp - idx ")
            .map(|(_, row)| row)
        {
            matched = row.starts_with(&format!("{index} app: "))
                && row
                    .replace('\\', "/")
                    .to_lowercase()
                    .split_once(" cloud_")
                    .is_some_and(|(_, tail)| tail.rsplitn(3, ' ').nth(2) == Some(file));
            active = false;
        } else if matched
            && line
                .trim_end()
                .ends_with(&format!("modify active mapping in-place {index} {app}"))
        {
            active = true;
        }
    }
    active
}
#[test]
fn fresh_activation_must_match_device_app_and_path() {
    let line = "SetSelectedConfigForApp - idx 0 app: test, 0 CLOUD_test/name 0 0\nHID: Add to Config Cache - modify active mapping in-place 0 42";
    assert!(activation(line, 42, 0, "usercloud://test/name"));
    assert!(!activation(line, 43, 0, "usercloud://test/name"));
    assert!(!activation(line, 42, 1, "usercloud://test/name"));
    assert!(!activation(line, 42, 0, "usercloud://test/nam"));
    assert!(!activation(
        &line.replace("test/name", "test/name copy"),
        42,
        0,
        "usercloud://test/name"
    ));
    assert!(!activation(
        &format!("{line}\nSetSelectedConfigForApp - idx 0 app: test, 0 CLOUD_other 0 0"),
        42,
        0,
        "usercloud://test/name"
    ));
}

// A per-game override belongs to the app, not a controller or the currently
// selected editor. Restore must still work after the game and pad disappear.
fn game_preference(id: u32, change: Option<(i32, i32)>) -> Res<i32> {
    if catalog::game_id(id).is_none() {
        return Err("无效的 Steam 游戏编号，未更改输入设置。".into());
    }
    let choice = match change {
        None => json!({"gameOverride":"read"}),
        Some((expected @ 0..=2, value @ 0..=2)) => {
            json!({"gameOverride":"set","expected":expected,"value":value})
        }
        Some(_) => return Err("无效的 Steam 输入覆盖值。".into()),
    };
    let result = request_input(id, None, None, Some(choice), None)?;
    if result["changed"] == true {
        return Err("游戏的 Steam 输入设置已被修改，已保留最新设置。".into());
    }
    let value = result["value"].as_i64().filter(|v| (0..=2).contains(v));
    if result["ok"] != true || result["app"].as_u64() != Some(u64::from(id)) {
        return Err("Steam 未确认该游戏的输入设置。".into());
    }
    let value = value.ok_or("Steam 返回了未知的游戏输入设置。")? as i32;
    if change.is_some_and(|(expected, target)| {
        result["prior"].as_i64() != Some(i64::from(expected)) || value != target
    }) {
        return Err("Steam 回读的游戏输入设置与请求不一致。".into());
    }
    Ok(value)
}

/// Steam per-game preference. 0 disables, 1 inherits defaults, 2 enables.
pub fn game_override(id: u32) -> Res<i32> {
    game_preference(id, None)
}

pub fn set_game_override(id: u32, expected: i32, value: i32) -> Res<()> {
    game_preference(id, Some((expected, value))).map(|_| ())
}

#[test]
fn invalid_game_overrides_never_contact_steam() {
    for id in [0, 769, 241100, 413080, 413090, 0x80000000, u32::MAX] {
        assert!(game_override(id).is_err());
        assert!(set_game_override(id, 1, 0).is_err());
    }
    assert!(set_game_override(42, -1, 0).is_err());
    assert!(set_game_override(42, 1, 3).is_err());
}

fn ensure_game_input(id: u32, guard: Option<&Value>) -> Res<Value> {
    let _guard = crate::isolation::game_edit()?;
    // After hot-swapping physical controllers, Windows HID detects the new pad
    // immediately while Steam's ControllerStore needs ~1-3s to finish enumerating it.
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut choice = json!({"gameInput":true,"protectEditor":true});
    if let Some(current) = guard {
        choice["primaryGuard"] = current.clone();
    }
    loop {
        let result = request_input(id, None, None, Some(choice.clone()), None)?;
        if result["connected"] == false {
            if Instant::now() < deadline && catalog::still_selected(id) {
                std::thread::sleep(Duration::from_millis(400));
                continue;
            }
            return Err("Steam 未识别到本地实体手柄，未提交布局".into());
        }
        if result["ok"] != true || !result["physical"].is_string() || !catalog::still_selected(id) {
            return Err("未能确认所选游戏已启用 Steam Input，未提交布局".into());
        }
        return Ok(result["physical"].clone());
    }
}

// Serialize explicit selections and background mirror repairs, but never
// wait on this lock on the UI thread. A canceled job must not run after a newer one.
static SUBMIT: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(crate) fn switch_physical(
    game: bool, version: u64, previous: Option<Value>, next: Value, commit: impl FnOnce() -> Res<()>
) -> Res<()> {
    let _serial = SUBMIT.lock().map_err(|_| "Steam 同步已中断")?;
    let Some(id) = app(game) else {
        if game { return commit(); }
        return Err("未在 Steam 库中找到「SISR Studio」快捷方式".into());
    };
    let stable = || version == crate::physical::revision() && app(game) == Some(id)
        && !crate::hid::mapped::source_bridge() && !crate::hid::switcher::transitioning();
    if !stable() { return Err("手柄列表已变化，请重新选择".into()); }
    let probe = request_input(id,None,None,Some(json!({
        "checkPhysical":true,"deviceCheck":next,"protectEditor":true
    })),None)?;
    if probe["editorBusy"] == true { return Err("请关闭 Steam 布局窗口".into()); }
    if probe["ambiguousPhysical"] == true {
        return Err("Steam 无法区分这些同型号手柄，已取消切换".into());
    }
    if probe["physicalReady"] != true || !stable() {
        return Err("Steam 尚未识别选中的真实手柄，请稍后重试".into());
    }
    if let Some(old) = previous {
        let released = request_input(id,None,None,Some(json!({
            "releasePhysical":true,"global":!game,"protectEditor":true,"deviceCheck":old
        })),None)?;
        if released["released"] != true || !stable() {
            return Err("上一只手柄的原生布局未确认恢复，已取消切换".into());
        }
    }
    commit()
}

#[derive(Clone, Default)]
struct WritePermit(std::sync::Arc<std::sync::atomic::AtomicBool>);
impl WritePermit {
    fn valid(&self) -> bool {
        !self.0.load(std::sync::atomic::Ordering::Acquire)
    }

    fn renew(&mut self) {
        if let Some(flag) = std::sync::Arc::get_mut(&mut self.0) {
            *flag.get_mut() = false;
        } else {
            self.0.store(true, std::sync::atomic::Ordering::Release);
            *self = Self::default();
        }
    }
}

#[derive(Clone, Copy)]
struct Layout<'a> {
    path: &'a Path,
    text: &'a str,
    permit: &'a WritePermit,
    // An in-flight relay must still correspond to the exact source revision.
    source: Option<(&'a Path, &'a str)>,
}

impl Layout<'_> {
    fn current(&self) -> bool {
        let same = |path: &Path, expected: &str| {
            !path.is_symlink() && std::fs::read(path).is_ok_and(|data| data == expected.as_bytes())
        };
        self.permit.valid()
            && same(self.path, self.text)
            && self.source.is_none_or(|(p, text)| same(p, text))
    }
}
fn obsolete() -> Value {
    json!({"connected":true,"preferSteam":true,"applied":false,"verified":false,"fileChanged":true})
}

fn submit_layout(
    id: u32,
    src: &Path,
    expected: &str,
    target: Option<i32>,
    permit: &WritePermit,
    active: &Value,
) -> Res<Value> {
    let primary = primary_guard(active)?;
    let mut layout = Layout {
        path: src,
        text: expected,
        source: None,
        permit,
    };
    if !layout.current() {
        return Ok(obsolete());
    }
    let healed;
    if !catalog::is_internal_layout(src)
        && crate::motion_ms::owns_steam_mapping()
        && let Ok((converted, true)) = crate::motion_ms::enforce_vdf_lossless_base(expected)
    {
        catalog::replace_gyro_base(src, expected.to_owned(), converted.clone())?;
        healed = converted;
        layout.text = &healed;
    }
    let mut gate = json!({"primaryGuard":primary});
    if target.is_none() {
        gate["physical"] = ensure_game_input(id, Some(primary))?;
        return request_input(id, Some(layout), None, Some(gate), None);
    }
    {
        if let Some(dir) = src.parent() {
            cleanup_stale_internal_files(dir);
        }
        let mut res = request_input(id, Some(layout), None, Some(gate), target);
        if res
            .as_ref()
            .is_ok_and(|v| v["applied"] == true && v["verified"] == true)
            && layout.current()
            && let Some(reply) = mirror::submit(id, layout, false, active.get("mirrorGuard"))
            && let Ok(ref mut val) = res
        {
            merge_mirror_reply(val, reply);
        }
        if !layout.current() {
            return Ok(obsolete());
        }
        res
    }
}

// Do not let the virtual selection mask a failed or interrupted relay update.
// Preserve the primary result for diagnostics but suppress the success UI.
fn merge_mirror_reply(primary: &mut Value, reply: Res<Value>) {
    match reply {
        Ok(v) if v["mirrorConflict"] == true => primary["mirrorConflict"] = json!(true),
        Ok(v) if v["editorBusy"] == true => primary["editorBusy"] = json!(true),
        Ok(v) if v["preferSteam"] == true || v["mirrorChanged"] == true => {
            primary["preferSteam"] = json!(true);
        }
        Ok(v) if v["applied"] == true && v["verified"] == true => {
            primary["mirrorSynced"] = json!(true);
            primary["mirrorActivated"] = json!(v["activated"] == true);
            return;
        }
        _ => primary["mirrorUnconfirmed"] = json!(true),
    }
    primary["verified"] = json!(false);
}

pub fn enable_empty_game(u: &Studio, id: u32) {
    use slint::ComponentHandle;
    let weak = u.as_weak();
    thread::spawn(move || {
        let result = ensure_game_input(id, None);
        let _ = weak.upgrade_in_event_loop(move |w| {
            if w.get_game_mode()
                && w.get_layout_game_id() == id as i32
                && w.get_sync_result() == 0
                && !w.get_dirty()
                && catalog::still_selected(id)
            {
                match result {
                    Err(e) => crate::notify(&w, -1, e),
                    Ok(_) => w.set_status("已启用 Steam Input，请创建或导入游戏布局。".into()),
                }
            }
        });
    });
}

#[test]
#[ignore = "Changes Steam Input for the explicitly requested running game"]
fn live_game_input() {
    let id: u32 = std::env::var("STUDIO_TEST_GAME_ID")
        .unwrap()
        .parse()
        .unwrap();
    catalog::select_game(id).unwrap();
    assert!(catalog::still_selected(id));
    let path = catalog::preferred(true).unwrap();
    let read = |app| request_input(app, None, None, Some(json!({"gate":"read"})), None).unwrap();
    let controls = || [824270, 413080, 413090, 2970255736].map(read);
    let before = controls();
    println!(
        "controls={before:?} game={} file={:?}",
        read(id),
        path.file_name()
    );
    let text = std::fs::read_to_string(&path).unwrap();
    let result = guarded_submit(id, &path, None, &text, false, &WritePermit::default());
    println!("game={} result={result:?}", read(id));
    assert_eq!(controls(), before);
    assert_eq!(read(id)["prior"], 2);
    assert_eq!(result.unwrap()["verified"], true);
}

pub fn app(game: bool) -> Option<u32> {
    if game {
        catalog::selected_game()
    } else {
        desktop::shortcut_id()?.parse().ok()
    }
}
pub fn probe() -> String {
    let Some(id) = app(false) else {
        return "未在 Steam 库中找到「SISR Studio」快捷方式".into();
    };
    let mut report = vec![];
    for (mode, name) in ["Xbox", "PS", "NS"].iter().enumerate() {
        match request_input(id, None, None, None, Some(mode as i32)) {
            Ok(v) if v["connected"] == true => report.push(format!(
                "{name} 活动布局 {}",
                v["url"].as_str().is_some_and(|s| !s.is_empty())
            )),
            Ok(_) => (),
            Err(e) => return e,
        }
    }
    format!(
        "Steam Input · 虚拟手柄 {} · {}",
        report.len(),
        report.join(" / ")
    )
}
// A source can be absent indefinitely (e.g. a keyboard-only Steam mapping).
// Only spend the Steam enumeration budget while the relay has a live pad.
#[derive(Default)]
enum OutputWait {
    #[default]
    Idle,
    Source {
        check: Instant,
    },
    Steam {
        start: Instant,
        next: Instant,
    },
}
impl OutputWait {
    fn deferred(&self) -> bool {
        matches!(self, Self::Source { .. })
    }
    fn due(&self, now: Instant) -> bool {
        match self {
            Self::Idle => true,
            Self::Source { check } => now >= *check,
            Self::Steam { next, .. } => now >= *next,
        }
    }
    fn observe(&mut self, ready: bool, now: Instant) {
        if !ready {
            *self = Self::Source {
                check: now + Duration::from_millis(150),
            };
        } else if !matches!(self, Self::Steam { .. }) {
            *self = Self::Steam {
                start: now,
                next: now,
            };
        }
    }
    fn retry_unseen(&mut self, reply: &Res<Value>, now: Instant) -> bool {
        let Self::Steam { start, next } = self else {
            return false;
        };
        let elapsed = now.saturating_duration_since(*start);
        if elapsed >= Duration::from_secs(9)
            || !reply.as_ref().is_ok_and(|v| {
                v["notEnumerated"] == true && v["virtualMissing"] == true && v["connected"] == false
            })
        {
            return false;
        }
        // The JS guard returns notEnumerated only before SetSelectedConfigForApp.
        // Never replay a rejected or unverified write during discovery.
        *next = now
            + Duration::from_millis(if elapsed < Duration::from_secs(2) {
                250
            } else {
                700
            });
        true
    }
}
fn output_ready(running: bool, stopping: bool, stage: i32) -> bool {
    running && !stopping && stage == 4
}
// Device names belong to an output session, even when there is no editable layout.
#[derive(Default)]
pub struct VirtualName {
    mode: Option<i32>,
    task: Option<thread::JoinHandle<bool>>,
    next: Option<Instant>,
    attempts: usize,
}
impl VirtualName {
    pub fn poll(&mut self, u: &Studio) {
        let mode = (!u.get_game_mode()
            && u.get_target_mode() < 0
            && output_ready(u.get_running(), u.get_stopping(), u.get_output_stage()))
        .then(|| crate::ps::active(u.get_mode()));
        if mode != self.mode {
            *self = Self {
                mode,
                ..Default::default()
            };
        }
        let Some(mode) = mode else { return };
        if let Some(task) = &self.task {
            if !task.is_finished() {
                return;
            }
            if self.task.take().unwrap().join().unwrap_or(false) {
                self.attempts = 0;
                self.next = Some(Instant::now() + Duration::from_secs(30));
            }
        }
        if self.next.is_some_and(|t| t > Instant::now()) {
            return;
        }
        let delay = [1, 2, 4, 8, 30][self.attempts.min(4)];
        self.attempts += 1;
        self.next = Some(Instant::now() + Duration::from_secs(delay));
        self.task = Some(thread::spawn(move || {
            app(false)
                .and_then(|id| request_input(id, None, Some(mode), None, None).ok())
                .is_some_and(|v| v["renamed"] == true || v["custom"] == true)
        }));
    }
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn modified(path: &Path) -> Option<std::time::SystemTime> {
    path.metadata().ok()?.modified().ok()
}
pub(crate) fn is_newer_than(candidate: &Path, reference: &Path) -> bool {
    matches!((modified(candidate),modified(reference)),(Some(a),Some(b)) if a>b)
}

type Candidate = (PathBuf, String, bool);
// A named destination is usually newer immediately after importing an
// autosave. For a pending recovery both sides must still be present or the
// only active side must itself be the observed source. Never accept a third.
fn recovery_candidate<'a>(current:Option<&Path>, peer:Option<&Path>, source:Option<&'a Candidate>, output:Option<&'a Candidate>) -> Option<&'a Candidate> {
    let dest=current?;
    let expected=peer.unwrap_or(dest);
    let mut found=None;
    for c in source.into_iter().chain(output) {
        if c.0==expected && (peer.is_none() || c.2) {
            // The same physical file can be advertised via two URL schemes.
            if c.2 || found.is_none(){found=Some(c);}
        }
        else if c.0!=dest {return None;}
    }
    found
}
fn newest_peer(
    source: Option<Candidate>,
    output: Option<Candidate>,
) -> Result<(Option<Candidate>, Option<Candidate>), String> {
    if let (Some((sp, _, _)), Some((vp, _, _))) = (&source, &output)
        && sp != vp
    {
        match (modified(sp), modified(vp)) {
            (Some(a), Some(b)) if a > b => return Ok((source, None)),
            (Some(a), Some(b)) if b > a => return Ok((None, output)),
            _ => return Err("两份 Steam 布局的时间相同或不可用，已暂停自动覆盖".into()),
        }
    }
    Ok((source, output))
}
// A delayed Studio save would otherwise give an old draft a new file timestamp.
fn resume_draft(
    ed: &mut crate::Editor,
    candidate: &Candidate,
    mode: i32,
    game: bool,
    backups: &Path,
) -> Result<bool, String> {
    let (path, _, auto) = candidate;
    let cur = ed.path.as_deref().ok_or("缺少当前布局")?;
    if path.as_os_str().eq_ignore_ascii_case(cur.as_os_str()) {
        return Ok(false);
    }
    let local = ed.edited_at.ok_or("无法确定草稿修改时间")?;
    let remote = modified(path).ok_or("无法确定 Steam 保存时间")?;
    let current = modified(cur).ok_or("无法确定当前文件时间")?;
    if remote < local || remote < current {
        return Ok(false);
    }
    if remote == local || remote == current {
        return Err("修改时间相同，无法判断最新布局".into());
    }
    if !catalog::is_current_layout(path, game) || !catalog::is_current_layout(cur, game) {
        return Err("Steam 映射目标已切换".into());
    }
    let mut next = catalog::mapped(if *auto { cur } else { path })?;
    if modified(path) != Some(remote) || modified(cur) != Some(current) {
        return Err("Steam 仍在修改布局".into());
    }
    std::fs::create_dir_all(backups).map_err(|e| e.to_string())?;
    let name = format!(
        "draft-{}-{}-{}",
        std::process::id(),
        crate::version(),
        ed.file
    );
    crate::sync::write_file(&backups.join(name), &ed.profile.text)?;
    if *auto {
        next.profile = next.profile.keep_external_layer(&ed.profile);
        if !catalog::adopt_autosave(&mut next, path, mode, game, backups)? {
            return Err("未能确认 Steam 自动保存内容".into());
        }
        // Taking an external draft after editing in Steam is not a request
        // to replace the newly accepted delays.
        next.delays.cancel();
    }
    *ed = next;
    Ok(true)
}

// Preserve the exact controller and URL on which the freshness decision was
// based. A valid empty URL (an unassigned device) still has a device identity.
fn primary_guard(active: &Value) -> Res<&Value> {
    let guard = &active["primaryGuard"];
    if active["connected"] == true
        && guard["identity"].as_str().is_some_and(|s| !s.is_empty())
        && guard["url"].is_string()
        && guard["url"] == active["url"]
    {
        Ok(guard)
    } else {
        Err("无法确认 Steam 当前手柄和布局，已取消提交".into())
    }
}

fn guarded_submit(
    id: u32,
    path: &Path,
    target: Option<i32>,
    expected: &str,
    automatic: bool,
    permit: &WritePermit,
) -> Res<Value> {
    let _serial = SUBMIT.lock().map_err(|_| "Steam 同步已中断")?;
    // Steam may enumerate a game controller after Windows detects it. Retry
    // only discovery, never a write that could already have been accepted.
    let deadline = Instant::now() + Duration::from_secs(5);
    let active = loop {
        if !permit.valid() {
            return Ok(obsolete());
        }
        let mut result = request_input(id, None, None, None, target)?;
        if result["connected"] == false {
            if target.is_some() && result["virtualMissing"] == true {
                result["notEnumerated"] = json!(true);
            } else if target.is_none() && Instant::now() < deadline && catalog::still_selected(id) {
                thread::sleep(Duration::from_millis(400));
                continue;
            }
            return Ok(result);
        }
        if result["editorBusy"] == true {
            // The discovery response also carries device identities. Only
            // return the disposition to callers that record a sync result.
            return Ok(json!({"connected":true,"applied":false,"editorBusy":true}));
        }
        break result;
    };
    let game = target.is_none();
    for field in ["url", "sourceUrl"] {
        if let Some((other, _, autosave)) = active[field]
            .as_str()
            .and_then(|url| resolve_steam_vdf(url, game, id))
            && !other.as_os_str().eq_ignore_ascii_case(path.as_os_str())
            && (autosave || automatic)
            && !is_newer_than(path, &other)
        {
            return Ok(json!({"connected":true,"preferSteam":true}));
        }
    }
    submit_layout(id, path, expected, target, permit, &active)
}
fn resolve_steam_vdf(url: &str, game: bool, id: u32) -> Option<(PathBuf, String, bool)> {
    let folder = if game {
        id.to_string()
    } else {
        crate::shortcut::layout_folder()
    };
    let root = catalog::apps()?;
    let base = root.join(&folder);
    let raw = url.trim().replace('\\', "/").to_lowercase();
    let lower = decode_layout_url(&raw)?.to_lowercase();
    let stem = layout_url_stem(&lower, &folder, &base)?;
    let literal = layout_url_stem(&raw, &folder, &base);
    let is_autosave = lower.starts_with("autosave://");
    let mut candidates = std::fs::read_dir(&base).ok()?.flatten().map(|e| e.path()).filter(|p| {
        p.extension().is_some_and(|s| s.eq_ignore_ascii_case("vdf"))
            && p.file_stem().and_then(|s| s.to_str()).is_some_and(|s| {
                let name = s.to_lowercase();
                name == stem || literal.is_some_and(|alt| alt == name)
            })
    });
    let path = candidates.next()?;
    if catalog::shared::runtime(&path) && catalog::shared::source_name(&path).is_none() { return None; }
    // Percent escapes and literal percent signs can be ambiguous on disk.
    if candidates.next().is_some() || !catalog::is_current_layout(&path, game) {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    // A freshly generated empty game template is not a newer user edit.
    if game && std::str::from_utf8(&bytes).is_ok_and(|s| catalog::blank_game_autosave(&path, s)) {
        return None;
    }
    let sig = format!("{lower}#{:016x}", fnv1a64(&bytes));
    Some((path, sig, is_autosave))
}

fn expected_cloud_sig(path: &Path, game: bool, id: u32) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    let folder = if game {
        id.to_string()
    } else {
        crate::shortcut::layout_folder()
    };
    let bytes = std::fs::read(path).ok()?;
    let lower = format!("usercloud://{folder}/{stem}").to_lowercase();
    Some(format!("{lower}#{:016x}", fnv1a64(&bytes)))
}

fn load_external_named(ed: &mut crate::Editor, u: &Studio, path: &Path) -> bool {
    if ed
        .path
        .as_deref()
        .is_some_and(|cur| !is_newer_than(path, cur))
    {
        return false;
    }
    let Ok(doc) = crate::Editor::load(path) else {
        return false;
    };
    let next = if !u.get_game_mode() {
        catalog::for_output(&doc, u.get_mode(), false)
            .map(|pair| pair.0)
            .unwrap_or(doc)
    } else {
        doc
    };
    *ed = next;
    u.set_sync_result(0);
    ed.draw_external(u, 0);
    u.set_status("已切换至 Steam 当前布局。".into());
    true
}

#[derive(Default)]
pub struct Sync {
    pub(crate) custom_pin: Option<PathBuf>,
    last_applied: Option<(PathBuf,u64,Instant)>,
    native_interaction: Option<Instant>,
    import_retry: retry::Backoff,
    gyro_retry: retry::Backoff,
    permit: WritePermit,
    native_seen: Option<Instant>,
    physical_attempt: Option<Instant>,
    physical_revision: u64,
    deferred_save: Option<(PathBuf, u64)>,
    task: Option<thread::JoinHandle<(u32, Option<PathBuf>, Res<Value>, u64)>>,
    peer_sync: Option<thread::JoinHandle<()>>,
    pending: Option<(u32, PathBuf, u64)>,
    automatic: bool,
    last: Option<std::time::Instant>,
    previous: String,
    previous_source: String,
    initial: bool,
    // One read for the foreground game. Keep the account and document version
    // with the request so a late response cannot replace a newer selection.
    focused: Option<(catalog::GameIdentity, u64)>,
    reading: bool,
    generation: u64,
    switching: Option<(u64, bool, std::time::Instant)>,
    writing: Option<PathBuf>,
    last_target: Option<(Option<i32>, Option<u32>)>,
    output_wait: OutputWait,
    output_retry: Option<output_retry::OutputRetry>,
}
impl Sync {
    // A positive read of the active file and a known idle editor are required.
    // Never call SetSelectedConfigForApp or force a reload from this branch.
    fn recover_delays(&mut self, u:&Studio, ed:&mut crate::Editor, v:&Value,
        active:Option<&Candidate>,backups:&Path) -> bool {
        if !ed.delays.pending(){return false;}
        if !u.get_extended_sequences() {
            ed.delays.cancel();
            return false;
        }
        if !u.get_syncing() || u.get_dirty() || u.get_modal() || u.get_timeline()
            || u.get_paused() || u.get_stopping() || self.peer_sync.is_some()
            || self.deferred_save.is_some() || self.pending_write()
            || self.native_interaction.is_some_and(|t|t.elapsed()<Duration::from_secs(20))
            || v["connected"]!=true || v["editorKnown"]!=true || v["editorBusy"]!=false
            || active.is_none()
        {
            ed.delays.cancel();
            u.set_status("已暂停自动恢复，请在宏编辑器核对 1000 ms 延迟。".into());
            return false;
        }
        let Some((path,_,autosave))=active else {return false};
        let recent=(*autosave && Some(path)==ed.path.as_ref()) || self.last_applied.as_ref().is_some_and(|(p,version,t)|
            Some(p)==ed.path.as_ref() && Some(*version)==ed.delays.prior_version() && t.elapsed()<Duration::from_secs(15));
        match catalog::restore_delays(ed,path,u.get_game_mode(),recent,backups) {
            Ok(true)=>{
                self.last_applied=None;
                u.set_sync_result(0);
                ed.draw_external(u,u.get_set_index() as usize);
                crate::notify(u,1,"已备份布局并恢复本地长延迟。Steam 实际时长待验证，必要时请点「应用改动」。");
                true
            }
            Ok(false)=>ed.delays.pending(),
            Err(reason)=>{
                ed.delays.cancel();
                u.set_status(format!("延长序列 · {reason}").into());
                false
            }
        }
    }

    // Only acknowledge a Steam signature once its import has a definite outcome.
    fn import_peer(&mut self, u: &Studio, ed: &mut crate::Editor, path: &Path, sig: &str,
        game: bool, backups: &Path) -> Option<bool> {
        match self.import_retry.run(sig, Instant::now(), || {
            catalog::adopt_autosave(ed, path, u.get_mode(), game, backups)
        }) {
            Ok(result) => {
                if !u.get_syncing() || !u.get_extended_sequences(){ed.delays.cancel();}
                result
            }
            Err(reason) => {
                u.set_status(format!("Steam 自动保存暂时无法导入，将重试 · {reason}").into());
                None
            }
        }
    }

    fn heal_gyro(&mut self, u: &Studio, ed: &crate::Editor, path: &Path, sig: &str) -> bool {
        let game = u.get_game_mode();
        if !catalog::is_current_layout(path, game) || !crate::motion_ms::vdf_needs_lossless_heal(path) {
            return false;
        }
        match self.gyro_retry.run(sig, Instant::now(), || {
            crate::motion_ms::heal_vdf_file_in_place(path).then_some(()).ok_or_else(|| "陀螺仪底座尚未修复，稍后重新检查".into())
        }) {
            Ok(Some(())) => {
                u.set_status("已回正 MS 陀螺仪底座。".into());
                if u.get_syncing() && !ed.sync_blocked && ed.path.as_deref() == Some(path)
                    && ed.base == ed.profile.text && catalog::is_current_layout(path,game)
                    && std::fs::read_to_string(path).is_ok_and(|s| s == ed.base)
                {
                    self.auto_send(u, path, ed.version);
                }
                true
            }
            Ok(None) => false,
            Err(msg) => { u.set_status(msg.into()); false }
        }
    }

    fn queue_mirror(&mut self, id: u32, path: PathBuf, expected: Option<String>, repair: bool, observed: Option<&Value>) {
        let observed = observed.cloned();
        let revision = crate::physical::revision();
        let permit = self.permit.clone();
        self.peer_sync = Some(thread::spawn(move || {
            let Some(text) = expected.or_else(|| std::fs::read_to_string(&path).ok()) else {
                return;
            };
            let Ok(_serial) = SUBMIT.lock() else { return };
            let layout = Layout {
                path: &path,
                text: &text,
                source: None,
                permit: &permit,
            };
            if revision != crate::physical::revision() || !layout.current() || crate::shortcut::id() != Some(id) {
                return;
            }
            let _ = mirror::submit(id, layout, repair, observed.as_ref());
        }));
    }

    fn queue_peer(&mut self, id: u32, path: PathBuf, target: Option<i32>, expected: String) {
        let permit = self.permit.clone();
        self.peer_sync = Some(thread::spawn(move || {
            let started = Instant::now();
            let result = guarded_submit(id, &path, target, &expected, true, &permit);
            log_sync(&result, started.elapsed().as_millis() as u64);
        }));
    }

    pub fn protect_native_editor(&mut self) {
        self.last_applied=None;
        self.native_interaction=Some(Instant::now());
        let saved = self
            .pending
            .take()
            .map(|(_, p, v)| (p, v))
            .or_else(|| self.deferred_save.take());
        self.cancel();
        self.deferred_save = saved;
        self.native_seen = Some(Instant::now());
        self.previous.clear();
        self.previous_source.clear();
    }
    pub fn editing_in_steam(&self) -> bool {
        self.native_seen
            .is_some_and(|t| t.elapsed() < Duration::from_secs(6))
    }
    pub fn cancel(&mut self) {
        self.output_retry = None;
        self.permit.renew();
        self.deferred_save = None;
        self.output_wait = OutputWait::Idle;
        self.automatic = false;
        self.pending = None;
        self.switching = None;
        self.generation = 0;
        self.focused = None;
        self.initial = false;
    }
    pub fn pending_write(&self) -> bool {
        self.writing.is_some()
            || (!self.output_wait.deferred()
                && (self.pending.is_some() || self.switching.is_some()))
    }
    pub fn needs_fast_tick(&self) -> bool {
        if let Some(task) = &self.task {
            return task.is_finished();
        }
        self.output_retry_due(Instant::now())
            || (self.pending.is_some() && self.output_wait.due(Instant::now()))
    }
    pub fn busy_with(&self, path: &Path) -> bool {
        let same = |p: &Path| p.as_os_str().eq_ignore_ascii_case(path.as_os_str());
        self.writing.as_deref().is_some_and(same)
            || (!self.output_wait.deferred()
                && self.pending.as_ref().is_some_and(|(_, p, _)| same(p)))
    }
    pub fn follow(&mut self) {
        self.cancel();
        self.initial = true;
        self.previous.clear();
        self.previous_source.clear();
    }
    pub(crate) fn follow_game(&mut self, u: &Studio, ed: &crate::Editor, game: catalog::GameIdentity) {
        self.track_target(u);
        self.follow();
        self.focused = Some((game, ed.version));
    }

    // A newer backup in the same folder need not be Steam's active layout.
    // Accept Steam's exact, validated path, without pushing or merging files
    // just because focus changed. Ordinary edits still use the sync policy.
    fn read_focused(
        &mut self, u: &Studio, ed: &mut crate::Editor, id: u32, active: &Candidate,
    ) -> bool {
        let Some((game, version)) = self.focused.take() else { return false };
        let (path, sig, _) = active;
        if !u.get_game_mode() || u.get_layout_game_id() != game.app as i32 || game.app != id
            || version != ed.version || !game.current() || ed.sync_blocked || u.get_dirty()
            || ed.base != ed.profile.text || ed.saved != ed.profile.text
            || ed.path.as_deref().is_none_or(|p| !catalog::is_current_layout(p, true))
        {
            return true;
        }
        if ed.path.as_ref() != Some(path) {
            let next = match catalog::read_foreground(game, path) {
                Ok(doc) => doc,
                Err(message) => {
                    u.set_status(message.into());
                    self.focused = Some((game, version));
                    return true;
                }
            };
            *ed = next;
            ed.draw_external(u, 0);
            u.set_sync_result(0);
            u.set_status("已切换至 Steam 当前布局。".into());
        }
        self.previous.clone_from(sig);
        true
    }

    /// Scrubs all cached Steam Input VDF signatures & rate-limit state across shielding mode transitions
    /// so `_studio_physical.vdf` (Virtual A vs Real Pad) and Virtual Controller B resubmit immediately.
    pub fn scrub_for_mode_switch(&mut self) {
        self.cancel();
        self.previous.clear();
        self.previous_source.clear();
        self.last_target = None;
        self.last = None;
        self.initial = true;
    }
    pub fn select(&mut self, u: &Studio, ed: &crate::Editor, created: bool) {
        let Some(path) = ed.path.as_deref() else {
            return;
        };
        self.send(u, path, ed.version);
        if u.get_paused() {
            return;
        }
        let label = if created { "已创建" } else { "已打开" };
        if self.pending.is_some() {
            self.switching = Some((ed.version, created, std::time::Instant::now()));
            let next = if self.output_wait.deferred() {
                "虚拟手柄就绪后自动应用"
            } else {
                "正在关联 Steam…"
            };
            // Automatic mode changes also take this path. Keep intermediate
            // progress in the status bar instead of restarting the toast timer.
            u.set_status(format!("{label} {}，{next}", ed.file).into());
        } else {
            let reason = if u.get_game_mode() {
                "当前游戏已切换或退出"
            } else {
                "未找到 Steam 库中的 SISR Studio 入口"
            };
            crate::notify(
                u,
                -1,
                format!("关联失败 · {reason}。{label}本地布局 {}", ed.file),
            );
        }
    }
    pub fn auto_send(&mut self, u: &Studio, p: &Path, version: u64) {
        self.send(u, p, version);
        self.automatic = self.pending.is_some();
    }
    pub fn pause_auto(&mut self, u: &Studio) {
        if self.automatic {
            self.cancel();
            u.set_sync_result(0);
        }
    }
    fn track_target(&mut self, u: &Studio) -> Option<i32> {
        let target = (!u.get_game_mode()).then(|| crate::ps::active(u.get_mode()));
        let key = (
            target,
            if u.get_game_mode() {
                catalog::selected_game()
            } else {
                None
            },
        );
        if self.last_target.replace(key).is_some_and(|old| old != key) {
            self.last_applied=None;
            self.native_seen = None;
            self.pending = None;
            self.interrupted(u);
            self.cancel();
            self.previous.clear();
            self.previous_source.clear();
            self.initial = !u.get_dirty();
            u.set_sync_result(0);
        }
        target
    }
    pub fn send(&mut self, u: &Studio, p: &Path, version: u64) {
        self.track_target(u);
        if self.editing_in_steam() {
            self.deferred_save = Some((p.to_owned(), version));
            u.set_sync_result(0);
            u.set_status("Steam 正在编辑，已暂停提交".into());
            return;
        }
        self.cancel();
        if p.file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(is_physical_mirror_stem)
        {
            return;
        }
        if u.get_paused() {
            u.set_sync_result(4);
            crate::notify(u, 0, "输出已暂停，重新启动输出时应用已保存的布局");
            return;
        }
        let game = u.get_game_mode();
        if let Some(app) = app(game)
            && matches_target(p, game, app, &crate::shortcut::layout_folder())
            && (!game
                || (u.get_layout_game_id() == app as i32 && catalog::is_current_layout(p, true)))
        {
            if !game && !output_ready(u.get_running(), u.get_stopping(), u.get_output_stage()) {
                self.queue_mirror(app, p.to_owned(), None, false, None);
                self.output_wait.observe(false, Instant::now());
                u.set_sync_result(4);
                u.set_status("已保留本地布局，虚拟手柄就绪后自动应用。".into());
            } else {
                u.set_sync_result(2);
            }
            self.pending = Some((app, p.to_owned(), version))
        } else {
            u.set_sync_result(-1);
            u.set_status("已保存到本地。此布局不属于当前游戏或应用，未同步至 Steam。".into());
        }
    }
    fn interrupted(&mut self, u: &Studio) {
        if self.output_wait.deferred() {
            self.cancel();
            if u.get_sync_result() == 4 {
                u.set_sync_result(0);
            }
            return;
        }
        self.output_wait = OutputWait::Idle;
        if u.get_sync_result() == 2 && self.pending.is_none() {
            u.set_sync_result(-1);
        }
        if self.switching.take().is_some() {
            crate::notify(u, -1, "未确认切换 · 手柄、游戏或布局已改变，请重新选择配置");
        }
    }
    fn update_editor_notice(&self, u: &Studio) {
        const MESSAGE: &str = "Steam 控制器布局窗口已打开，修改已暂停同步。请关闭该窗口，修改才能生效。";
        let busy = self.editing_in_steam();
        if busy == u.get_steam_editor_busy() {
            return;
        }
        u.set_steam_editor_busy(busy);
        if busy {
            crate::notify(u, 0, MESSAGE);
        } else {
            if u.get_notice() == MESSAGE {
                u.set_notice("".into());
            }
            if u.get_status() == MESSAGE {
                u.set_status("".into());
            }
        }
    }

    pub fn tick(&mut self, u: &Studio, ed: &mut crate::Editor) {
        let revision = crate::physical::revision();
        if revision != self.physical_revision {
            self.physical_revision = revision;
            self.physical_attempt = None;
            self.last = None;
            self.previous_source.clear();
            self.initial = true;
        }
        if !crate::physical::busy() {
            self.tick_sync(u, ed);
        }
        self.update_editor_notice(u);
    }

    fn tick_sync(&mut self, u: &Studio, ed: &mut crate::Editor) {
        if self.peer_sync.as_ref().is_some_and(|t| t.is_finished()) {
            let _ = self.peer_sync.take().unwrap().join();
        }
        let target = self.track_target(u);
        if self.output_retry.is_some() {
            self.retry_output(u, ed);
        }
        let ready = output_ready(u.get_running(), u.get_stopping(), u.get_output_stage());
        if u.get_paused() {
            if self.task.as_ref().is_some_and(|t| t.is_finished()) {
                self.writing = None;
                if let Some(job) = self.task.take() {
                    let _ = job.join();
                }
            }
            return;
        }
        if self.switching.is_some_and(|(v, _, _)| v != ed.version)
            || self.pending.as_ref().is_some_and(|(_, path, version)| {
                *version != ed.version || ed.path.as_ref() != Some(path)
            })
        {
            self.pending = None;
            self.interrupted(u);
            self.cancel();
        }
        if self
            .switching
            .is_some_and(|(_, _, start)| start.elapsed().as_secs() >= 12)
            && self.generation != 0
            && self.writing.is_some()
            && (target.is_none() || ready)
            && self.task.as_ref().is_some_and(|t| !t.is_finished())
        {
            self.cancel();
            u.set_sync_result(-1);
            crate::notify(
                u,
                -1,
                format!(
                    "等待 Steam 确认超时 · {} 已保留在本地，请检查 Steam 当前布局",
                    ed.file
                ),
            );
        }
        if self.task.as_ref().is_some_and(|t| t.is_finished()) {
            self.writing = None;
            let Ok((id, sent, r, elapsed_ms)) = self.task.take().unwrap().join() else {
                if self.generation != 0 && u.get_sync_result() == 2 {
                    u.set_sync_result(-1);
                }
                if self.generation != 0 && self.switching.take().is_some() {
                    crate::notify(u, -1, "布局关联失败 · Steam 请求意外退出，请重试");
                }
                return;
            };
            if !current(self.generation, ed.version, id, app(u.get_game_mode()))
                || (u.get_game_mode()
                    && (u.get_layout_game_id() != id as i32 || !catalog::still_selected(id)))
            {
                if self.generation != 0 {
                    self.interrupted(u);
                }
                return;
            }
            if let Some(p) = sent {
                if ed.path.as_ref() != Some(&p) {
                    self.interrupted(u);
                    return;
                }
                // Steam can enumerate the virtual pad after the UI is ready.
                // Requeue only an unsent selection, never replace it with a
                // periodic read of Steam's previous VDF during this interval.
                if target.is_some() {
                    if !ready {
                        // The previously selected device is gone. Its reply cannot
                        // confirm the mapping of a future connection.
                        self.output_wait.observe(false, Instant::now());
                        self.pending = Some((id, p, ed.version));
                        u.set_sync_result(4);
                        u.set_status("已保留本地布局，虚拟手柄就绪后自动应用。".into());
                        return;
                    }
                    if self.output_wait.retry_unseen(&r, Instant::now()) {
                        self.pending = Some((id, p, ed.version));
                        u.set_status("正在等待 Steam 识别虚拟手柄，随后应用所选布局。".into());
                        return;
                    }
                }
                if r.as_ref()
                    .is_ok_and(|v| v["preferSteam"] == true || v["editorBusy"] == true)
                {
                    self.cancel();
                    if r.as_ref().is_ok_and(|v| v["editorBusy"] == true) {
                        self.protect_native_editor();
                        self.deferred_save = Some((p.clone(), ed.version));
                    }
                    self.initial = true;
                    self.previous.clear();
                    self.previous_source.clear();
                    u.set_sync_result(0);
                    u.set_status("已取消旧的提交，等待 Steam 编辑结束后重新读取布局".into());
                    return;
                }
                self.output_wait = OutputWait::Idle;
                let activated = r.as_ref().is_ok_and(|v| v["activated"] == true)
                    && ed.base == ed.profile.text
                    && std::fs::read_to_string(&p).is_ok_and(|text| text == ed.base);
                if activated && r.as_ref().is_ok_and(|v|v["verified"]==true) {
                    if u.get_game_mode() {
                        catalog::shared::confirmed(id, &p);
                    } else {
                        catalog::shared::activated(&p);
                    }
                    self.last_applied=Some((p.clone(),ed.version, Instant::now()));
                }
                let selected_url = r
                    .as_ref()
                    .ok()
                    .and_then(|v| v["selectedURL"].as_str())
                    .map(str::to_owned);
                let mirror_synced = r.as_ref().is_ok_and(|v| v["mirrorSynced"] == true);
                let (mut kind, mut detail) = selection_result_timed(r, elapsed_ms);
                if kind > 0 {
                    if let Some(url) = selected_url.as_deref()
                        && let Some((_, sig, _)) = resolve_steam_vdf(url, u.get_game_mode(), id)
                    {
                        self.previous = sig;
                    } else {
                        self.previous.clear();
                    }
                    if mirror_synced {
                        self.previous_source.clear();
                    }
                }
                // A same-path Steam selection can retain the old running binding.
                // Refresh only our existing global session; never reset to desktop,
                // toggle the relay, or redirect the currently running Steam game.
                if refresh_global(
                    kind,
                    u.get_game_mode(),
                    u.get_running(),
                    u.get_output_stage(),
                ) && catalog::active() == id
                    && ed.base == ed.profile.text
                    && self.pending.is_none()
                {
                    match desktop::launch(Path::new(&format!("steam://forceinputappid/{id}"))) {
                        Ok(()) => detail.push_str("，已请求刷新全局映射"),
                        Err(_) => {
                            kind = -1;
                            detail = "Steam 已选中布局，但全局映射刷新请求失败，请重试".into();
                        }
                    }
                }
                let created = self.switching.take().map(|(_, created, _)| created);
                let (state, message) =
                    selection_feedback(kind, activated, created, &ed.file, &detail);
                u.set_sync_result(state);
                match state {
                    3 => crate::notify_layout(u, 1, message),
                    -1 => crate::notify(u, -1, message),
                    _ => u.set_status(message.into()),
                }
            } else if let Ok(v) = r {
                if target.is_some() && !ready {
                    self.initial |= self.reading;
                    self.previous.clear();
                    self.previous_source.clear();
                    return;
                }
                if v["virtualMissing"] == true {
                    self.previous.clear();
                    self.previous_source.clear();
                    if self.reading {
                        u.set_status("尚未识别对应虚拟手柄，当前显示本地布局".into());
                    }
                    return;
                }
                if v["editorBusy"] == true {
                    ed.delays.cancel();
                    self.protect_native_editor();
                    return;
                }
                if self
                    .native_seen
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(1200))
                {
                    return;
                }
                let resumed = self.native_seen.take().is_some();
                let watching = resumed
                    || u.get_syncing()
                    || self.reading
                    || crate::motion_ms::owns_steam_mapping();
                if (!u.get_dirty() || resumed)
                    && !u.get_timeline()
                    && watching
                    && self.pending.is_none()
                {
                    let raw_url = v["url"].as_str().unwrap_or_default();
                    let raw_stem = raw_url
                        .replace('\\', "/")
                        .rsplit('/')
                        .next()
                        .unwrap_or("")
                        .trim_end_matches(".vdf")
                        .to_lowercase();
                    let game = u.get_game_mode();
                    let backups = desktop::backup_dir().join("session");
                    let virt = resolve_steam_vdf(raw_url, game, id);
                    if game && let Some((path, _, _)) = &virt
                        && u.get_layout_game_id() == id as i32
                        && catalog::is_current_layout(path, true)
                    {
                        catalog::shared::confirmed(id, path);
                    }
                    let src_pad = (!game)
                        .then(|| {
                            resolve_steam_vdf(
                                v["sourceUrl"].as_str().unwrap_or_default(),
                                false,
                                id,
                            )
                        })
                        .flatten();
                    // Ignore delayed named-layout notifications from the desktop while
                    // a custom game owns the global layout. Keep same-file edits.
                    let accepts = |(path,_,auto): &Candidate| game || *auto ||
                        self.custom_pin.as_ref().is_none_or(|pin| ed.path.as_ref()!=Some(pin)
                            || pin.as_os_str().eq_ignore_ascii_case(path.as_os_str()));
                    let src_pad=src_pad.filter(accepts);
                    let virt=virt.filter(accepts);
                    if ed.delays.pending() {
                        let active=recovery_candidate(ed.path.as_deref(),ed.delays.pending_peer(),src_pad.as_ref(),virt.as_ref());
                        if self.recover_delays(u,ed,&v,active,&backups) {return;}
                    }
                    let (src_pad, virt) = match newest_peer(src_pad, virt) {
                        Ok(pair) => pair,
                        Err(msg) => {
                            if u.get_dirty() {
                                ed.sync_blocked = true;
                                u.set_sync_result(-2);
                            }
                            u.set_status(msg.into());
                            return;
                        }
                    };
                    if u.get_dirty() {
                        if let Some(peer) = src_pad.as_ref().or(virt.as_ref()) {
                            match resume_draft(ed, peer, u.get_mode(), game, &backups) {
                                Ok(true) => {
                                    ed.draw_external(u, u.get_set_index() as usize);
                                    u.set_dirty(false);
                                    u.set_sync_result(0);
                                    u.set_status("已加载较新的 Steam 布局，原草稿已备份".into());
                                }
                                Err(e) => {
                                    ed.sync_blocked = true;
                                    u.set_sync_result(-2);
                                    u.set_status(format!("{e}，已保留草稿并暂停自动同步").into());
                                }
                                Ok(false) => {}
                            }
                        }
                        return;
                    }
                    if game && let Some(active) = &virt && self.read_focused(u, ed, id, active) {
                        return;
                    }
                    if let Some((p, version)) = self.deferred_save.take()
                        && u.get_syncing()
                        && ed.version == version
                        && ed.path.as_ref() == Some(&p)
                        && ed.profile.text == ed.base
                        && catalog::is_current_layout(&p, game)
                        && src_pad
                            .iter()
                            .chain(virt.iter())
                            .all(|(other, _, _)| *other == p || is_newer_than(&p, other))
                    {
                        self.auto_send(u, &p, version);
                        return;
                    }
                    if src_pad.is_none() && virt.is_none() && is_physical_mirror_stem(&raw_stem) {
                        return;
                    }
                    // Never push a file notification back into the active virtual editor.
                    // Its physical peer still needs the new bindings, even on the first poll.
                    if !game
                        && u.get_syncing()
                        && self.peer_sync.is_none()
                        && let Some((vp, _, _)) = &virt
                        && ed.path.as_ref() == Some(vp)
                        && ed.base == ed.profile.text
                        && catalog::is_current_layout(vp, false)
                    {
                        // A replacement controller may inherit the old mirror's
                        // URL and mtime even though its controller_type changed.
                        // A fresh Gordon receiver slot starts on Steam's default,
                        // even when an older controller already has a current mirror.
                        let source_url = v["sourceUrl"].as_str().unwrap_or_default();
                        let attach = (v["gordonDefault"] == true || v["selectedPhysical"] == true)
                            && v["mirrorGuard"].is_object()
                            && (source_url.is_empty() || source_url.starts_with("default://")
                                || mirror::wrong_model(vp));
                        let reconnect = mirror::awaiting_relay(&v) || attach;
                        let backoff = attach && self.physical_attempt.is_some_and(|t| t.elapsed() < Duration::from_secs(15));
                        if !backoff && (reconnect || mirror::stale(vp, source_url)) {
                            self.physical_attempt = attach.then(Instant::now);
                            self.queue_mirror(id, vp.clone(), Some(ed.base.clone()), !reconnect, v.get("mirrorGuard"));
                        }
                    }
                    let mut handled_src = false;
                    if let Some((sp, ssig, sauto)) = src_pad {
                        let first_src = self.reading || self.previous_source.is_empty();
                        let imported = if sauto && (first_src || ssig != self.previous_source)
                            && ed.path.as_deref().is_some_and(|cur| catalog::is_current_layout(cur,false)
                                && (!first_src || is_newer_than(&sp,cur))) {
                            let Some(done) = self.import_peer(u,ed,&sp,&ssig,false,&backups) else { return };
                            done
                        } else { false };
                        if first_src {
                            self.previous_source = ssig.clone();
                            if !sauto && load_external_named(ed, u, &sp) {
                                handled_src = true;
                            } else if imported {
                                u.set_sync_result(0);
                                ed.draw_external(u, u.get_set_index() as usize);
                                u.set_status("已同步 Steam 控制器布局的更改。".into());
                                if ed.delays.pending() && u.get_syncing() && u.get_extended_sequences() { return; }
                                if let Some(cur) = ed.path.clone() {
                                    if let Some(csig) = expected_cloud_sig(&cur, false, id) {
                                        self.previous = csig;
                                    }
                                    self.queue_peer(id, cur, target, ed.base.clone());
                                }
                                handled_src = true;
                            } else if u.get_syncing()
                                && ed
                                    .path
                                    .as_deref()
                                    .is_some_and(|cur| is_newer_than(cur, &sp))
                                && let Some(cur) = ed
                                    .path
                                    .clone()
                                    .filter(|p| catalog::is_current_layout(p, false))
                            {
                                self.queue_mirror(id, cur, Some(ed.base.clone()), false, v.get("mirrorGuard"));
                            }
                        } else if ssig != self.previous_source {
                            self.previous_source = ssig.clone();
                            if sauto
                                && ed
                                    .path
                                    .as_ref()
                                    .is_some_and(|cur| catalog::is_current_layout(cur, false))
                            {
                                if imported {
                                    u.set_sync_result(0);
                                    ed.draw_external(u, u.get_set_index() as usize);
                                    u.set_status("已同步 Steam 控制器布局的更改。".into());
                                    if ed.delays.pending() && u.get_syncing() && u.get_extended_sequences() { return; }
                                    if let Some(cur) = ed.path.clone() {
                                        if let Some(csig) = expected_cloud_sig(&cur, false, id) {
                                            self.previous = csig;
                                        }
                                        self.queue_peer(id, cur, target, ed.base.clone());
                                    }
                                }
                            } else if load_external_named(ed, u, &sp)
                                && let Some(cur) = ed.path.clone()
                            {
                                if let Some(csig) = expected_cloud_sig(&cur, false, id) {
                                    self.previous = csig;
                                }
                                self.queue_peer(id, cur, target, ed.base.clone());
                            }
                            handled_src = true;
                        }
                        if self.heal_gyro(u, ed, &sp, &ssig) {
                            if let Some((_, healed_sig, _)) = resolve_steam_vdf(
                                v["sourceUrl"].as_str().unwrap_or_default(),false,id)
                            {
                                self.previous_source = healed_sig;
                            }
                            handled_src = true;
                        }
                    }
                    if !handled_src && let Some((vp, vsig, vauto)) = virt {
                        let first_virt = self.reading || self.previous.is_empty();
                        let imported = if vauto && (first_virt || vsig != self.previous)
                            && ed.path.as_deref().is_some_and(|cur| catalog::is_current_layout(cur,game)
                                && (!first_virt || is_newer_than(&vp,cur))) {
                            let Some(done) = self.import_peer(u,ed,&vp,&vsig,game,&backups) else { return };
                            done
                        } else { false };
                        if first_virt {
                            self.previous = vsig.clone();
                            if vauto {
                                if imported {
                                    u.set_sync_result(0);
                                    ed.draw_external(u, u.get_set_index() as usize);
                                    u.set_status("已同步 Steam 控制器布局的更改。".into());
                                    if ed.delays.pending() && u.get_syncing() && u.get_extended_sequences() { return; }
                                    if !game && let Some(cur) = ed.path.clone() {
                                        self.queue_mirror(id, cur, Some(ed.base.clone()), false, v.get("mirrorGuard"));
                                    }
                                } else if u.get_syncing()
                                    && let Some(cur) = ed.path.clone().filter(|p| {
                                        is_newer_than(p, &vp) && catalog::is_current_layout(p, game)
                                    })
                                {
                                    self.auto_send(u, &cur, ed.version);
                                }
                            } else if ed.path.as_ref() != Some(&vp) {
                                if load_external_named(ed, u, &vp) {
                                    if let Some((_, updated_sig, _)) =
                                        resolve_steam_vdf(raw_url, game, id)
                                    {
                                        self.previous = updated_sig;
                                    }
                                    if !game && let Some(cur) = ed.path.clone() {
                                        self.queue_mirror(id, cur, Some(ed.base.clone()), false, v.get("mirrorGuard"));
                                    }
                                }
                            } else if !game
                                && v["sourceUrl"].as_str().unwrap_or_default().is_empty()
                                && self.peer_sync.is_none()
                            {
                                let cur = vp.clone();
                                self.queue_mirror(id, cur, Some(ed.base.clone()), false, v.get("mirrorGuard"));
                            }
                        } else if vsig != self.previous {
                            self.previous = vsig.clone();
                            if vauto
                                && ed
                                    .path
                                    .as_ref()
                                    .is_some_and(|cur| catalog::is_current_layout(cur, game))
                            {
                                if imported {
                                    u.set_sync_result(0);
                                    ed.draw_external(u, u.get_set_index() as usize);
                                    u.set_status("已同步 Steam 控制器布局的更改。".into());
                                    if ed.delays.pending() && u.get_syncing() && u.get_extended_sequences() { return; }
                                    if !game && let Some(cur) = ed.path.clone() {
                                        self.queue_mirror(id, cur, Some(ed.base.clone()), false, v.get("mirrorGuard"));
                                    }
                                }
                            } else if load_external_named(ed, u, &vp) {
                                if let Some((_, updated_sig, _)) =
                                    resolve_steam_vdf(raw_url, game, id)
                                {
                                    self.previous = updated_sig;
                                }
                                if !game && let Some(cur) = ed.path.clone() {
                                    self.queue_mirror(id, cur, Some(ed.base.clone()), false, v.get("mirrorGuard"));
                                }
                            }
                        }
                        if self.heal_gyro(u, ed, &vp, &vsig)
                            && let Some((_, healed_sig, _)) = resolve_steam_vdf(raw_url, game, id)
                        {
                            self.previous = healed_sig;
                        }
                    }
                }
            }
        }
        if target.is_some() && self.pending.is_some() && self.task.is_none() {
            let now = Instant::now();
            let was_deferred = self.output_wait.deferred();
            self.output_wait.observe(ready, now);
            if !ready {
                if !was_deferred {
                    u.set_sync_result(4);
                    u.set_status("已保留本地布局，虚拟手柄就绪后自动应用。".into());
                }
            } else if was_deferred {
                if let Some((_, _, start)) = &mut self.switching {
                    *start = now;
                }
                u.set_sync_result(2);
                u.set_status("虚拟手柄已就绪，正在向 Steam 提交布局。".into());
            }
            if !self.output_wait.due(now) {
                return;
            }
        }
        if target.is_some() && !ready {
            // No verified source yet. Neither periodic reads nor renaming should
            // inspect Steam's stale entry while the output is being replaced.
            return;
        }
        let watching = self.editing_in_steam()
            || u.get_syncing()
            || crate::motion_ms::owns_steam_mapping();
        if self.editing_in_steam()
            && let Some((_, p, version)) = self.pending.take()
        {
            self.deferred_save = Some((p, version));
        }
        if self.task.is_some() || (!self.initial && !watching && self.pending.is_none()) {
            return;
        }
        let Some(id) = app(u.get_game_mode()) else {
            if self.pending.take().is_some() {
                self.interrupted(u);
            }
            return;
        };
        // While edits or the macro editor pin the old document, do not even
        // query a replacement game's layout on its behalf.
        if u.get_game_mode() && u.get_layout_game_id() != id as i32 {
            if self.pending.take().is_some() {
                self.interrupted(u);
            }
            return;
        }
        let item = self.pending.take();
        if item.is_none()
            && (self.peer_sync.is_some()
                || (!self.initial
                    && (!watching || self.last.is_some_and(|t| t.elapsed().as_millis() < 1300))))
        {
            return;
        }
        let path = match item {
            Some((a, p, v)) if a == id && ed.path.as_ref() == Some(&p) && v == ed.version => {
                Some(p)
            }
            Some(_) => {
                self.interrupted(u);
                return;
            }
            None => None,
        };
        let expected = path.as_ref().map(|_| ed.base.clone());
        let automatic = self.automatic;
        let revision = crate::physical::revision();
        let permit = self.permit.clone();
        self.writing = path.clone();
        self.generation = ed.version;
        self.reading = self.initial;
        self.initial = false;
        self.last = Some(std::time::Instant::now());
        self.task = Some(thread::spawn(move || {
            let started = Instant::now();
            let r = match (path.as_deref(), expected.as_deref()) {
                _ if revision != crate::physical::revision() => Ok(obsolete()),
                (Some(p), Some(text)) => guarded_submit(id, p, target, text, automatic, &permit),
                _ => request_input(id, None, None, None, target),
            };
            let elapsed_ms = started.elapsed().as_millis() as u64;
            let _ = slint::invoke_from_event_loop(|| {});
            (id, path, r, elapsed_ms)
        }))
    }
}

#[test]
fn only_a_running_verified_virtual_output_can_start_global_submission() {
    for stage in 0..=3 {
        assert!(!output_ready(true, false, stage));
    }
    assert!(!output_ready(false, false, 4));
    assert!(!output_ready(true, true, 4));
    assert!(output_ready(true, false, 4));
}

#[test]
fn waiting_for_source_is_not_steam_enumeration_time() {
    let start = Instant::now();
    let mut state = OutputWait::default();
    let absent = Ok(json!({"notEnumerated":true,"connected":false,"virtualMissing":true}));
    state.observe(false, start);
    assert!(state.deferred());
    assert!(!state.due(start));
    assert!(state.due(start + Duration::from_millis(150)));
    assert!(!state.retry_unseen(&absent, start));

    let ready = start + Duration::from_secs(80);
    state.observe(true, ready);
    assert!(!state.deferred());
    assert!(state.due(ready));
    assert!(state.retry_unseen(&absent, ready));
    state.observe(true, ready + Duration::from_millis(100));
    assert!(!state.due(ready + Duration::from_millis(249)));
    assert!(state.due(ready + Duration::from_millis(250)));
    let later = ready + Duration::from_secs(3);
    assert!(state.retry_unseen(&absent, later));
    assert!(!state.due(later + Duration::from_millis(699)));
    assert!(state.due(later + Duration::from_millis(700)));
    assert!(!state.retry_unseen(&absent, ready + Duration::from_secs(9)));
    state.observe(false, ready + Duration::from_secs(10));
    let resume = ready + Duration::from_secs(60);
    state.observe(true, resume);
    assert!(state.due(resume));
    assert!(state.retry_unseen(&absent, resume));
}

#[test]
fn discovery_does_not_replay_a_write_or_hide_errors() {
    let now = Instant::now();
    let mut state = OutputWait::default();
    state.observe(true, now);
    for reply in [
        Ok(json!({"virtualMissing":true,"connected":false})),
        Ok(json!({"connected":true,"applied":false,"rejected":true})),
        Ok(json!({"connected":true,"applied":true,"verified":false})),
        Err("Steam 未响应".into()),
    ] {
        assert!(!state.retry_unseen(&reply, now));
        assert_eq!(selection_result(reply).0, -1);
    }
}

#[test]
fn deferred_selection_does_not_lock_local_files_or_survive_cancel() {
    let path = PathBuf::from("config/sisrstudio/test__NS.vdf");
    let mut sync = Sync::default();
    assert!(!sync.needs_fast_tick());
    sync.pending = Some((42, path.clone(), 7));
    sync.switching = Some((7, false, Instant::now()));
    assert!(sync.needs_fast_tick());
    assert!(sync.busy_with(&path));
    sync.output_wait
        .observe(false, Instant::now() + Duration::from_secs(30));
    assert!(!sync.needs_fast_tick());
    assert!(!sync.pending_write());
    assert!(!sync.busy_with(&path));
    sync.output_wait.observe(true, Instant::now());
    assert!(sync.needs_fast_tick());
    assert!(sync.pending_write());
    sync.cancel();
    assert!(!sync.needs_fast_tick());
    assert!(!sync.pending_write());
    assert!(sync.pending.is_none());

    sync.previous = "usercloud://sisr studio/test#1234".into();
    sync.previous_source = "usercloud://sisr studio/_studio_physical#5678".into();
    sync.last_target = Some((Some(1), None));
    sync.last = Some(Instant::now());
    sync.scrub_for_mode_switch();
    assert!(sync.previous.is_empty());
    assert!(sync.previous_source.is_empty());
    assert!(sync.last_target.is_none());
    assert!(sync.last.is_none());
    assert!(sync.initial);
}

fn refresh_global(result: i32, game: bool, running: bool, stage: i32) -> bool {
    result == 1 && !game && running && matches!(stage, 1..=4)
}
#[test]
fn applying_does_not_start_output_or_override_a_game() {
    for stage in 1..=4 {
        assert!(refresh_global(1, false, true, stage));
        assert!(!refresh_global(-1, false, true, stage));
        assert!(!refresh_global(1, true, true, stage));
        assert!(!refresh_global(1, false, false, stage));
    }
    assert!(!refresh_global(1, false, true, 0));
}

// Steam can return either a literal Windows filename or a percent-encoded
// UTF-8 URL. Never allow a decoded separator to change the folder boundary.
fn decode_layout_url(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let mut value = bytes[i];
        if value == b'%' && i + 2 < bytes.len()
            && let Some(high) = (bytes[i + 1] as char).to_digit(16)
            && let Some(low) = (bytes[i + 2] as char).to_digit(16)
        {
            value = (16 * high + low) as u8;
            if matches!(value, b'/' | b'\\') {
                return None;
            }
            i += 2;
        }
        if value.is_ascii_control() {
            return None;
        }
        decoded.push(value);
        i += 1;
    }
    String::from_utf8(decoded).ok()
}

fn layout_url_stem<'a>(url: &'a str, folder: &str, base: &Path) -> Option<&'a str> {
    if folder.is_empty() || folder.contains(['/', '\\', ':']) || matches!(folder, "." | "..") {
        return None;
    }
    let (dir, file) = url.rsplit_once('/')?;
    let stem = file.strip_suffix(".vdf").unwrap_or(file);
    if stem.is_empty() || stem.ends_with([' ', '.']) || stem.contains(['\\', ':', '?', '*'])
        || is_physical_mirror_stem(stem)
    {
        return None;
    }
    (dir == format!("usercloud://{}", folder.to_lowercase())
        || dir == format!("autosave://{}", base.to_string_lossy().replace('\\', "/").to_lowercase()))
        .then_some(stem)
}

#[test]
fn global_urls_match_the_whole_folder_and_handle_encoded_names() {
    let base = Path::new(r"D:\Steam\config\SISR Studio");
    let parse = |raw: &str| {
        let decoded = decode_layout_url(raw)?.to_lowercase();
        layout_url_stem(&decoded, "SISR Studio", base).map(str::to_owned)
    };
    for valid in [
        "usercloud://sisr%20studio/%E5%B8%83%E5%B1%80%201",
        "autosave://D:/Steam/config/SISR Studio/布局 1.vdf",
    ] {
        assert_eq!(parse(valid).as_deref(), Some("布局 1"));
    }
    for invalid in [
        "usercloud://730/布局 1", "usercloud://sisr studio/../布局 1",
        "autosave://D:/Wrong/config/SISR Studio/布局 1.vdf",
        "usercloud://sisr studio/%2e%2e%2f布局 1", "usercloud://sisr studio/%5cother",
        "usercloud://sisr studio/%00", "usercloud://sisr studio/_studio_physical",
        "usercloud://sisr studio/.vdf", "usercloud://sisr studio/..",
    ] {
        assert_eq!(parse(invalid), None, "{invalid}");
    }
}

#[test]
fn steam_confirms_the_exact_ps_path_even_when_a_legacy_layout_exists() {
    for (stem, other) in [("demo__PS", "demo__PS4"), ("demo__PS4", "demo__PS")] {
        let lines = format!(
            "SetSelectedConfigForApp - idx 1 app: test, 0 CLOUD_824270/{stem} 0 0\nHID: Add to Config Cache - modify active mapping in-place 1 824270"
        );
        assert!(activation(
            &lines,
            824270,
            1,
            &format!("usercloud://824270/{stem}")
        ));
        assert!(!activation(
            &lines,
            824270,
            1,
            &format!("usercloud://824270/{other}")
        ));
    }
}

#[test]
fn same_named_layout_from_another_game_or_client_is_never_followed() {
    let base = Path::new(r"D:\Steam\user\config\824270");
    for url in [
        "usercloud://824270/profile",
        "autosave://d:/steam/user/config/824270/profile.vdf",
    ] {
        assert!(layout_url_stem(url, "824270", base).is_some());
    }
    for url in [
        "usercloud://730/profile",
        "usercloud://824270/other/profile",
        "autosave://d:/steam/other/config/824270/profile.vdf",
        "template://profile",
        "usercloud://824270/",
    ] {
        assert!(layout_url_stem(url, "824270", base).is_none());
    }
}

// Both explicit selections and automatic re-submissions can return a verified
// URL with only a cache hit. State 1 is status-only, never a success toast.
fn selection_feedback(
    kind: i32,
    activated: bool,
    created: Option<bool>,
    file: &str,
    detail: &str,
) -> (i32, String) {
    if kind < 0 {
        let message = match created {
            Some(new) => {
                let local = if new { "已创建" } else { "已打开" };
                format!("关联失败 · {detail}。{local}本地布局 {file}")
            }
            None => format!("已保存 · {detail}"),
        };
        return (-1, message);
    }
    if kind == 1 && activated {
        return (3, format!("Steam 已刷新布局 · {file} · 未核实逐键输出"));
    }
    (1, format!("{file} · {detail}"))
}

fn log_sync(result: &Res<Value>, elapsed_ms: u64) {
    if cfg!(test) {
        return;
    }
    let dir = crate::root().join("Data");
    let _ = std::fs::create_dir_all(&dir);
    let detail = match result {
        Ok(v) => format!("ok {v}"),
        Err(e) => format!("err {e}"),
    };
    crate::runtime_log::append(
        &dir.join("steam-sync.log"),
        &format!("elapsed_ms={elapsed_ms} {detail}"),
    );
}

#[cfg(test)]
fn selection_result(result: Res<Value>) -> (i32, String) {
    selection_result_timed(result, 0)
}

fn selection_result_timed(result: Res<Value>, elapsed_ms: u64) -> (i32, String) {
    log_sync(&result, elapsed_ms);
    match result {
        Ok(v) if v["mirrorUnconfirmed"] == true => (
            -1,
            "虚拟手柄已选中布局，但中转手柄未确认应用，请检查连接后重新同步".into(),
        ),
        Ok(v) if v["mirrorConflict"] == true => (
            -1,
            "Steam 已选中布局，但中转布局存在冲突或写入失败，已保留原文件".into(),
        ),
        Ok(v) if v["controllerTypeMismatch"] == true => {
            let vdf = friendly_controller_type(v["vdfType"].as_str().unwrap_or(""));
            let target = friendly_controller_type(v["targetType"].as_str().unwrap_or(""));
            (
                -1,
                format!(
                    "布局手柄类型不匹配：该 VDF 适用于 {vdf}，当前目标手柄为 {target}，未提交至 Steam。"
                ),
            )
        }
        Ok(v) if v["connected"] == true && v["applied"] == true && v["verified"] == true => {
            if v["checked"].as_u64().unwrap_or_default() > 0 && v["checked"] == v["expected"] {
                (1, "Steam 已选中布局并核对输入行为，未核实实际输出".into())
            } else {
                (1, "Steam 已选中布局，未核实实际输出".into())
            }
        }
        Ok(v) if v["virtualMissing"] == true => (
            -1,
            "Steam 未识别到唯一匹配的虚拟手柄，请启动对应类型的输出后重试".into(),
        ),
        Ok(v) if v["connected"] != true => (-1, "请连接实体手柄后重试".into()),
        Ok(v) if v["editorBusy"] == true => (
            -1,
            "Steam 正在编辑布局，请在 Steam 中完成编辑后再同步".into(),
        ),
        Ok(v) if v["disabled"] == true => (
            -1,
            "Steam 尚未确认手柄已启用 Steam Input，请稍后重试".into(),
        ),
        Ok(v) if v["reloadFailed"] == true => (-1, "Steam 未能刷新布局编辑器，请稍后重试".into()),
        Ok(v) if v["modeMismatch"] == true => (
            -1,
            "Steam 中的摇杆或触控板行为与本地布局不一致，请重新同步".into(),
        ),
        Ok(v) if v["rejected"] == true => (-1, "Steam 拒绝使用所选布局".into()),
        Ok(_) => (-1, "Steam 未确认所选布局，请重新选择".into()),
        Err(e) => (-1, e),
    }
}

fn matches_target(path: &Path, game: bool, app: u32, studio: &str) -> bool {
    path.parent()
        .and_then(Path::file_name)
        .and_then(|s| s.to_str())
        .is_some_and(|folder| {
            if game {
                app != 0 && folder == app.to_string()
            } else {
                folder.eq_ignore_ascii_case(studio)
            }
        })
}
#[test]
fn rejects_cross_mode_apply() {
    let studio = Path::new("config/SteamInput Studio/layout.vdf");
    let game = Path::new("config/824270/layout.vdf");
    let folder = "steaminputstudio";
    assert!(matches_target(game, true, 824270, folder));
    assert!(!matches_target(game, true, 42, folder));
    assert!(!matches_target(studio, true, 824270, folder));
    assert!(!matches_target(studio, false, 0x80000001, folder));
    assert!(matches_target(
        studio,
        false,
        0x80000001,
        "steaminput studio"
    ));
    assert!(matches_target(
        Path::new("config/SteamInputStudio/custom.vdf"),
        false,
        0x80000001,
        folder
    ));
    assert!(!matches_target(game, false, 0x80000001, folder));
}
fn current(sent: u64, now: u64, app: u32, selected: Option<u32>) -> bool {
    sent != 0 && now == sent && selected == Some(app)
}
#[test]
fn primary_confirmation_requires_the_observed_controller_and_url() {
    for current in ["", "usercloud://42/中文", "autosave://D:/Steam/42/older.vdf"] {
        let mut active = json!({
            "connected":true, "url":current,
            "primaryGuard":{"identity":"exact serial and slot", "url":current},
        });
        assert_eq!(primary_guard(&active).unwrap(), &active["primaryGuard"]);
        active["url"] = json!("usercloud://42/newer");
        assert!(primary_guard(&active).is_err());
    }
    for guard in [
        Value::Null,
        json!({}),
        json!({"identity":"","url":""}),
        json!({"identity":"pad","url":null}),
    ] {
        let active = json!({"connected":true,"url":"","primaryGuard":guard});
        assert!(primary_guard(&active).is_err());
    }
}

#[test]
fn cancelled_submission_and_peers_cannot_run_after_mode_switch() {
    let mut sync = Sync::default();
    let old = sync.permit.clone();
    let peer = old.clone();
    sync.scrub_for_mode_switch();
    assert!(!old.valid() && !peer.valid() && sync.permit.valid());
    let reply = guarded_submit(0, Path::new("never-read.vdf"), Some(1), "old", true, &old).unwrap();
    assert_eq!(reply["preferSteam"], true);
    let (kind, _) = selection_result(Ok(
        json!({"connected":true,"verified":true,"applied":true,"mirrorConflict":true}),
    ));
    assert_eq!(kind, -1);
}

#[test]
fn stale_response() {
    assert!(current(4, 4, 10, Some(10)));
    assert!(!current(4, 5, 10, Some(10)));
    assert!(!current(4, 4, 10, Some(20)));
    assert!(!current(0, 0, 10, Some(10)))
}

#[test]
fn repeated_cache_hits_remain_status_only_even_after_mode_checks() {
    let log = "SetSelectedConfigForApp - idx 1 app: sisr studio, 0 CLOUD_sisr studio/fps__NS 0 1\n\
        Add to Config Cache Request 1 2582837875 - adopting binding 4159\n\
        Queueing activation for controller: 1 app: -1712129421\n\
        HID: Add to Config Cache - full cache hit 1 2582837875";
    let active = activation(log, 2582837875, 1, "usercloud://sisr studio/fps__NS");
    assert!(!active);
    let reply = json!({"connected":true,"applied":true,"verified":true,
                       "selected":true,"checked":2,"expected":2});
    let (kind, detail) = selection_result(Ok(reply));
    for created in [Some(false), Some(false), Some(true), None] {
        let (state, message) = selection_feedback(kind, active, created, "fps__NS.vdf", &detail);
        assert_eq!(state, 1);
        assert!(message.contains("已选中") && !message.contains("已应用"));
    }
}

#[test]
fn only_confirmed_activation_can_raise_success_and_refresh_failure_wins() {
    for created in [Some(false), Some(true), None] {
        let (state, message) = selection_feedback(1, true, created, "demo.vdf", "");
        assert_eq!(state, 3);
        assert!(message.contains("未核实逐键输出") && !message.contains("已应用"));
        let (state, message) = selection_feedback(-1, true, created, "demo.vdf", "刷新失败");
        assert_eq!(state, -1);
        assert!(message.contains("刷新失败") && !message.contains("已应用"));
    }
}

#[test]
fn a_verified_virtual_slot_cannot_hide_a_failed_mirror() {
    for reply in [
        Err("timeout".to_owned()), Ok(json!({"applied":false})),
        Ok(json!({"connected":false})), Ok(json!({"editorBusy":true})),
        Ok(json!({"mirrorConflict":true})), Ok(json!({"mirrorChanged":true})),
    ] {
        let mut primary = json!({"connected":true,"applied":true,"verified":true,"activated":true});
        merge_mirror_reply(&mut primary, reply);
        assert_ne!(primary["verified"], true);
        assert_ne!(primary["mirrorSynced"], true);
        assert!(selection_result(Ok(primary)).0 < 0);
    }
    let mut main = json!({"connected":true,"applied":true,"verified":true});
    merge_mirror_reply(&mut main, Ok(json!({"applied":true,"verified":true,"activated":true})));
    assert_eq!(main["mirrorSynced"], true);
    assert_ne!(main["activated"], true);
    assert_eq!(selection_result(Ok(main)).0, 1);
}

#[test]
fn only_verified_choices_report_success() {
    assert_eq!(
        selection_result(Ok(json!({"applied":true,"verified":true,"connected":true}))).0,
        1
    );
    for reply in [
        json!({"connected":false}),
        json!({"connected":false,"applied":true,"verified":true}),
        json!({"connected":true,"applied":true}),
        json!({"connected":true,"applied":false,"rejected":true}),
    ] {
        assert_eq!(selection_result(Ok(reply)).0, -1);
    }
    assert_eq!(selection_result(Err("离线".into())).0, -1);
}

#[test]
fn reads_active_sticks_and_trackpads_per_preset() {
    let vdf = r#"controller_mappings {
        group { id 1 mode joystick_move }
        group { id 2 mode joystick_mouse }
        group { id 3 mode dpad }
        group { id 4 mode single_button }
        group { id 5 mode scrollwheel }
        group { id 6 mode absolute_mouse }
        group { id 7 mode disabled }
        group { id 8 mode hotbar_menu }
        group { id 9 mode hotbar }
        preset { id 0 group_source_bindings {
            1 "joystick inactive" 2 "joystick active" 3 "joystick active modeshift"
            1 "right_joystick active" 4 "left_trackpad active" 5 "right_trackpad active"
            3 "dpad active" 6 "gyro active" 7 "right_trackpad inactive"
        } }
        preset { id 4 group_source_bindings {
            6 "center_trackpad active" 7 "joystick active" 8 "right_joystick active"
        } }
        preset { id 5 group_source_bindings { 9 "right_joystick active" } }
    }"#;
    assert_eq!(
        source_modes(vdf).unwrap(),
        vec![
            (0, 3, 7, false),
            (0, 3, 1, true),
            (0, 12, 6, false),
            (0, 1, 15, false),
            (0, 2, 9, false),
            (4, 11, 4, false),
            (4, 3, 20, false),
            (4, 12, 19, false),
            (5, 12, 19, false),
        ]
    );
}

#[test]
fn saved_layout_may_still_be_inactive() {
    for flag in ["disabled", "editorBusy", "reloadFailed", "modeMismatch"] {
        let mut reply = json!({"connected":true,"applied":false});
        reply[flag] = json!(true);
        let (kind, message) = selection_result(Ok(reply));
        assert_eq!(kind, -1);
        assert!(!message.contains("未确认所选布局"));
    }
}

#[test]
fn maps_preset_names_and_cleans_only_stale_timestamped_internal_vdfs() {
    let vdf = r#"controller_mappings {
        preset { id "0" name "Default" }
        preset { id "1" name "Preset_1000001" }
        preset { id "5" name "StudioSet5" }
    }"#;
    let names = preset_names(vdf).unwrap();
    assert_eq!(names.get("0").map(String::as_str), Some("Default"));
    assert_eq!(names.get("1").map(String::as_str), Some("Preset_1000001"));
    assert_eq!(names.get("5").map(String::as_str), Some("StudioSet5"));

    let dir = std::env::temp_dir().join(format!(
        "sisr-cleanup-internal-{}-{}",
        std::process::id(),
        crate::version()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    for name in [
        "用户布局.vdf",
        "_studio_physical.vdf",
        "_studio_physical_1798161248_3.vdf",
        "_studio_virtual_1798161248_3.vdf",
        "_STUDIO_VIRTUAL.VDF",
        "_studio_virtual_我的配置.vdf",
        "_studio_physical_1798161248_3_备份.vdf",
        "_studio_virtual_1_3.vdf",
        "_studio_virtual_1798161248_.vdf",
    ] {
        std::fs::write(dir.join(name), vdf).unwrap();
    }
    assert!(!is_physical_mirror_stem("用户布局"));
    assert!(is_physical_mirror_stem("_studio_physical"));
    assert!(is_physical_mirror_stem("_studio_physical_1798161248_3"));
    assert!(is_physical_mirror_stem("_studio_virtual_1798161248_3"));
    cleanup_stale_internal_files(&dir);
    assert!(dir.join("用户布局.vdf").is_file());
    assert!(dir.join("_studio_physical.vdf").is_file());
    assert!(!dir.join("_studio_physical_1798161248_3.vdf").exists());
    assert!(!dir.join("_studio_virtual_1798161248_3.vdf").exists());
    assert!(!dir.join("_STUDIO_VIRTUAL.VDF").exists());
    for name in [
        "_studio_virtual_我的配置.vdf",
        "_studio_physical_1798161248_3_备份.vdf",
        "_studio_virtual_1_3.vdf",
        "_studio_virtual_1798161248_.vdf",
    ] {
        assert_eq!(std::fs::read_to_string(dir.join(name)).unwrap(), vdf);
        assert!(!catalog::is_internal_layout(&dir.join(name)));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

// Persist the old per-shortcut preference before disabling it, including across a crash.
pub fn output_gate(pause: bool) -> Res<()> {
    static CHANGE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = CHANGE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = crate::root().join("Data");
    let path = dir.join("studio-input-pause.json");
    if !pause && !path.try_exists().map_err(|e| e.to_string())? {
        return Ok(());
    }
    let id = app(false).ok_or("无法定位 Steam 中的应用入口")?;
    if id < 0x80000000 {
        return Err("只允许切换本应用的 Steam 输入".into());
    }
    let account = catalog::apps().ok_or("无法确认 Steam 账号")?;
    let call = |body| request_input(id, None, None, Some(body), None);
    let prior = if pause {
        if catalog::active() != id {
            return Err("请从 Steam 启动本应用后暂停映射".into());
        }
        let v = call(json!({"gate":"read"}))?;
        let old = v["prior"]
            .as_u64()
            .filter(|v| matches!(v, 1 | 2))
            .ok_or("无法确认 Steam 输入原设置")?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        use std::io::Write;
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let tmp = dir.join(format!("pause-{nonce}.tmp"));
        let mut file = std::fs::File::create_new(&tmp).map_err(|e| e.to_string())?;
        let record = json!({"id":id,"account":account,"prior":old});
        file.write_all(record.to_string().as_bytes())
            .and_then(|_| file.sync_all())
            .and_then(|_| {
                drop(file);
                std::fs::hard_link(&tmp, &path)
            })
            .inspect_err(|_| {
                let _ = std::fs::remove_file(&tmp);
            })
            .map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(tmp);
        old
    } else {
        let record: Value =
            serde_json::from_slice(&std::fs::read(&path).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        if record["id"] != id || record["account"] != json!(account) {
            return Err("Steam 账户或入口已变化，未覆盖现有设置".into());
        }
        record["prior"]
            .as_u64()
            .filter(|v| matches!(v, 1 | 2))
            .ok_or("暂停记录无效")?
    };
    let (expected, value) = if pause { (prior, 0) } else { (0, prior) };
    let response = call(json!({"gate":"set","expected":expected,"value":value}))?;
    if response["changed"] == true && !pause && matches!(response["prior"].as_u64(), Some(1 | 2)) {
        // A manual re-enable supersedes our saved preference.
        std::fs::remove_file(path).map_err(|e| e.to_string())?;
        return Ok(());
    }
    if response["ok"] != true {
        return Err("Steam 未确认输入设置，请重试".into());
    }
    if !pause {
        std::fs::remove_file(path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[test]
fn newer_peer_wins_regardless_of_controller_index() {
    let dir = std::env::temp_dir().join(format!(
        "sisr-newer-{}-{}",
        std::process::id(),
        crate::version()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let a = dir.join("src.vdf");
    let b = dir.join("output.vdf");
    let t = std::time::SystemTime::now();
    for p in [&a, &b] {
        std::fs::File::create(p).unwrap().set_modified(t).unwrap();
    }
    let candidate = |p: &Path| Some((p.to_owned(), String::new(), true));
    assert!(newest_peer(candidate(&a), candidate(&b)).is_err());
    std::fs::File::create(&b)
        .unwrap()
        .set_modified(t + Duration::from_millis(10))
        .unwrap();
    assert_eq!(
        newest_peer(candidate(&a), candidate(&b)).unwrap(),
        (None, candidate(&b))
    );
    assert_eq!(
        newest_peer(candidate(&b), candidate(&a)).unwrap(),
        (candidate(&b), None)
    );
    assert!(!is_newer_than(&a, &dir.join("missing")));
    std::fs::write(&a, include_str!("../examples/demo.vdf")).unwrap();
    let mut ed = crate::Editor::load(&a).unwrap();
    ed.profile = ed.profile.replace(0, 0, "key_press X").unwrap();
    let newer = modified(&a).unwrap() + Duration::from_secs(1);
    std::fs::File::create(&b)
        .unwrap()
        .set_modified(newer)
        .unwrap();
    ed.edited_at = Some(newer);
    assert!(resume_draft(&mut ed, &candidate(&b).unwrap(), 0, false, &dir).is_err());
    ed.edited_at = Some(newer + Duration::from_millis(1));
    assert!(!resume_draft(&mut ed, &candidate(&b).unwrap(), 0, false, &dir).unwrap());
    assert!(ed.profile.text.contains("key_press X"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn opening_steam_keeps_the_pending_saved_version_until_close() {
    let mut sync = Sync::default();
    let path = PathBuf::from("saved-layout.vdf");
    sync.pending = Some((42, path.clone(), 7));
    sync.protect_native_editor();
    sync.protect_native_editor();
    assert_eq!(sync.deferred_save, Some((path, 7)));
    sync.cancel();
    assert!(sync.deferred_save.is_none());
}

#[test]
fn delay_protection_checks_both_ends_before_discarding_older_autosave() {
    let named=(PathBuf::from("owned.vdf"),String::new(),false);
    let source=(PathBuf::from("a.vdf"),String::new(),true);
    let other=(PathBuf::from("foreign.vdf"),String::new(),false);
    let find=|s,o|recovery_candidate(Some(&named.0),Some(&source.0),s,o);
    assert_eq!(find(Some(&source),Some(&named)),Some(&source));
    assert_eq!(find(Some(&named),Some(&source)),Some(&source));
    assert_eq!(find(Some(&other),Some(&source)),None);
    assert_eq!(find(Some(&named),None),None);
    assert_eq!(find(Some(&source),None),Some(&source));
    let same=(named.0.clone(),String::new(),true);
    for (a,b) in [(&named,&same),(&same,&named)]{
        assert_eq!(recovery_candidate(Some(&named.0),None,Some(a),Some(b)),Some(&same));
    }
    assert!(recovery_candidate(Some(&named.0),None,Some(&named),Some(&other)).is_none());
}

//! Steam Input bridge. Only talk to Steam's local SharedJSContext when already enabled.
use crate::{catalog, desktop, ui::Studio};
use serde_json::{Value, json};
use std::{
    ffi::c_void,
    path::{Path, PathBuf},
    ptr::null,
    thread,
    time::{Duration, Instant},
};
type H = *mut c_void;
#[link(name = "winhttp")]
unsafe extern "system" {
    fn WinHttpOpen(
        agent: *const u16,
        access: u32,
        proxy: *const u16,
        bypass: *const u16,
        flags: u32,
    ) -> H;
    fn WinHttpConnect(session: H, host: *const u16, port: u16, reserved: u32) -> H;
    fn WinHttpOpenRequest(
        conn: H,
        verb: *const u16,
        path: *const u16,
        ver: *const u16,
        refer: *const u16,
        accept: *const *const u16,
        flags: u32,
    ) -> H;
    fn WinHttpSetTimeouts(h: H, resolve: i32, connect: i32, send: i32, receive: i32) -> i32;
    fn WinHttpSetOption(h: H, option: u32, b: *const u8, n: u32) -> i32;
    fn WinHttpSendRequest(
        h: H,
        headers: *const u16,
        hn: u32,
        extra: *const u8,
        en: u32,
        total: u32,
        ctx: usize,
    ) -> i32;
    fn WinHttpReceiveResponse(h: H, reserved: *const u8) -> i32;
    fn WinHttpReadData(h: H, buf: *mut u8, size: u32, n: *mut u32) -> i32;
    fn WinHttpWebSocketCompleteUpgrade(h: H, ctx: usize) -> H;
    fn WinHttpWebSocketSend(h: H, ty: u32, b: *const u8, n: u32) -> u32;
    fn WinHttpWebSocketReceive(h: H, b: *mut u8, n: u32, count: *mut u32, ty: *mut u32) -> u32;
    fn WinHttpCloseHandle(h: H) -> i32;
}
type Res<T> = Result<T, String>;
struct Handle(H);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn handle(h: H) -> Res<Handle> {
    if h.is_null() {
        Err("尚未连接 Steam 布局编辑器".into())
    } else {
        Ok(Handle(h))
    }
}
fn request(c: &Handle, path: &str, ws: bool) -> Res<Handle> {
    unsafe {
        let r = handle(WinHttpOpenRequest(
            c.0,
            wide("GET").as_ptr(),
            wide(path).as_ptr(),
            null(),
            null(),
            null(),
            0,
        ))?;
        let policy = 0u32;
        if WinHttpSetOption(r.0, 88, (&policy as *const u32).cast(), 4) == 0 {
            return Err("无法确认连接仅限本机，已停止同步".into());
        }
        if ws && WinHttpSetOption(r.0, 114, null(), 0) == 0 {
            return Err("无法连接 Steam".into());
        }
        if WinHttpSendRequest(r.0, null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(r.0, null()) == 0
        {
            return Err("Steam 控制器设置尚未就绪，请稍后重试".into());
        }
        Ok(r)
    }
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
            // The shared layout keeps touch bindings for PS4. Do not ask Steam
            // to activate a touch surface on the other two virtual models.
            if matches!(source, 1 | 2 | 11) && matches!(root.text("controller_type"), "controller_xbox360" | "controller_switch2_pro") {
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
pub fn open_editor(app: u32, target: Option<i32>) -> Res<bool> {
    if target.is_some() && crate::shortcut::id() != Some(app) {
        return Err("Steam 快捷方式已更改，请重新选择布局".into());
    }
    let v = request_input(app, None, None, Some(json!({"openEditor":true})), target)?;
    if v["editorBusy"] == true {
        return Err("Steam 中有未保存的布局或正在切换手柄，请先完成编辑".into());
    }
    if v["requested"] != true {
        return Err("Steam 未接受打开控制器布局的请求，请检查客户端状态".into());
    }
    Ok(v["targeted"] == true)
}

pub fn startup_probe(id: u32, target: Option<i32>) -> bool {
    request_input(id, None, None, Some(json!({"startupProbe":true})), target)
        .is_ok_and(|result| result["connected"] == true)
}

fn ensure_game_input(id: u32) -> Res<Value> {
    let result = request_input(id, None, None, Some(json!({"gameInput":true})), None)?;
    if result["connected"] == false {
        return Err("Steam 未识别到本地实体手柄，未提交布局。".into());
    }
    if result["ok"] != true || !result["physical"].is_string() || !catalog::still_selected(id) {
        return Err("未能确认所选游戏已启用 Steam Input，未提交布局。".into());
    }
    Ok(result["physical"].clone())
}

fn submit_layout(id: u32, path: Option<&Path>, target: Option<i32>) -> Res<Value> {
    if target.is_none() && path.is_some() {
        let physical = ensure_game_input(id)?;
        return request_input(id, path, None, Some(json!({"physical":physical})), None);
    }
    request_input(id, path, None, None, target)
}

pub fn enable_empty_game(u: &Studio, id: u32) {
    use slint::ComponentHandle;
    let weak = u.as_weak();
    thread::spawn(move || {
        let result = ensure_game_input(id);
        let _ = weak.upgrade_in_event_loop(move |w| {
            if w.get_game_mode() && w.get_layout_game_id() == id as i32
                && w.get_sync_result() == 0 && !w.get_dirty() && catalog::still_selected(id)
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
    let id: u32 = std::env::var("STUDIO_TEST_GAME_ID").unwrap().parse().unwrap();
    catalog::select_game(id).unwrap();
    assert!(catalog::still_selected(id));
    let path = catalog::preferred(true).unwrap();
    let read = |app| request_input(app, None, None, Some(json!({"gate":"read"})), None).unwrap();
    let controls = || [824270,413080,413090,2970255736].map(read);
    let before = controls();
    println!("controls={before:?} game={} file={:?}", read(id), path.file_name());
    let result = submit_layout(id, Some(&path), None);
    println!("game={} result={result:?}", read(id));
    assert_eq!(controls(), before);
    assert_eq!(read(id)["prior"], 2);
    assert_eq!(result.unwrap()["verified"], true);
}

fn request_input(
    app: u32,
    file: Option<&Path>,
    label: Option<i32>,
    gate: Option<Value>,
    target: Option<i32>,
) -> Res<Value> {
    // Only layout reads/writes in game mode have neither an explicit virtual
    // controller target nor a shortcut-only gate or rename command.
    let game_request = target.is_none() && label.is_none() && (file.is_some() || gate.as_ref().is_none_or(|v| v["openEditor"] == true || v["gameInput"] == true));
    let guard_game = || -> Res<()> {
        if game_request
            && (!catalog::still_selected(app)
                || file.is_some_and(|path| !catalog::is_current_layout(path, true)))
        {
            return Err("所选游戏已退出、切换或账号已改变，未继续同步。".into());
        }
        Ok(())
    };
    guard_game()?;
    let dir = catalog::steam().ok_or("Steam 未找到")?;
    if !dir.join(".cef-enable-remote-debugging").is_file() || app == 0 {
        return Err("请在「组件管理」中启用 Steam 布局同步，并重启 Steam".into());
    }
    let choice = if let Some(g) = gate.as_ref().filter(|_| file.is_none()) {
        g.clone()
    } else if let Some(mode) = label {
        json!({"rename":mode})
    } else if let Some(path) = file {
        let root = catalog::apps().ok_or("Steam 账号不可用")?;
        let folder = path.parent().ok_or("无效路径")?;
        let name = folder
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("无效目录")?;
        if folder.parent() != Some(&root)
            || (name != app.to_string()
                && !crate::shortcut::identity()
                    .is_some_and(|(id, folder)| id == app && name.eq_ignore_ascii_case(&folder)))
            || !path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("vdf"))
            || !path.is_file()
        {
            return Err("请选择当前 Steam 账号下与目标游戏或应用对应的布局".into());
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("无效文件名")?;
        let text = std::fs::read_to_string(path).map_err(|_| "无法读取已保存的布局")?;
        json!({
            "stem": stem,
            "requireGameInput": game_request,
            "physical": gate.as_ref().and_then(|v| v.get("physical")),
            "local": format!("autosave://{}", path.display().to_string().replace('\\', "/")),
            "cloud": format!("usercloud://{name}/{stem}"),
            "modes": source_modes(&text)?,
        })
    } else {
        Value::Null
    };
    // Restrict both discovery and websocket traffic to loopback, no proxy, redirects or user-supplied JS.
    let mut buf = [0u8; 8192];
    unsafe {
        let session = handle(WinHttpOpen(
            wide(crate::PRODUCT_NAME).as_ptr(),
            1,
            null(),
            null(),
            0,
        ))?;
        if WinHttpSetTimeouts(session.0, 700, 800, 1200, 2400) == 0 {
            return Err("无法设置超时".into());
        }
        let conn = handle(WinHttpConnect(
            session.0,
            wide("127.0.0.1").as_ptr(),
            8080,
            0,
        ))?;
        let r = request(&conn, "/json/list", false)?;
        let mut data = vec![];
        loop {
            let mut n = 0;
            if WinHttpReadData(r.0, buf.as_mut_ptr(), buf.len() as u32, &mut n) == 0
                || data.len() > 1024 * 1024
            {
                return Err("无法读取 Steam 窗口信息".into());
            }
            if n == 0 {
                break;
            }
            data.extend_from_slice(&buf[..n as usize])
        }
        let list: Value = serde_json::from_slice(&data).map_err(|_| "Steam 尚未准备好")?;
        let context = list
            .as_array()
            .and_then(|rows| {
                rows.iter().find(|t| {
                    t["title"] == "SharedJSContext"
                        && t["url"]
                            .as_str()
                            .is_some_and(|s| s.starts_with("https://steamloopback.host/"))
                })
            })
            .ok_or("Steam 布局编辑器尚未就绪，请稍后重试")?;
        let id = context["id"]
            .as_str()
            .filter(|s| {
                !s.is_empty()
                    && s.len() < 90
                    && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
            })
            .ok_or("无法识别 Steam 布局编辑器窗口")?;
        let upgrade = request(&conn, &format!("/devtools/page/{id}"), true)?;
        let ws = handle(WinHttpWebSocketCompleteUpgrade(upgrade.0, 0))?;
        let log = dir.join("logs/controller.txt");
        let offset = file
            .and_then(|_| std::fs::metadata(&log).ok())
            .map(|m| m.len());
        let code = include_str!("steam_input.js");
        let expr = format!("({code})({app},{choice},{})", json!(target));
        let payload=json!({"id":1,"method":"Runtime.evaluate","params":{"expression":expr,"returnByValue":true,"awaitPromise":true}}).to_string();
        // Connecting to Steam may have taken seconds. Revalidate before
        // dispatch, never retarget the queued operation to a newer game.
        guard_game()?;
        if WinHttpWebSocketSend(ws.0, 2, payload.as_ptr(), payload.len() as u32) != 0 {
            return Err("Steam 布局请求失败".into());
        }
        data.clear();
        for _ in 0..48 {
            let (mut n, mut ty) = (0, 0);
            if WinHttpWebSocketReceive(ws.0, buf.as_mut_ptr(), buf.len() as u32, &mut n, &mut ty)
                != 0
                || !matches!(ty, 2 | 3)
            {
                return Err("Steam 未响应".into());
            }
            data.extend_from_slice(&buf[..n as usize]);
            if ty == 3 {
                continue;
            }
            let answer: Value =
                serde_json::from_slice(&data).map_err(|_| "无法读取 Steam 的响应")?;
            data.clear();
            if answer["id"] != 1 {
                continue;
            }
            let v = &answer["result"]["result"]["value"];
            if !v.is_object() {
                return Err("暂时无法同步 Steam 布局，请稍后重试".into());
            }
            let mut result = v.clone();
            if let (Some(start), Some(index), Some(url)) =
                (offset, v["index"].as_u64(), v["selectedURL"].as_str())
                && v["selected"] == true
                && v["verified"] == true
            {
                use std::io::{Read, Seek, SeekFrom};
                for attempt in 0..5 {
                    if attempt > 0 {
                        thread::sleep(std::time::Duration::from_millis(80));
                    }
                    let Ok(mut f) = std::fs::File::open(&log) else {
                        break;
                    };
                    if f.seek(SeekFrom::Start(start)).is_err() {
                        break;
                    }
                    let mut bytes = Vec::new();
                    if f.take(131072).read_to_end(&mut bytes).is_err() {
                        break;
                    }
                    if activation(&String::from_utf8_lossy(&bytes), app, index, url) {
                        result["activated"] = json!(true);
                        break;
                    }
                }
            }
            return Ok(result);
        }
        Err("Steam 布局查询超时".into())
    }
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
    Source { check: Instant },
    Steam { start: Instant, next: Instant },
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
            *self = Self::Source { check: now + Duration::from_millis(150) };
        } else if !matches!(self, Self::Steam { .. }) {
            *self = Self::Steam { start: now, next: now };
        }
    }
    fn retry_unseen(&mut self, reply: &Res<Value>, now: Instant) -> bool {
        let Self::Steam { start, next } = self else { return false };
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
        *next = now + Duration::from_millis(if elapsed < Duration::from_secs(2) { 250 } else { 700 });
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
        let mode = (!u.get_game_mode() && u.get_target_mode() < 0
            && output_ready(u.get_running(), u.get_stopping(), u.get_output_stage()))
            .then(|| crate::ps::active(u.get_mode()));
        if mode != self.mode {
            *self = Self { mode, ..Default::default() };
        }
        let Some(mode) = mode else { return };
        if let Some(task) = &self.task {
            if !task.is_finished() { return; }
            if self.task.take().unwrap().join().unwrap_or(false) {
                self.attempts = 0;
                self.next = Some(Instant::now() + Duration::from_secs(30));
            }
        }
        if self.next.is_some_and(|t| t > Instant::now()) { return; }
        let delay = [1, 2, 4, 8, 30][self.attempts.min(4)];
        self.attempts += 1;
        self.next = Some(Instant::now() + Duration::from_secs(delay));
        self.task = Some(thread::spawn(move || {
            app(false).and_then(|id| request_input(id, None, Some(mode), None, None).ok())
                .is_some_and(|v| v["renamed"] == true || v["custom"] == true)
        }));
    }
}

#[derive(Default)]
pub struct Sync {
    pub migration: catalog::startup::Report,
    task: Option<thread::JoinHandle<(u32, Option<PathBuf>, Res<Value>)>>,
    pending: Option<(u32, PathBuf, u64)>,
    automatic: bool,
    last: Option<std::time::Instant>,
    previous: String,
    initial: bool,
    reading: bool,
    generation: u64,
    switching: Option<(u64, bool, std::time::Instant)>,
    writing: Option<PathBuf>,
    last_target: Option<(Option<i32>, Option<u32>)>,
    output_wait: OutputWait,
}
impl Sync {
    pub fn cancel(&mut self) {
        self.output_wait = OutputWait::Idle;
        self.automatic = false;
        self.pending = None;
        self.switching = None;
        self.generation = 0;
        self.initial = false;
    }
    pub fn pending_write(&self) -> bool {
        self.writing.is_some()
            || (!self.output_wait.deferred() && (self.pending.is_some() || self.switching.is_some()))
    }
    pub fn needs_fast_tick(&self) -> bool {
        if let Some(task) = &self.task {
            return task.is_finished();
        }
        self.pending.is_some() && self.output_wait.due(Instant::now())
    }
    pub fn busy_with(&self, path: &Path) -> bool {
        let same = |p: &Path| p.as_os_str().eq_ignore_ascii_case(path.as_os_str());
        self.writing.as_deref().is_some_and(same)
            || (!self.output_wait.deferred() && self.pending.as_ref().is_some_and(|(_, p, _)| same(p)))
    }
    pub fn follow(&mut self) {
        self.cancel();
        self.initial = true;
        self.previous.clear();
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
            crate::notify_layout(u, 0, format!("{label} {}，{next}", ed.file));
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
            self.pending = None;
            self.interrupted(u);
            self.cancel();
            self.previous.clear();
            self.initial = !u.get_dirty();
            u.set_sync_result(0);
        }
        target
    }
    pub fn send(&mut self, u: &Studio, p: &Path, version: u64) {
        self.track_target(u);
        self.cancel();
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
    pub fn tick(&mut self, u: &Studio, ed: &mut crate::Editor) {
        let target = self.track_target(u);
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
            let Ok((id, sent, r)) = self.task.take().unwrap().join() else {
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
                self.output_wait = OutputWait::Idle;
                let activated = r.as_ref().is_ok_and(|v| v["activated"] == true)
                    && ed.base == ed.profile.text
                    && std::fs::read_to_string(&p).is_ok_and(|text| text == ed.base);
                let (mut kind, mut detail) = selection_result(r);
                if kind > 0 {
                    self.previous.clear();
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
                u.set_sync_result(if kind > 0 && activated { 3 } else { kind });
                if let Some((_, created, _)) = self.switching.take() {
                    let local = if created { "已创建" } else { "已打开" };
                    let msg = if kind > 0 {
                        if activated {
                            format!("已应用新配置 · {}", ed.file)
                        } else {
                            format!("已选中 {}，尚未确认生效", ed.file)
                        }
                    } else {
                        format!("关联失败 · {detail}。{local}本地布局 {}", ed.file)
                    };
                    crate::notify_layout(u, kind, msg);
                } else {
                    if activated && kind > 0 {
                        crate::notify_layout(u, 1, format!("已应用新配置 · {}", ed.file));
                    } else if kind < 0 {
                        crate::notify(u, -1, format!("已保存 · {detail}"));
                    } else {
                        u.set_status(format!("已保存 · {detail}").into());
                    }
                }
                if kind > 0 && ed.legacy.is_some() && self.pending.is_none()
                    && ed.profile.text == ed.base && std::fs::read_to_string(&p).is_ok_and(|t|t==ed.base) {
                    match catalog::archive_confirmed(ed,u.get_game_mode()) {
                        Ok(true) => { u.invoke_refresh(); u.set_status("原始布局已移至配置备份中的「非规范布局」".into()); }
                        Ok(false) => {}
                        Err(e) => crate::notify(u,-1,format!("布局已应用，原件未归档 · {e}")),
                    }
                }
            } else if let Ok(v) = r {
                if target.is_some() && !ready {
                    self.initial |= self.reading;
                    self.previous.clear();
                    return;
                }
                if v["virtualMissing"] == true {
                    self.previous.clear();
                    if self.reading {
                        u.set_status("尚未识别对应虚拟手柄，当前显示本地布局".into());
                    }
                    return;
                }
                let url = v["url"]
                    .as_str()
                    .unwrap_or_default()
                    .replace('\\', "/")
                    .to_lowercase();
                if !url.is_empty()
                    && self.previous != url
                    && !u.get_dirty()
                    && !u.get_timeline()
                    && (u.get_syncing() || self.reading)
                    && self.pending.is_none()
                {
                    let stem = url
                        .rsplit('/')
                        .next()
                        .unwrap_or("")
                        .trim_end_matches(".vdf");
                    let folder = if u.get_game_mode() {
                        id.to_string()
                    } else {
                        crate::shortcut::layout_folder()
                    };
                    let Some(root) = catalog::apps() else { return };
                    let base = root.join(&folder);
                    if u.get_game_mode() && !game_url(&url, id, &base) {
                        return;
                    }
                    if let Some(p) = std::fs::read_dir(&base)
                        .into_iter()
                        .flatten()
                        .flatten()
                        .map(|e| e.path())
                        .find(|p| {
                            p.is_file()
                                && !p.is_symlink()
                                && p.extension().is_some_and(|s| s.eq_ignore_ascii_case("vdf"))
                                && p.file_stem()
                                    .is_some_and(|s| s.to_string_lossy().to_lowercase() == stem)
                        })
                    {
                        if u.get_game_mode() && !catalog::is_current_layout(&p, true) {
                            return;
                        }
                        if ed.path.as_ref() != Some(&p) {
                            if let Ok(next) = crate::Editor::load(&p) {
                                *ed = next;
                                u.set_sync_result(0);
                                ed.draw(u, 0);
                                u.set_status("已切换至 Steam 当前布局。".into())
                            }
                        }
                        self.previous = url;
                    } else if (url.starts_with(&format!("usercloud://{}/", folder.to_lowercase()))
                        || url.starts_with(&format!("autosave://{}/", base.to_string_lossy().replace('\\', "/").to_lowercase())))
                        && let Some(p)=self.migration.redirect(&base,stem,u.get_mode())
                        && catalog::is_current_layout(&p,u.get_game_mode())
                        && let Ok(next)=crate::Editor::load(&p) {
                        self.previous=url;
                        *ed=next;
                        ed.draw(u,0);
                        self.select(u,ed,false);
                        return;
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
        if self.task.is_some() || (!self.initial && !u.get_syncing() && self.pending.is_none()) {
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
            && !self.initial
            && (!u.get_syncing() || self.last.is_some_and(|t| t.elapsed().as_millis() < 1300))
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
        self.writing = path.clone();
        self.generation = ed.version;
        self.reading = self.initial;
        self.initial = false;
        self.last = Some(std::time::Instant::now());
        self.task = Some(thread::spawn(move || {
            let r = submit_layout(id, path.as_deref(), target);
            (id, path, r)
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
    sync.output_wait.observe(false, Instant::now() + Duration::from_secs(30));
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

fn game_url(url: &str, id: u32, base: &Path) -> bool {
    let Some((dir, file)) = url.rsplit_once('/') else {
        return false;
    };
    if file.is_empty() || file == "." || file == ".." {
        return false;
    }
    dir == format!("usercloud://{id}")
        || dir
            == format!(
                "autosave://{}",
                base.to_string_lossy().replace('\\', "/").to_lowercase()
            )
}

#[test]
fn steam_confirms_the_exact_ps_path_even_when_a_legacy_layout_exists() {
    for (stem, other) in [("demo__PS", "demo__PS4"), ("demo__PS4", "demo__PS")] {
        let lines = format!(
            "SetSelectedConfigForApp - idx 1 app: test, 0 CLOUD_824270/{stem} 0 0\nHID: Add to Config Cache - modify active mapping in-place 1 824270"
        );
        assert!(activation(&lines, 824270, 1, &format!("usercloud://824270/{stem}")));
        assert!(!activation(&lines, 824270, 1, &format!("usercloud://824270/{other}")));
    }
}

#[test]
fn same_named_layout_from_another_game_or_client_is_never_followed() {
    let base = Path::new(r"D:\Steam\user\config\824270");
    for url in [
        "usercloud://824270/profile",
        "autosave://d:/steam/user/config/824270/profile.vdf",
    ] {
        assert!(game_url(url, 824270, base));
    }
    for url in [
        "usercloud://730/profile",
        "usercloud://824270/other/profile",
        "autosave://d:/steam/other/config/824270/profile.vdf",
        "template://profile",
        "usercloud://824270/",
    ] {
        assert!(!game_url(url, 824270, base));
    }
}

fn selection_result(result: Res<Value>) -> (i32, String) {
    match result {
        Ok(v) if v["applied"] == true && v["verified"] == true => {
            if v["checked"].as_u64().unwrap_or_default() > 0 && v["checked"] == v["expected"] {
                (1, "Steam 已确认布局文件并核对输入行为".into())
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
        Ok(v) if v["disabled"] == true => {
            (-1, "Steam 尚未确认手柄已启用 Steam Input，请稍后重试".into())
        }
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
fn stale_response() {
    assert!(current(4, 4, 10, Some(10)));
    assert!(!current(4, 5, 10, Some(10)));
    assert!(!current(4, 4, 10, Some(20)));
    assert!(!current(0, 0, 10, Some(10)))
}

#[test]
fn only_verified_choices_report_success() {
    assert_eq!(
        selection_result(Ok(json!({"applied":true,"verified":true,"connected":true}))).0,
        1
    );
    for reply in [
        json!({"connected":false}),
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

// Persist the old per-shortcut preference before disabling it, including across a crash.
pub fn output_gate(pause: bool) -> Res<()> {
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

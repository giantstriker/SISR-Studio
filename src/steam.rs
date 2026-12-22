//! Steam Input bridge. Only talk to Steam's local SharedJSContext when already enabled.
use crate::{catalog, desktop, ui::Studio};
use serde_json::{Value, json};
use std::{
    ffi::c_void,
    path::{Path, PathBuf},
    ptr::null,
    thread,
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
fn bridge(app: u32, file: Option<&Path>, label: Option<i32>) -> Res<Value> {
    let dir = catalog::steam().ok_or("Steam 未找到")?;
    if !dir.join(".cef-enable-remote-debugging").is_file() || app == 0 {
        return Err("请在「组件管理」中启用 Steam 布局同步，并重启 Steam".into());
    }
    let choice = if let Some(mode) = label {
        json!({"rename":mode})
    } else if let Some(path) = file {
        let root = catalog::apps().ok_or("Steam 账号不可用")?;
        let folder = path.parent().ok_or("无效路径")?;
        let name = folder
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("无效目录")?;
        if folder.parent() != Some(&root)
            || (!name.eq_ignore_ascii_case("steaminput studio") && name != app.to_string())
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
        json!({"stem":stem,"local":format!("autosave://{}",path.display().to_string().replace('\\',"/")),"cloud":format!("usercloud://{name}/{stem}")})
    } else {
        Value::Null
    };
    // Restrict both discovery and websocket traffic to loopback, no proxy, redirects or user-supplied JS.
    let mut buf = [0u8; 8192];
    unsafe {
        let session = handle(WinHttpOpen(
            wide("SteamInput Studio").as_ptr(),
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
        let target = list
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
        let id = target["id"]
            .as_str()
            .filter(|s| {
                !s.is_empty()
                    && s.len() < 90
                    && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
            })
            .ok_or("无法识别 Steam 布局编辑器窗口")?;
        let upgrade = request(&conn, &format!("/devtools/page/{id}"), true)?;
        let ws = handle(WinHttpWebSocketCompleteUpgrade(upgrade.0, 0))?;
        let code = include_str!("steam_input.js");
        let expr = format!("({code})({app},{choice})");
        let payload=json!({"id":1,"method":"Runtime.evaluate","params":{"expression":expr,"returnByValue":true,"awaitPromise":true}}).to_string();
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
            return Ok(v.clone());
        }
        Err("Steam 布局查询超时".into())
    }
}
pub fn app(game: bool) -> Option<u32> {
    if game {
        let id = catalog::active();
        (id > 0 && id < 0x80000000).then_some(id)
    } else {
        desktop::shortcut_id()?.parse().ok()
    }
}
pub fn probe() -> String {
    match app(false)
        .ok_or("未在 Steam 库中找到「SteamInput Studio」快捷方式".into())
        .and_then(|id| bridge(id, None, None))
    {
        Ok(v) => format!(
            "Steam Input · 接口可用 · 实体手柄 {} · 活动布局 {}",
            v["connected"],
            v["url"].as_str().is_some_and(|s| !s.is_empty())
        ),
        Err(e) => e,
    }
}
#[derive(Default)]
pub struct Sync {
    task: Option<thread::JoinHandle<(u32, Option<PathBuf>, Res<Value>)>>,
    pending: Option<(u32, PathBuf, u64)>,
    last: Option<std::time::Instant>,
    previous: String,
    initial: bool,
    reading: bool,
    generation: u64,
    running_mode: Option<(i32, std::time::Instant, bool)>,
}
impl Sync {
    pub fn follow(&mut self) {
        self.pending = None;
        self.generation = 0;
        self.initial = true;
        self.previous.clear();
    }
    pub fn send(&mut self, u: &Studio, p: &Path, version: u64) {
        self.generation = 0;
        self.initial = false;
        self.pending = None;
        let game = u.get_game_mode();
        if let Some(app) = app(game)
            && matches_target(p, game, app)
        {
            self.pending = Some((app, p.to_owned(), version))
        } else {
            u.set_status("已保存到本地。此布局不属于当前游戏或应用，未同步至 Steam。".into());
        }
    }
    pub fn tick(&mut self, u: &Studio, ed: &mut crate::Editor) {
        if self.task.as_ref().is_some_and(|t| t.is_finished()) {
            let Ok((id, sent, r)) = self.task.take().unwrap().join() else {
                return;
            };
            if !current(self.generation, ed.version, id, app(u.get_game_mode())) {
                return;
            }
            if let Some(p) = sent {
                if ed.path.as_ref() != Some(&p) {
                    return;
                }
                let msg = match r {
                    Ok(v) if v["applied"] == true => "Steam 已接受布局更新".into(),
                    Ok(v) if v["connected"] != true => "布局已保存，正在等待实体手柄连接".into(),
                    Ok(_) => "布局已保存到本地，Steam 未接受此次更新".into(),
                    Err(e) => format!("已保存 · {e}"),
                };
                u.set_status(msg.into())
            } else if let Ok(v) = r {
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
                        "steaminput studio".into()
                    };
                    let Some(root) = catalog::apps() else { return };
                    let base = root.join(&folder);
                    if let Some(p) = std::fs::read_dir(base)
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
                        if ed.path.as_ref() != Some(&p) {
                            if let Ok(next) = crate::Editor::load(&p) {
                                *ed = next;
                                ed.draw(u, 0);
                                u.set_syncing(false);
                                u.set_status("已切换至 Steam 当前布局。如需自动保存，请为此布局开启实时同步。".into())
                            }
                        }
                        self.previous = url;
                    }
                }
            }
        }
        if !u.get_running() {
            self.running_mode = None;
        } else if self
            .running_mode
            .is_none_or(|(mode, _, _)| mode != u.get_mode())
        {
            self.running_mode = Some((u.get_mode(), std::time::Instant::now(), false));
        } else if let Some((mode, t, false)) = self.running_mode {
            if t.elapsed().as_millis() >= 1200
                && mode >= 0
                && self.task.is_none()
                && self.pending.is_none()
            {
                if let Some(id) = app(false) {
                    self.running_mode = Some((mode, t, true));
                    self.generation = 0;
                    self.task = Some(thread::spawn(move || {
                        let res = bridge(id, None, Some(mode));
                        (id, None, res)
                    }));
                    return;
                }
            }
        }
        if self.task.is_some() || (!self.initial && !u.get_syncing() && self.pending.is_none()) {
            return;
        }
        let Some(id) = app(u.get_game_mode()) else {
            return;
        };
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
            Some(_) => return,
            None => None,
        };
        self.generation = ed.version;
        self.reading = self.initial;
        self.initial = false;
        self.last = Some(std::time::Instant::now());
        self.task = Some(thread::spawn(move || {
            let r = bridge(id, path.as_deref(), None);
            (id, path, r)
        }))
    }
}

fn matches_target(path: &Path, game: bool, app: u32) -> bool {
    path.parent()
        .and_then(Path::file_name)
        .and_then(|s| s.to_str())
        .is_some_and(|folder| {
            if game {
                app != 0 && folder == app.to_string()
            } else {
                folder.eq_ignore_ascii_case("steaminput studio")
            }
        })
}
#[test]
fn rejects_cross_mode_apply() {
    let studio = Path::new("config/SteamInput Studio/layout.vdf");
    let game = Path::new("config/824270/layout.vdf");
    assert!(matches_target(game, true, 824270));
    assert!(!matches_target(game, true, 42));
    assert!(!matches_target(studio, true, 824270));
    assert!(matches_target(studio, false, 0x80000001));
    assert!(!matches_target(game, false, 0x80000001));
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

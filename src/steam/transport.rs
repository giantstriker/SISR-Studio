//! Local Steam CEF transport. Owns WinHTTP handles and WebSocket I/O.
use super::*;
use std::{ffi::c_void, ptr::null};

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
pub(super) fn request_input(
    app: u32,
    revision: Option<Layout<'_>>,
    label: Option<i32>,
    gate: Option<Value>,
    target: Option<i32>,
) -> Res<Value> {
    dispatch(app, revision, label, gate, target, None)
}

pub(super) fn request_rate(call: polling::Call) -> Res<Value> {
    dispatch(0, None, None, None, None, Some(call))
}

// Xbox discovery reads only the controller list, before an app is known.
// Match the whole request so a second action cannot inherit that exemption.
fn valid_input_app(
    app: u32,
    file: Option<&Path>,
    label: Option<i32>,
    gate: Option<&Value>,
    target: Option<i32>,
) -> bool {
    app != 0
        || (file.is_none()
            && label.is_none()
            && target.is_none()
            && gate == Some(&json!({"snapshotXbox": true})))
}

fn dispatch(
    app: u32,
    revision: Option<Layout<'_>>,
    label: Option<i32>,
    gate: Option<Value>,
    target: Option<i32>,
    rate: Option<polling::Call>,
) -> Res<Value> {
    let device_revision = crate::physical::revision();
    let file = revision.map(|layout| layout.path);
    let stale = || revision.is_some_and(|layout| !layout.current());
    if stale() {
        return Ok(obsolete());
    }
    // Editor actions require a live selected game. A per-app preference also
    // needs to be restored after that game exits, using its explicit ID.
    let is_mirror = gate.as_ref().is_some_and(|v| v["physicalMirror"] == true);
    let game_request = rate.is_none()
        && !is_mirror
        && target.is_none()
        && label.is_none()
        && (file.is_some()
            || gate
                .as_ref()
                .is_none_or(|v| v["gameInput"] == true));
    let guard_game = || -> Res<()> {
        if rate.is_none() && label.is_none() && device_revision != crate::physical::revision() {
            return Err("真实手柄已变化，请重新选择".into());
        }
        if gate.as_ref().is_some_and(|v| !super::mirror::valid_gate(v)) {
            return Err("中转手柄正在切换".into());
        }
        if let Some(call) = &rate {
            return call.guard_session();
        }
        if gate
            .as_ref()
            .is_some_and(|v| v.get("studioShortcut").is_some())
            && (app == 0 || catalog::input_account() != app || catalog::active() != 0)
        {
            return Err("Steam 账号已切换或有游戏正在运行".into());
        }
        if gate.as_ref().is_some_and(|g| g["gordonDesktop"] == true &&
            (app != 413080 || catalog::input_account() == 0 ||
             g["desktopAccount"].as_u64() != Some(u64::from(catalog::input_account())))) {
            return Err("Steam 账号已切换".into());
        }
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
    if !dir.join(".cef-enable-remote-debugging").is_file()
        || (rate.is_none() && !valid_input_app(app, file, label, gate.as_ref(), target))
    {
        return Err("请在「组件管理」中启用 Steam 布局同步，并重启 Steam".into());
    }
    let choice = if let Some(g) = gate.as_ref().filter(|_| file.is_none()) {
        g.clone()
    } else if let Some(mode) = label {
        json!({"rename":mode})
    } else if let Some(Layout { path, text, .. }) = revision {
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
        let vdf_type = crate::vdf::read(text)
            .ok()
            .map(|r| r.text("controller_type").trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());
        if let (Some(vt), Some(mode)) = (vdf_type.as_deref(), target)
            && let Some(tt) = target_controller_type(mode)
            && controller_type_mismatched(vt, tt)
        {
            return Ok(json!({
                "connected": true,
                "applied": false,
                "controllerTypeMismatch": true,
                "vdfType": vt,
                "targetType": tt,
            }));
        }
        let mut obj = json!({
            "stem": stem,
            "protectEditor": true,
            "controllerType": vdf_type,
            "requireGameInput": game_request,
            "physical": gate.as_ref().and_then(|v| v.get("physical")),
            "local": format!("autosave://{}", path.display().to_string().replace('\\', "/")),
            "cloud": format!("usercloud://{name}/{stem}"),
            "modes": source_modes(text)?,
            "presetNames": preset_names(text)?,
        });
        if is_mirror {
            obj["physicalMirror"] = json!(true);
            obj["sharedXbox"] = json!(gate.as_ref().is_some_and(|g|g["sharedXbox"] == true));
            obj["relayModel"] = gate.as_ref().map_or(Value::Null, |v| v["relayModel"].clone());
            obj["mirrorGuard"] = gate
                .as_ref()
                .map_or(Value::Null, |v| v["mirrorGuard"].clone());
        } else {
            // Never drop the prior selection when constructing the second
            // Runtime.evaluate call. JS rejects a missing or malformed guard.
            obj["primaryGuard"] = gate
                .as_ref()
                .map_or(Value::Null, |v| v["primaryGuard"].clone());
        }
        obj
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
        let started = Instant::now();
        let within_budget = || -> Res<()> {
            if rate.is_some() && started.elapsed() >= Duration::from_secs(4) {
                return Err("Steam 未响应".into());
            }
            if choice.get("studioShortcut").is_some() && started.elapsed() >= Duration::from_secs(8)
            {
                return Err("Steam 快捷方式请求超时".into());
            }
            Ok(())
        };
        let r = request(&conn, "/json/list", false)?;
        let mut data = vec![];
        loop {
            let mut n = 0;
            within_budget()?;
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
        let expr = if let Some(call) = &rate {
            call.expression()
        } else if let Some(registration) = choice.get("studioShortcut") {
            let code = include_str!("../shortcut/registration/online.js");
            format!("({code})({registration})")
        } else {
            let code = include_str!("../steam_input.js");
            let xbox = super::relay_xbox::hint(id);
            let selected = if choice.get("deviceCheck").is_some() {
                choice["deviceCheck"].clone()
            } else if label.is_some() || choice.get("gate").is_some() || choice["snapshotXbox"] == true {
                Value::Null
            } else {
                crate::physical::target()
            };
            format!("({code})({app},{choice},{},{xbox},{selected})", json!(target))
        };
        let payload=json!({"id":1,"method":"Runtime.evaluate","params":{"expression":expr,"returnByValue":true,"awaitPromise":true}}).to_string();
        // Connecting to Steam may have taken seconds. Revalidate before
        // dispatch, never retarget the queued operation to a newer game.
        guard_game()?;
        if stale() {
            return Ok(obsolete());
        }
        within_budget()?;
        if WinHttpWebSocketSend(ws.0, 2, payload.as_ptr(), payload.len() as u32) != 0 {
            return Err("Steam 布局请求失败".into());
        }
        data.clear();
        for _ in 0..48 {
            within_budget()?;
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
            if !answer["error"].is_null() || !answer["result"]["exceptionDetails"].is_null() {
                return Err("Steam 内部接口调用异常，未确认布局同步，请检查客户端版本".into());
            }
            let v = &answer["result"]["result"]["value"];
            if let Some(call) = &rate {
                call.guard_session()?;
                return Ok(v.clone());
            }
            if let Some(api) = v["incompatible"].as_str() {
                return Err(format!(
                    "Steam 接口不可用（{api}），请检查客户端版本和调试设置"
                ));
            }
            let mut result = v.clone();
            let Some(fields) = result.as_object_mut() else {
                return Err("暂时无法同步 Steam 布局，请稍后重试".into());
            };
            // Only our fresh, device-specific log check may confirm activation.
            // A selection response (including a cache hit) cannot attest to it.
            fields.remove("activated");
            if choice["snapshotXbox"] == true {
                fields.insert("context".into(), json!(id));
            } else if choice.get("studioShortcut").is_none() {
                super::relay_xbox::recover(id);
            }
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
            if revision.is_some() {
                guard_game()?;
                if stale() {
                    return Ok(obsolete());
                }
                result["fileRevisionMatched"] = json!(true);
            }
            return Ok(result);
        }
        Err("Steam 布局查询超时".into())
    }
}

#[test]
fn only_a_pure_xbox_snapshot_may_omit_the_input_app() {
    let snapshot = json!({"snapshotXbox": true});
    let read = Some(&snapshot);
    assert!(valid_input_app(0, None, None, read, None));
    assert!(valid_input_app(42, None, None, None, Some(0)));
    assert!(!valid_input_app(0, None, None, None, None));
    let file = Some(Path::new("layout.vdf"));
    assert!(!valid_input_app(0, file, None, read, None));
    assert!(!valid_input_app(0, None, Some(0), read, None));
    assert!(!valid_input_app(0, None, None, read, Some(0)));
    for gate in [
        json!({}),
        json!({"snapshotXbox": false}),
        json!({"snapshotXbox": 1}),
        json!({"snapshotXbox": true, "gate": "set", "value": 2}),
        json!({"snapshotXbox": true, "openEditor": true}),
        json!({"snapshotXbox": true, "studioShortcut": {}}),
    ] {
        assert!(!valid_input_app(0, None, None, Some(&gate), None));
    }
}

#[test]
fn reject_same_path_same_time_changed_binding_before_contacting_steam() {
    use std::fs;
    let dir = std::env::temp_dir().join(format!(
        "sisr-versions-{}-{}",
        std::process::id(),
        crate::version()
    ));
    fs::create_dir(&dir).unwrap();
    let src = dir.join("layout.vdf");
    let peer = dir.join("_studio_physical.vdf");
    let a = r#"binding "key_press T""#;
    let b = r#"binding "key_press Z""#;
    fs::write(&src, a).unwrap();
    fs::write(&peer, a).unwrap();
    let permit = WritePermit::default();
    let item = Layout {
        path: &peer,
        text: a,
        source: Some((&src, a)),
        permit: &permit,
    };
    assert!(item.current());
    for path in [&src, &peer] {
        let time = modified(path).unwrap();
        fs::write(path, b).unwrap();
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(time)
            .unwrap();
        assert_eq!(modified(path), Some(time));
        assert!(!item.current());
        let reply = request_input(0, Some(item), None, None, None).unwrap();
        assert_eq!(reply["fileChanged"], true);
        assert_ne!(reply["verified"], true);
        assert_eq!(fs::read_to_string(path).unwrap(), b);
        fs::write(path, a).unwrap();
    }
    fs::remove_file(&src).unwrap();
    assert!(!item.current());
    fs::remove_dir_all(dir).unwrap();
}

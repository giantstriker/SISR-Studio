//! Short-lived diagnostic. The console owns the rollback watchdog, while
//! the Steam-launched process owns the USB reader and mapped output.
use super::{gih, layout::Layout, mapped, switcher, winusb};
use serde_json::{Value, json};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    },
    sync::{atomic::Ordering::SeqCst, mpsc},
    thread,
    time::{Duration, Instant},
};
type Res<T> = Result<T, String>;
const PIPE: &str = r"\\.\pipe\SISR.Studio.SteamMap.v1";
const MAX: usize = 4 * 1024 * 1024;
unsafe extern "system" {
    fn CreateNamedPipeW(
        p: *const u16,
        open: u32,
        mode: u32,
        count: u32,
        out: u32,
        input: u32,
        timeout: u32,
        sa: *const std::ffi::c_void,
    ) -> RawHandle;
    fn ConnectNamedPipe(h: RawHandle, ov: *mut std::ffi::c_void) -> i32;
    fn GetNamedPipeServerProcessId(h: RawHandle, id: *mut u32) -> i32;
    fn GetNamedPipeClientProcessId(h: RawHandle, id: *mut u32) -> i32;
}
fn err(e: std::io::Error) -> String {
    e.to_string()
}
fn peer(f: &File, client: bool) -> Res<OwnedHandle> {
    let mut pid = 0;
    let query = if client {
        GetNamedPipeClientProcessId
    } else {
        GetNamedPipeServerProcessId
    };
    if unsafe { query(f.as_raw_handle(), &mut pid) } == 0 {
        return Err("无法核验通信进程".into());
    }
    gih::process(pid, &std::env::current_exe().map_err(err)?)
}
fn server() -> Res<File> {
    // Duplex, first instance only, reject remote clients.
    let h = unsafe {
        CreateNamedPipeW(
            super::wide(PIPE).as_ptr(),
            3 | 0x80000,
            8,
            1,
            65536,
            4096,
            0,
            std::ptr::null(),
        )
    };
    if h as isize == -1 {
        return Err(err(std::io::Error::last_os_error()));
    }
    Ok(unsafe { File::from_raw_handle(h) })
}
fn send(f: &mut File, v: Value) -> Res<()> {
    let data = v.to_string();
    if data.len() > MAX {
        return Err("消息过大".into());
    }
    f.write_all(&(data.len() as u32).to_le_bytes())
        .map_err(err)?;
    f.write_all(data.as_bytes()).map_err(err)
}
fn recv(f: &mut File) -> Res<Value> {
    let mut buf = [0; 4];
    f.read_exact(&mut buf).map_err(err)?;
    let len = u32::from_le_bytes(buf) as usize;
    if len > MAX {
        return Err("消息超限".into());
    }
    let mut data = vec![0; len];
    f.read_exact(&mut data).map_err(err)?;
    serde_json::from_slice(&data).map_err(|e| e.to_string())
}
fn prepare(mut f: File, request: Value) -> Res<(File, OwnedHandle)> {
    if unsafe { ConnectNamedPipe(f.as_raw_handle(), std::ptr::null_mut()) } == 0 {
        let e = std::io::Error::last_os_error();
        if e.raw_os_error() != Some(535) {
            return Err(err(e));
        }
    }
    let child = peer(&f, true)?;
    send(&mut f, request)?;
    let reply = recv(&mut f)?;
    if reply["prepared"] != true || !gih::alive(&child) {
        return Err(format!("Steam 进程准备失败 {reply}"));
    }
    Ok((f, child))
}
fn exchange(mut f: File) -> Res<Value> {
    let ready = recv(&mut f)?;
    if ready["ready"] != true {
        return Err(ready.to_string());
    }
    switcher::STEAM_READY.store(true, SeqCst);
    let result = recv(&mut f)?;
    if result["ok"] != true {
        return Err(result.to_string());
    }
    Ok(result)
}
fn capture(ns: bool, pipe: File, id: u32, seconds: u64, before: Vec<(u32, u16)>) -> Res<Value> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(exchange(pipe));
    });
    let deadline = Instant::now() + Duration::from_secs(seconds + 30);
    let mut slot = None;
    let mut duplicate = false;
    let mut result = loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(v) => break v?,
            Err(mpsc::RecvTimeoutError::Timeout)
                if Instant::now() < deadline && switcher::taking() =>
            {
                if switcher::STEAM_READY.load(SeqCst) {
                    let current = mapped::states();
                    if current
                        .iter()
                        .filter(|x| !before.iter().any(|old| old.0 == x.0))
                        .count()
                        > 1
                    {
                        duplicate = true;
                    }
                    if slot.is_none() {
                        slot = current
                            .iter()
                            .map(|x| x.0)
                            .find(|i| !before.iter().any(|x| x.0 == *i));
                    }
                }
            }
            _ => return Err(format!("Steam 采集超时或已停止 {:?}", switcher::status())),
        }
    };
    if !mapped::wait_detach(&before) {
        return Err("系统未及时移除虚拟手柄".into());
    }
    if duplicate {
        return Err("发现重复 XInput 输出，测试不通过".into());
    }
    if ns {
        if slot.is_some() {
            return Err("NS 模式出现额外 Xbox 输出".into());
        }
    } else {
        result["xinput_slot"] = json!(slot.ok_or("未检测到新的 XInput 输出")?);
    }
    result["model"] = json!(if ns { "ns2pro" } else { "xbox360" });
    if result["steam_id"] != id {
        return Err("Steam 快捷方式不匹配".into());
    }
    Ok(result)
}
pub(crate) fn run(text: String, seconds: u64, ns: bool, cycle: bool, all: bool) -> Res<Value> {
    let mut layout = Layout::parse(&text)?;
    layout.model = if all {
        1
    } else if ns {
        2
    } else {
        0
    };
    if all && seconds < 60 {
        return Err("三模式测试至少 60 秒".into());
    }
    if cycle && seconds < 30 {
        return Err("切换测试至少 30 秒".into());
    }
    mapped::require_idle()?;
    let id = crate::shortcut::id().ok_or("没有 Steam 快捷方式")?;
    let request = json!({"all":all,"cycle":cycle,"ns":ns,"layout":text,"seconds":seconds,"id":id});
    if request.to_string().len() > MAX {
        return Err("布局过大".into());
    }
    if winusb::attached() || super::gih::active() {
        return Err("请先恢复原生 HID".into());
    }
    crate::engine::verified("GIH.Mapped.exe")?;
    crate::engine::verified("GIH.Switch.exe")?;
    let pipe = server()?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(prepare(pipe, request));
    });
    if crate::shortcut::launch_registered()? != id {
        return Err("Steam 快捷方式已变化".into());
    }
    let (pipe, child) = rx
        .recv_timeout(Duration::from_secs(60))
        .map_err(|_| "Steam 启动超时，未切换驱动")??;
    let before = mapped::states();
    if !gih::alive(&child) {
        return Err("采集进程已退出，未切换驱动".into());
    }
    switcher::begin(layout)?;
    switcher::released();
    let now = Instant::now();
    while switcher::taking() && !winusb::attached() && now.elapsed().as_secs() < 80 {
        thread::sleep(Duration::from_millis(50))
    }
    if !switcher::taking() || !winusb::attached() {
        return Err(switcher::status().unwrap_or_else(|| "WinUSB 接管失败，请检查设备状态".into()));
    }
    let outcome = capture(ns, pipe, id, seconds, before).map(|mut v| {
        if all {
            v["model"] = json!("dualshock4");
        }
        v
    });
    if switcher::taking() {
        switcher::restore()?;
    }
    while switcher::restoring() || switcher::taking() {
        thread::sleep(Duration::from_millis(100))
    }
    if winusb::attached() {
        return Err("未恢复 HID，请运行 GIH.Switch.exe".into());
    }
    switcher::restore_result()?;
    mapped::require_idle()?;
    let mut result = outcome.map_err(|e| format!("{e} · 已恢复原生 HID"))?;
    result["restored"] = json!(true);
    Ok(result)
}
fn serve(f: &mut File, parent: &OwnedHandle) -> Res<Value> {
    let req = recv(f)?;
    let id = std::env::var("SteamAppId")
        .ok()
        .and_then(|s| s.parse::<u32>().ok())
        .ok_or("无 SteamAppId")?;
    if id == 0 || req["id"] != id {
        return Err("SteamAppId 不匹配".into());
    }
    let seconds = req["seconds"]
        .as_u64()
        .filter(|n| (1..=3600).contains(n))
        .ok_or("时长无效")?;
    let mut layout = Layout::parse(req["layout"].as_str().ok_or("没有布局")?)?;
    layout.model = if req["ns"].as_bool().ok_or("缺少输出型号")? {
        2
    } else {
        0
    };
    let all = req["all"] == true;
    if all {
        layout.model = 1;
    }
    let cycle = req["cycle"] == true || all;
    let targets: &[i32] = if all { &[0, 2, 1] } else { &[1, 0] };
    let finish = targets.len() * 2;
    let mut phase = 0;
    if winusb::attached() {
        return Err("设备已被接管".into());
    }
    crate::engine::verified("GIH.Mapped.exe")?;
    send(f, json!({"prepared":true}))?;
    let wait = Instant::now();
    while !winusb::attached() {
        if !gih::alive(parent) || wait.elapsed().as_secs() >= 85 {
            return Err("等待 WinUSB 失败".into());
        }
        thread::sleep(Duration::from_millis(10));
    }
    switcher::adopt(layout);
    let mut reader = winusb::Direct::default();
    let begin = Instant::now();
    let mut start = None;
    while gih::alive(parent) && winusb::attached() && begin.elapsed().as_secs() < seconds + 18 {
        reader.scan_session(super::checked_pads().map(|pads| !pads.is_empty()))?;
        if reader.state().is_some() && mapped::started() && mapped::reports() > 0 {
            if start.is_none() {
                if !winusb::output_ready() {
                    thread::sleep(Duration::from_millis(40));
                    continue;
                }
                send(f, json!({"ready":true}))?;
                start = Some(Instant::now());
            }
            if cycle {
                let elapsed = start.unwrap().elapsed().as_secs();
                if let Some(&target) = targets.get(phase / 2) {
                    if phase % 2 == 0 {
                        if elapsed >= seconds * (phase as u64 / 2 + 1) / (targets.len() as u64 + 1)
                            && mapped::request(target)
                        {
                            phase += 1;
                        }
                    } else if mapped::model() == target && winusb::output_ready() {
                        phase += 1;
                    }
                }
            }
            if start.is_some_and(|t| t.elapsed().as_secs() >= seconds) {
                if cycle && phase != finish {
                    return Err(format!("切换未完成 {phase}"));
                }
                let reports = mapped::reports();
                drop(reader);
                let close = Instant::now();
                while switcher::reader_lock().is_err() {
                    if close.elapsed().as_secs() >= 12 {
                        return Err("读取未停止".into());
                    }
                    thread::sleep(Duration::from_millis(30));
                }
                mapped::release_result()?;
                return Ok(
                    json!({"ok":true,"mapping":"local","steam_id":id,"reader_pid":std::process::id(),"reports":reports,"cycle_complete":phase==finish}),
                );
            }
        } else if start.is_some() && !(cycle && phase % 2 == 1) {
            break;
        }
        thread::sleep(Duration::from_millis(40))
    }
    Err(format!("Steam 采集失败 {:?}", winusb::status()))
}
pub(crate) fn join() -> bool {
    // No impersonation by a pipe server.
    let Ok(mut f) = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(0x100000)
        .open(PIPE)
    else {
        return false;
    };
    let Ok(parent) = peer(&f, false) else {
        return false;
    };
    let v = serve(&mut f, &parent).unwrap_or_else(|e| json!({"ok":false,"error":e}));
    let _ = send(&mut f, v);
    true
}

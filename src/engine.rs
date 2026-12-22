use crate::ui::Studio;
use libloading::Library;
use std::{
    ffi::{CStr, CString, c_char, c_void},
    fs,
    path::PathBuf,
    sync::OnceLock,
    thread::{self, JoinHandle},
};
const SDL: &str = "8B2FA39BB73EB72431AFE9DD3599D1E36CCB95973CDB9DBBA8450464CC6DA9D1";
const CORE: &str = "E814EA20D87623D069B70E1572518F85654756025C058A70AEBC4F7CACAE7827";
const MODES: [&str; 5] = ["xbox360", "dualshock4", "ns2pro","dualsense","dualsenseedge"];
#[link(name = "crypt32")]
unsafe extern "system" {
    fn CryptHashCertificate2(
        algorithm: *const u16,
        flags: u32,
        reserved: *mut c_void,
        data: *const u8,
        size: u32,
        hash: *mut u8,
        length: *mut u32,
    ) -> i32;
}
pub fn verified(file: &str) -> Result<PathBuf, String> {
    let expected = match file {
        "Engine/vcruntime140.dll" => {
            "79FFF492268D30DD8A9B0D36AD40F9FB1128FE9C94F3B1FB5059F31A38584055"
        }
        "Engine/vcruntime140_1.dll" => {
            "6355AE86DA8AA1AE02ABD22DEC90EF1CF84157EB208312380674DFE056912A47"
        }
        "Engine/sisrcore.dll" => CORE,
        "Engine/SDL3.dll" | "Engine/StudioPads.dll" => SDL,
        "Drivers/USBip-0.9.8.1-x64.exe" => {
            "38CAD6D4432B52D5BB9409D9AD03B72FDFFC4ADA4CD3A48FBECA1A2752A8518A"
        }
        _ => return Err("未知组件".into()),
    };
    let path = crate::root().join(file);
    let bytes = fs::read(&path).map_err(|e| format!("{file} {e}"))?;
    let mut digest = [0u8; 32];
    let mut len = 32;
    let alg: Vec<u16> = "SHA256\0".encode_utf16().collect();
    let n = u32::try_from(bytes.len()).map_err(|_| "文件过大")?;
    // All slices remain alive for this synchronous CryptoAPI call.
    if unsafe {
        CryptHashCertificate2(
            alg.as_ptr(),
            0,
            std::ptr::null_mut(),
            bytes.as_ptr(),
            n,
            digest.as_mut_ptr(),
            &mut len,
        )
    } == 0
        || len != 32
        || digest
            .iter()
            .map(|x| format!("{x:02X}"))
            .collect::<String>()
            != expected
    {
        return Err(format!("{file} 完整性检查失败"));
    }
    Ok(path)
}
pub fn library(file: &str) -> Result<&'static Library, String> {
    let path = verified(file)?;
    static CRT: OnceLock<Result<(), String>> = OnceLock::new();
    CRT.get_or_init(|| {
        for name in ["Engine/vcruntime140.dll", "Engine/vcruntime140_1.dll"] {
            let dll = unsafe { Library::new(verified(name)?) }.map_err(|e| e.to_string())?;
            std::mem::forget(dll);
        }
        Ok(())
    })
    .as_ref()
    .map_err(Clone::clone)?;
    // Keep native runtimes alive for process lifetime, including Go background threads.
    unsafe { Library::new(path) }
        .map(|l| &*Box::leak(Box::new(l)))
        .map_err(|e| e.to_string())
}
// Called synchronously on the relay's SDL thread. Never unwind into the Go runtime.
pub(crate) unsafe extern "C" fn verify_controller(path: *const c_char) -> i32 {
    if path.is_null() {
        return 0;
    }
    std::panic::catch_unwind(|| {
        // The relay owns this NUL-terminated string for the duration of this call.
        unsafe { CStr::from_ptr(path) }
            .to_str()
            .is_ok_and(crate::hid::verified_source)
    })
    .unwrap_or(false) as i32
}
#[test]
fn source_callback_rejects_invalid_paths() {
    unsafe {
        assert_eq!(verify_controller(std::ptr::null()), 0);
        assert_eq!(verify_controller(c"keyboard".as_ptr()), 0);
        assert_eq!(verify_controller(c"\xff".as_ptr()), 0);
    }
}
type Invoke = unsafe extern "C" fn(*const c_char) -> i32;
struct Api {
    run: unsafe extern "C" fn(*const c_char, Invoke) -> i32,
    stop: unsafe extern "C" fn(),
    active: unsafe extern "C" fn() -> i32,
    stage: unsafe extern "C" fn() -> i32,
    switch: Invoke,
    effects: unsafe extern "C" fn(*mut u8,i32)->i32,
    rumble: unsafe extern "C" fn()->u64,
    snapshot: unsafe extern "C" fn(*mut u8, i32) -> i32,
}
pub fn effects()->[u8;32]{
    let mut bytes=[0;32];
    if let Ok(api)=load() && unsafe{(api.effects)(bytes.as_mut_ptr(),32)}==1 {bytes} else {[0;32]}
}
pub fn rumble() -> u64 { load().map(|a|unsafe{(a.rumble)()}).unwrap_or(0) }
fn load() -> Result<&'static Api, String> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    API.get_or_init(|| {
        library("Engine/SDL3.dll")?;
        let lib = library("Engine/sisrcore.dll")?;
        // Signatures match the shared-library exports in the Studio overlay.
        unsafe {
            Ok(Api {
                run: *lib
                    .get(b"SisrRunWithSourceCheck")
                    .map_err(|e| e.to_string())?,
                stop: *lib.get(b"SisrStop").map_err(|e| e.to_string())?,
                stage: *lib.get(b"SisrOutputStage").map_err(|e| e.to_string())?,
                active: *lib.get(b"SisrOutputActive").map_err(|e| e.to_string())?,
                switch: *lib.get(b"SisrSwitchOutput").map_err(|e| e.to_string())?,
                effects: *lib.get(b"StudioEffects").map_err(|e|e.to_string())?,
                rumble: *lib.get(b"StudioRumble").map_err(|e|e.to_string())?,
                snapshot: *lib.get(b"SisrSnapshot").map_err(|e| e.to_string())?,
            })
        }
    })
    .as_ref()
    .map_err(Clone::clone)
}
pub fn probe() -> Result<(), String> {
    verified("Drivers/USBip-0.9.8.1-x64.exe")?;
    verified("Engine/StudioPads.dll")?;
    let mut b = [0; 8192];
    let api = load()?;
    if unsafe {
        (api.active)() != 0
            || (api.switch)(c"keyboard".as_ptr()) != -1
            || (api.switch)(c"mouse".as_ptr()) != -1
    } {
        return Err("手柄输出限制检查失败".into());
    }
    if unsafe { (api.snapshot)(b.as_mut_ptr(), 8192) } > 8192 {
        return Err("状态数据异常".into());
    }
    Ok(())
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateEventW(
        attributes: *mut c_void,
        manual: i32,
        state: i32,
        name: *const u16,
    ) -> *mut c_void;
    fn CloseHandle(handle: *mut c_void) -> i32;
    fn GetLastError() -> u32;
}
pub(crate) struct Token(*mut c_void);
impl Token {
    fn take() -> Result<Self, String> {
        // Shared with earlier releases to prevent duplicate virtual outputs during upgrades.
        let key = "Local\\SteamInputStudio.Rust.Output\0";
        let name: Vec<u16> = key.encode_utf16().collect();
        #[cfg(test)]
        let name: Vec<u16> = name
            .into_iter()
            .take_while(|&c| c != 0)
            .chain(format!(".test.{}\0", std::process::id()).encode_utf16())
            .collect();
        // Atomic named event prevents two Rust instances opening the same virtual output.
        unsafe {
            let h = CreateEventW(std::ptr::null_mut(), 1, 0, name.as_ptr());
            if h.is_null() {
                return Err("暂时无法使用手柄输出".into());
            }
            let token = Self(h);
            if GetLastError() == 183 {
                return Err("另一个应用窗口正在使用手柄输出，请先停止该窗口的输出".into());
            }
            Ok(token)
        }
    }
}
impl Drop for Token {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
#[test]
fn exclusive() {
    let guard = Token::take().unwrap();
    assert!(Token::take().is_err());
    drop(guard);
    assert!(Token::take().is_ok());
}
#[derive(Default)]
pub struct Engine {
    run: Option<JoinHandle<i32>>,
    switch: Option<(i32,i32, JoinHandle<i32>)>,
    stopping: bool,
    token: Option<Token>,
}
pub fn steam_session() -> bool {
    ["SteamAppId", "SteamGameId"].iter().any(|k| {
        std::env::var(k)
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .is_some_and(|v| v > 0)
    })
}
impl Engine {
    pub fn toggle(&mut self, w: &Studio) -> Result<(), String> {
        if self.run.is_some() {
            if self.stopping {
                return Ok(());
            }
            self.stopping = true;
            w.set_stopping(true);
            w.set_output_stage(0);
            unsafe { (load()?.stop)() };
            w.set_status("正在停止输出".into());
            return Ok(());
        }
        if w.get_game_mode() {
            return Err("游戏模式使用 Steam 原生映射。如需虚拟手柄输出，请切换至全局模式。".into());
        }
        if !["SteamAppId", "SteamGameId"]
            .iter()
            .any(|k| std::env::var(k).is_ok_and(|v| !v.is_empty()))
        {
            return Err("请先通过 Steam 启动本应用，再开启手柄输出。".into());
        }
        let token = Token::take()?;
        if std::net::TcpStream::connect_timeout(
            &"127.0.0.1:1900".parse().unwrap(),
            std::time::Duration::from_millis(150),
        )
        .is_ok()
        {
            return Err("手柄输出端口已被占用，请关闭其他正在提供手柄输出的程序后重试。".into());
        }
        let api = load()?;
        let device=crate::ps::wanted(w.get_mode());
        crate::ps::commit(device);
        let mode = MODES[device as usize];
        let args = serde_json::json!([
            format!("--default-controller-type={mode}"),
            format!("--gyro-passthrough={}", w.get_passthrough()),
            "--touchpad-passthrough=true",
            "--back-button-passthrough=true",
            "--allow-steam-desktop-layout=false",
            "--immediate-sensor-updates=true",
            "--keyboard-mouse-emulation=false",
            "--no-steam=false",
            "--api.listen-address=127.0.0.1:1900",
            "--update-notify=none",
            format!("--log.file={}", crate::root().join("engine.log").display())
        ]);
        let json = CString::new(args.to_string()).map_err(|e| e.to_string())?;
        self.token = Some(token);
        self.run = Some(thread::spawn(move || unsafe {
            (api.run)(json.as_ptr(), verify_controller)
        }));
        w.set_running(true);
        w.set_status("正在等待 Steam 手柄映射".into());
        Ok(())
    }
    pub fn changing(&self) -> bool { self.switch.is_some() }
    pub fn mode(&mut self, w: &Studio, i: i32) -> Result<(), String> {
        let device=crate::ps::target(i,w.get_game_mode());
        let mode = MODES.get(device as usize).ok_or("未知手柄")?;
        if self.switch.is_some() || self.stopping {
            return Err("请等待上次操作完成".into());
        }
        if self.run.is_none() {
            crate::ps::commit(device);
            w.set_mode(i);
            return Ok(());
        }
        let api = load()?;
        let arg = CString::new(*mode).unwrap();
        self.switch = Some((
            i,device,
            thread::spawn(move || unsafe { (api.switch)(arg.as_ptr()) }),
        ));
        w.set_status("正在切换输出".into());
        Ok(())
    }
    pub fn tick(&mut self, w: &Studio) {
        if self.run.is_some() {
            let stage = if self.stopping {
                0
            } else {
                load().map_or(0, |api| unsafe { (api.stage)() })
            };
            if stage != w.get_output_stage() {
                w.set_output_stage(stage);
            }
            let active = stage == 4;
            if active != w.get_output_active() {
                w.set_output_active(active);
                if active {
                    w.set_status("已连接实体手柄，正在转发 Steam 映射".into());
                } else if !self.stopping && self.switch.is_none() {
                    w.set_status("已暂停输出，正在等待 Steam 手柄映射".into());
                }
            }
        }
        if self.stopping {
            if let Ok(api) = load() {
                unsafe { (api.stop)() }
            }
        }
        if self.switch.as_ref().is_some_and(|(_, _, t)| t.is_finished()) {
            let (i,device,t) = self.switch.take().unwrap();
            let result = t.join().unwrap_or(-99);
            if matches!(result,-4|0|1){crate::ps::commit(device);}
            if result == 0 || result == -4 {
                w.set_mode(i);
                w.set_status("已选择手柄类型，正在等待 Steam 手柄映射".into())
            } else if result == 1 {
                w.set_mode(i);
                w.set_status("虚拟手柄切换成功".into())
            } else {
                w.set_status(
                    format!("未能切换虚拟手柄，请检查设备连接后重试（错误代码 {result}）").into(),
                )
            }
        }
        if self.run.as_ref().is_some_and(|t| t.is_finished()) {
            let code = self.run.take().unwrap().join().unwrap_or(-99);
            self.token = None;
            self.stopping = false;
            w.set_stopping(false);
            w.set_output_stage(0);
            w.set_running(false);
            w.set_output_active(false);
            if code != 0 {
                crate::notify(
                    w,
                    -1,
                    format!("手柄输出启动失败（{code}），请查看程序目录中的 engine.log"),
                );
            } else {
                w.set_status("手柄输出已停止".into())
            }
        }
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        if let Some(run) = self.run.take() {
            if let Ok(api) = load() {
                for _ in 0..100 {
                    if run.is_finished() {
                        break;
                    }
                    unsafe { (api.stop)() };
                    thread::sleep(std::time::Duration::from_millis(40));
                }
            }
        }
    }
}
pub fn summary() -> String {
    let Ok(api) = load() else {
        return "unavailable".into();
    };
    let mut buf = vec![0u8; 65536];
    let n = unsafe { (api.snapshot)(buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 0 || n as usize > buf.len() {
        return "offline".into();
    }
    let Ok(data) = serde_json::from_slice::<serde_json::Value>(&buf[..n as usize]) else {
        return "invalid".into();
    };
    let Some(devs) = data["Devices"].as_array() else {
        return "no devices".into();
    };
    let count = |key: &str| devs.iter().filter(|d| !d[key].is_null()).count();
    let types = devs
        .iter()
        .filter_map(|d| d["viiper_device"]["type"].as_str())
        .collect::<Vec<_>>();
    format!(
        "physical={} steam={} virtual={} type={}",
        count("real_device"),
        count("steam_virtual_device"),
        count("viiper_device"),
        types.join(",")
    )
}

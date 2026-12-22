use crate::ui::Studio;
use libloading::Library;
use std::{
    ffi::{CString, c_char, c_void},
    fs,
    path::PathBuf,
    sync::OnceLock,
    thread::{self, JoinHandle},
};
const SDL: &str = "8B2FA39BB73EB72431AFE9DD3599D1E36CCB95973CDB9DBBA8450464CC6DA9D1";
const CORE: &str = "8A6FFE20E4BFBE7EB7DAAF6D94B57C927CE17BEC97741744DC321F66276B6872";
const MODES: [&str; 3] = ["xbox360", "dualshock4", "ns2pro"];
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
        "Engine/sisrcore.dll" => CORE,
        "Engine/SDL3.dll" | "Engine/StudioPads.dll" => SDL,
        "Drivers/HidHide_1.5.230_x64.exe" => {
            "F4BBBCB82E6258641B887C74BC81C4C5F66E4AA811808DFC304347687B7605F6"
        }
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
    // Keep native runtimes alive for process lifetime, including Go background threads.
    unsafe { Library::new(path) }
        .map(|l| &*Box::leak(Box::new(l)))
        .map_err(|e| e.to_string())
}
type Invoke = unsafe extern "C" fn(*const c_char) -> i32;
struct Api {
    run: Invoke,
    stop: unsafe extern "C" fn(),
    switch: Invoke,
    snapshot: unsafe extern "C" fn(*mut u8, i32) -> i32,
}
fn load() -> Result<&'static Api, String> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    API.get_or_init(|| {
        library("Engine/SDL3.dll")?;
        let lib = library("Engine/sisrcore.dll")?;
        // Signatures match the c-shared exports in upstream/SISR.
        unsafe {
            Ok(Api {
                run: *lib.get(b"SisrRun").map_err(|e| e.to_string())?,
                stop: *lib.get(b"SisrStop").map_err(|e| e.to_string())?,
                switch: *lib.get(b"SisrSwitchOutput").map_err(|e| e.to_string())?,
                snapshot: *lib.get(b"SisrSnapshot").map_err(|e| e.to_string())?,
            })
        }
    })
    .as_ref()
    .map_err(Clone::clone)
}
pub fn probe() -> Result<(), String> {
    verified("Drivers/HidHide_1.5.230_x64.exe")?;
    verified("Drivers/USBip-0.9.8.1-x64.exe")?;
    verified("Engine/StudioPads.dll")?;
    let mut b = [0; 8192];
    let api = load()?;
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
struct Token(*mut c_void);
impl Token {
    fn take() -> Result<Self, String> {
        let name: Vec<u16> = "Local\\SteamInputStudio.Rust.Output\0"
            .encode_utf16()
            .collect();
        // Atomic named event prevents two Rust instances opening the same virtual output.
        unsafe {
            let h = CreateEventW(std::ptr::null_mut(), 1, 0, name.as_ptr());
            if h.is_null() {
                return Err("无法锁定输出设备".into());
            }
            let token = Self(h);
            if GetLastError() == 183 {
                return Err("另一个 Studio 正在使用输出".into());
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
    switch: Option<(i32, JoinHandle<i32>)>,
    stopping: bool,
    token: Option<Token>,
}
impl Engine {
    pub fn toggle(&mut self, w: &Studio) -> Result<(), String> {
        if self.run.is_some() {
            self.stopping = true;
            unsafe { (load()?.stop)() };
            w.set_status("正在停止输出".into());
            return Ok(());
        }
        if w.get_game_mode() {
            return Err("游戏模式不启动虚拟输出".into());
        }
        if !["SteamAppId", "SteamGameId"]
            .iter()
            .any(|k| std::env::var(k).is_ok_and(|v| !v.is_empty()))
        {
            return Err("请从 Steam 启动 Rust 版后开启输出".into());
        }
        let token = Token::take()?;
        if std::net::TcpStream::connect_timeout(
            &"127.0.0.1:1900".parse().unwrap(),
            std::time::Duration::from_millis(150),
        )
        .is_ok()
        {
            return Err("输出端口已占用，请检查旧版".into());
        }
        let api = load()?;
        let mode = MODES[w.get_mode() as usize];
        let args = serde_json::json!([
            format!("--default-controller-type={mode}"),
            format!("--gyro-passthrough={}", w.get_passthrough()),
            "--touchpad-passthrough=true",
            "--back-button-passthrough=false",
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
        self.run = Some(thread::spawn(move || unsafe { (api.run)(json.as_ptr()) }));
        w.set_running(true);
        w.set_status("引擎已启动，等待设备".into());
        Ok(())
    }
    pub fn mode(&mut self, w: &Studio, i: i32) -> Result<(), String> {
        let mode = MODES.get(i as usize).ok_or("未知手柄")?;
        if self.switch.is_some() || self.stopping {
            return Err("请等待上次操作完成".into());
        }
        if self.run.is_none() {
            w.set_mode(i);
            return Ok(());
        }
        let api = load()?;
        let arg = CString::new(*mode).unwrap();
        self.switch = Some((
            i,
            thread::spawn(move || unsafe { (api.switch)(arg.as_ptr()) }),
        ));
        w.set_status("正在切换输出".into());
        Ok(())
    }
    pub fn tick(&mut self, w: &Studio) {
        if self.stopping {
            if let Ok(api) = load() {
                unsafe { (api.stop)() }
            }
        }
        if self.switch.as_ref().is_some_and(|(_, t)| t.is_finished()) {
            let (i, t) = self.switch.take().unwrap();
            let result = t.join().unwrap_or(-99);
            if result == 1 {
                w.set_mode(i);
                w.set_status("虚拟手柄切换成功".into())
            } else {
                w.set_status(format!("设备未就绪或切换失败（{result}）").into())
            }
        }
        if self.run.as_ref().is_some_and(|t| t.is_finished()) {
            let code = self.run.take().unwrap().join().unwrap_or(-99);
            self.token = None;
            self.stopping = false;
            w.set_running(false);
            w.set_status(format!("输出已停止（{code}）").into())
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

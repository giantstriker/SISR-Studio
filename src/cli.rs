use crate::{
    engine,
    hid::{self, layout::Layout, mapped, session, switcher, winusb},
    shortcut,
};
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    fs,
    io::Write,
    os::windows::process::CommandExt,
    process::Command,
    thread,
    time::{Duration, Instant},
};
const HELP: &str =
    "sisr help | status | watch --seconds 1..3600 | check | layout <file.vdf> | probe | steam
sisr hidhide-status
sisr hidhide-isolate --seconds 1..3600 --confirm
sisr hidhide-recover --confirm
sisr loopback    (sends simulated Xbox input)
sisr steam-map-all --layout <file.vdf> --seconds 60..3600 --confirm (PS -> Xbox -> NS -> PS)\nsisr steam-map-cycle --layout <file.vdf> --seconds 30..3600 --confirm (Xbox -> PS -> Xbox)\nsisr steam-map-ns --layout <file.vdf> --seconds 1..3600 --confirm (Switch 2 Pro)\nsisr steam-map --layout <file.vdf> --seconds 1..3600 --confirm    (Steam-hosted local mapping)\nsisr map --layout <file.vdf> --seconds 1..3600 --confirm    (WinUSB + local mapping + restore)
sisr restore --confirm    (restore HidUsb)";
fn seconds(s: &str) -> Option<u64> {
    s.parse().ok().filter(|x| (1..=3600).contains(x))
}
fn hidhide_status() -> Value {
    let mut access = session::Access::default();
    let st = session::Status::capture(&mut access);
    let devices: Vec<Value> = st
        .devices
        .iter()
        .map(|d| {
            json!({
                "id": d.id,
                "name": d.name,
                "detail": d.detail,
                "restricted": d.restricted,
                "paused": d.paused,
            })
        })
        .collect();
    json!({
        "compat": st.compat,
        "pending": st.pending,
        "ready": st.current.is_ok() && st.apps.is_ok() && !st.devices.is_empty(),
        "error": st.current.err(),
        "apps": st.apps.as_ref().ok(),
        "apps_error": st.apps.as_ref().err(),
        "devices": devices,
    })
}
fn status() -> Value {
    let counts = mapped::virtual_counts();
    json!({"ok":true,"winusb_attached":winusb::attached(),"usbip_xbox_interfaces":counts.map(|c|c[0]),"usbip_ps_interfaces":counts.map(|c|c[1]),"usbip_switch_interfaces":counts.map(|c|c[2]),"xinput":mapped::states(),"steam_id":shortcut::id(),"hid":hid::report(),"hidhide":hidhide_status()})
}
fn load(path: &str) -> Result<Layout, String> {
    Layout::parse(&fs::read_to_string(path).map_err(|e| e.to_string())?)
}
fn exec(a: &[&str]) -> Result<Option<Value>, String> {
    let value = match a {
        [] | ["help"] | ["--help"] => {
            println!("{HELP}");
            return Ok(None);
        }
        // Developer-only, read-only. Do not expose an unverified controller in Studio.
        ["triton-inspect", path] => {
            let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
            let layout = crate::steam::triton::inspect(&text)?;
            json!({"ok":true, "hardware_verified":false, "layout":layout})
        }
        ["status"] => status(),
        ["hidhide-status"] => json!({"ok":true,"hidhide":hidhide_status()}),
        ["hidhide-recover", "--confirm"] => {
            let mut access = session::Access::default();
            access.recover()?;
            json!({"ok":true,"recovered":true})
        }
        ["hidhide-isolate", "--seconds", n, "--confirm"] if seconds(n).is_some() => {
            let secs = seconds(n).unwrap();
            let mut access = session::Access::default();
            let st = session::Status::capture(&mut access);
            st.current?;
            let apps = st.apps?;
            let target = st
                .devices
                .iter()
                .find(|d| d.id.to_ascii_uppercase().contains("VID_054C&PID_09CC"))
                .or_else(|| st.devices.first())
                .ok_or_else(|| "未检测到已核验的物理手柄".to_string())?
                .id
                .clone();
            access.enable(&target, &apps, st.compat)?;
            println!(
                "{}",
                json!({"ok":true,"event":"isolated","device":target,"compat":st.compat,"apps":apps})
            );
            let _ = std::io::stdout().flush();
            let started = Instant::now();
            let mut peer_lost = false;
            while started.elapsed() < Duration::from_secs(secs) {
                if !access.peers_valid() {
                    peer_lost = true;
                    break;
                }
                thread::sleep(Duration::from_millis(250));
            }
            let release_err = access.release_all().err();
            if let Some(e) = release_err {
                return Err(format!("解除 HidHide 隔离失败: {e}"));
            }
            json!({
                "ok": true,
                "event": "released",
                "device": target,
                "compat": st.compat,
                "peer_lost": peer_lost,
                "elapsed_ms": started.elapsed().as_millis() as u64,
                "restored": true
            })
        }
        ["watch", "--seconds", n] if seconds(n).is_some() => {
            for i in 0..seconds(n).unwrap() {
                if i > 0 {
                    thread::sleep(Duration::from_secs(1))
                }
                println!("{}", status())
            }
            return Ok(None);
        }
        ["check"] => {
            let out = Command::new(engine::verified("GIH.Switch.exe")?)
                .arg("--check")
                .creation_flags(0x08000000)
                .output()
                .map_err(|e| e.to_string())?;
            let msg = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            if !out.status.success() {
                return Err(format!("{} {msg}", out.status));
            }
            json!({"ok":true,"report":msg})
        }
        ["layout", p] => {
            load(p)?;
            json!({"ok":true,"layout":p})
        }
        ["probe"] => {
            let window = crate::ui::Studio::new().map_err(|e| e.to_string())?;
            engine::probe()?;
            let pads = crate::pads::Pads::new()?.sample(&window);
            json!({"ok":true,"pads":pads,"steam":crate::steam::probe(),"status":status()})
        }
        ["loopback"] => {
            mapped::loopback()?;
            json!({"ok":true,"test":"loopback"})
        }
        [
            cmd @ ("steam-map" | "steam-map-ns" | "steam-map-cycle" | "steam-map-all"),
            "--layout",
            p,
            "--seconds",
            n,
            "--confirm",
        ] if seconds(n).is_some() => hid::steam_map::run(
            fs::read_to_string(p).map_err(|e| e.to_string())?,
            seconds(n).unwrap(),
            *cmd == "steam-map-ns",
            *cmd == "steam-map-cycle",
            *cmd == "steam-map-all",
        )?,
        ["map", "--layout", p, "--seconds", n, "--confirm"] if seconds(n).is_some() => {
            let reports = mapped::run_for(load(p)?, seconds(n).unwrap())?;
            json!({"ok":true,"reports":reports,"restored":true,"mapping":"local"})
        }
        ["restore", "--confirm"] => {
            switcher::restore()?;
            while switcher::restoring() {
                thread::sleep(Duration::from_millis(100))
            }
            switcher::restore_result()?;
            json!({"ok":true,"restored":true,"usbip_xbox_interfaces":mapped::virtual_count()})
        }
        ["steam"] => {
            let id = shortcut::launch_registered()?;
            json!({"ok":true,"requested":id})
        }
        _ => return Err(HELP.into()),
    };
    Ok(Some(value))
}
pub fn run(args: &[OsString]) -> i32 {
    let Some(a) = args.iter().map(|s| s.to_str()).collect::<Option<Vec<_>>>() else {
        println!("{}", json!({"ok":false,"error":"invalid Unicode"}));
        return 2;
    };
    match exec(&a) {
        Ok(v) => {
            if let Some(v) = v {
                println!("{v}")
            }
            0
        }
        Err(e) => {
            println!("{}", json!({"ok":false,"error":e}));
            if e == HELP { 2 } else { 1 }
        }
    }
}
#[test]
fn guards() {
    for a in [
        &["map"][..],
        &["restore"],
        &["watch", "--seconds", "0"],
        &["map", "--layout", "a", "--seconds", "10"],
        &["map", "--layout", "a", "--seconds", "3601", "--confirm"],
    ] {
        assert_eq!(exec(a).unwrap_err(), HELP);
    }
}

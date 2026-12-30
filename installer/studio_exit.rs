//! Upgrade handshake. Only a verified Studio main window gets WM_CLOSE.
//! Recovery touches a machine-wide lease, so another installation must also
//! be idle. A missing legacy dispatcher requires separate, explicit consent.
mod legacy;
use super::*;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::{Duration, Instant};

use super::session::*;
pub(super) use super::session::{ensure_idle, ensure_helpers_idle};

pub(super) const CANCELLED: &str = "已取消安装";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Wait {
    Idle,
    Active,
    Cancelling,
}

impl Wait {
    pub(super) fn cancel(&mut self) -> bool {
        if *self != Self::Active {
            return false;
        }
        *self = Self::Cancelling;
        true
    }

    pub(super) fn finish<T>(&mut self, result: Result<T, String>) -> Result<T, String> {
        // Close the cancellation window and consume the last cancellation
        // atomically before driver recovery / file publication may begin.
        if std::mem::replace(self, Self::Idle) == Self::Cancelling {
            Err(CANCELLED.into())
        } else {
            result
        }
    }
}

pub(super) fn wait_helpers(report: &Reporter, target: &Path) -> Result<(), String> {
    let apps = helpers(target)?;
    if apps.is_empty() {
        return ensure_helpers_idle(target);
    }
    report.waiting(Step::Helpers, |cancelled| {
        let start = Instant::now();
        loop {
            if cancelled() {
                return Err(CANCELLED.into());
            }
            let mut pending = false;
            for app in &apps {
                pending |= !app.exited()?;
            }
            if !pending || start.elapsed() >= Duration::from_secs(15) {
                return ensure_helpers_idle(target);
            }
            std::thread::sleep(Duration::from_millis(125));
        }
    })
}

fn wait_for_exit(
    apps: &[Instance],
    budget: Duration,
    cancelled: impl Fn() -> bool,
) -> Result<Option<HWND>, String> {
    let mut evidence = legacy::Evidence::default();
    wait_for_close(
        apps,
        budget,
        || if cancelled() { Err(CANCELLED.into()) } else { Ok(()) },
        |snapshot| {
            evidence.observe(snapshot);
            evidence.candidate()
        },
    )
}

fn confirm_set(apps: &[Instance], current: &[Instance]) -> Result<(), String> {
    // A different PID after the prompt needs fresh consent. Disappeared
    // processes are harmless. Only the original, held handles receive WM_CLOSE.
    for next in current {
        if !apps.iter().any(|p| p.pid == next.pid) {
            return Err(format!(
                "检测到新启动的 Studio（PID {}），请先退出后重试。",
                next.pid
            ));
        }
    }
    Ok(())
}

fn consent_text(apps: &[Instance]) -> String {
    let ids = apps
        .iter()
        .map(|a| a.pid.to_string())
        .collect::<Vec<_>>()
        .join("、");
    format!(
        "请先保存布局。继续后将请求 Studio 正常退出，手柄输出会暂时断开。\r\n\r\n进程 ID  {ids}"
    )
}

pub(super) fn close(report: &Reporter, target: &Path) -> Result<bool, String> {
    let apps = instances(target)?;
    // Reject an unrelated active helper before asking any Studio to exit.
    let _ = helpers(target)?;
    if apps.is_empty() {
        return Ok(false);
    }
    if !report.confirm(flow::Question::Close(consent_text(&apps))) {
        return Err(CANCELLED.into());
    }
    confirm_set(&apps, &instances(target)?)?;
    if let Some(window) = report.waiting(Step::Waiting, |cancelled| wait_for_exit(&apps, BUDGET, cancelled))? {
        legacy::offer(report, target, &apps[0], window)?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn PeekMessageW(msg: *mut MSG, window: HWND, min: u32, max: u32, remove: u32) -> i32;
    }

    #[test]
    fn scoped_by_real_install_folder_and_known_file_names() {
        let folder = Path::new(r"C:\Program Files\SISR Studio");
        assert!(same_folder(
            Path::new(r"c:\PROGRAM FILES\SISR Studio\SISR Studio.exe"),
            folder
        ));
        assert!(!same_folder(
            Path::new(r"C:\Program Files\SISR Studio 2\SISR Studio.exe"),
            folder
        ));
        for image in [
            APP,
            "sisr-studio.exe",
            "SISRSTUDIO.EXE",
            "SteamInputStudio.exe",
        ] {
            assert!(studio_name(OsStr::new(image)));
        }
        for image in [
            "SISR Studio.exe.bak",
            "SISR.Studio.QA.exe",
            "Steam Input Studio Rust.exe",
            "GIH.Switch.exe",
            "SISR-Studio-Setup-win-x64.exe",
            "SISR-Studio-0.3.1-beta-Setup-win-x64.exe",
        ] {
            assert!(!studio_name(OsStr::new(image)));
        }
    }

    #[test]
    fn versioned_main_is_eligible_but_setup_is_not() {
        let h = std::ptr::dangling_mut();
        let mut w = Windows::default();
        w.consider(h, "Window Class", "SISR Studio Setup", false, true, true);
        assert_eq!(w.main, None);
        w.consider(h, "Window Class", "SISR Studio 0.2.2 Alpha", false, true, true);
        assert_eq!(w.main, Some(h));
        assert!(!w.blocked);
    }

    #[test]
    fn hidden_main_is_eligible_but_never_discard_prompts_or_overlays() {
        let h = std::ptr::dangling_mut();
        let mut w = Windows::default();
        w.consider(h, "SDL_app", "SISR Studio", false, true, true);
        w.consider(h, "Window Class", "SISR Studio", true, true, true);
        w.consider(h, "Window Class", "Other", false, true, true);
        assert_eq!(w.main, None);
        w.consider(h, "Window Class", "SISR Studio", false, true, false);
        assert_eq!(w.main, Some(h));
        assert!(!w.blocked);
        w.consider(h, "#32770", "SISR Studio", false, true, true);
        assert!(w.blocked);
        let mut w = Windows::default();
        w.consider(h, "Window Class", "SISR Studio", false, false, true);
        assert!(w.blocked);
        let mut w = Windows::default();
        for _ in 0..2 {
            w.consider(h, "Window Class", "SISR Studio", false, true, true);
        }
        assert!(w.blocked);
    }

    #[test]
    fn cancelled_or_failed_wait_cannot_commit_even_if_process_just_exited() {
        let mut state = Wait::Idle;
        assert!(!state.cancel());
        state = Wait::Active;
        assert!(state.cancel());
        assert!(!state.cancel());
        assert_eq!(state.finish(Ok(())), Err(CANCELLED.into()));
        assert_eq!(state, Wait::Idle);
        state = Wait::Active;
        assert!(state.finish::<()>(Err("timeout".into())).is_err());
        assert!(!state.cancel());
        assert_eq!(
            wait_for_exit(&[], BUDGET, || false),
            Ok(None)
        );
        assert_eq!(
            wait_for_exit(&[], BUDGET, || true),
            Err(CANCELLED.into())
        );
    }

    // A disposable child, never the installed program, owns a real hidden
    // top-level window of the class and title used by Slint / winit on Windows.
    fn hidden_child(veto: bool) {
        let cls = wide("Window Class");
        let inst = unsafe { GetModuleHandleW(null()) };
        let mut wc: WNDCLASSEXW = unsafe { std::mem::zeroed() };
        wc.cb_size = std::mem::size_of::<WNDCLASSEXW>() as u32;
        wc.h_instance = inst;
        wc.lpsz_class_name = cls.as_ptr();
        wc.lpfn_wnd_proc = Some(DefWindowProcW);
        assert_ne!(unsafe { RegisterClassExW(&wc) }, 0);
        let window = unsafe {
            CreateWindowExW(
                0,
                cls.as_ptr(),
                wide("SISR Studio").as_ptr(),
                0,
                0,
                0,
                80,
                40,
                null_mut(),
                null_mut(),
                inst,
                null_mut(),
            )
        };
        assert!(!window.is_null());
        assert_eq!(unsafe { IsWindowVisible(window) }, 0);
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        let start = Instant::now();
        let mut received = None;
        // Pin the vetoing window until the parent actually observed the result.
        // If the parent exits, its stdin pipe closes and the child fails promptly.
        let release = veto.then(|| {
            std::thread::spawn(|| {
                let mut byte = [0u8];
                std::io::Read::read_exact(&mut std::io::stdin(), &mut byte).unwrap();
                assert_eq!(byte, [1]);
            })
        });
        loop {
            if unsafe { PeekMessageW(&mut msg, window, WM_CLOSE, WM_CLOSE, 1) } != 0 {
                assert_eq!(msg.message, WM_CLOSE);
                assert_eq!(unsafe { IsWindowVisible(window) }, 0);
                assert!(received.is_none(), "duplicate close request");
                received = Some(Instant::now());
            }
            if received.is_some()
                && release.as_ref().is_none_or(|signal| signal.is_finished())
            {
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "child timed out waiting for WM_CLOSE or test release"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        if let Some(signal) = release {
            signal.join().unwrap();
        }
        assert_eq!(
            unsafe { PeekMessageW(&mut msg, window, WM_CLOSE, WM_CLOSE, 1) },
            0,
            "duplicate close request"
        );
        unsafe {
            DestroyWindow(window);
        }
    }

    #[test]
    fn real_hidden_window_exits_once_and_veto_is_respected() {
        const MODE: &str = "SISR_SETUP_TEST_CHILD_MODE";
        if let Ok(mode) = std::env::var(MODE) {
            if mode == "late" {
                std::thread::sleep(Duration::from_millis(400));
            }
            return hidden_child(mode == "veto");
        }
        let exe = std::env::current_exe().unwrap();
        let spawn = |mode: &str| {
            Command::new(&exe)
                .args([
                    "--exact",
                    "studio_exit::tests::real_hidden_window_exits_once_and_veto_is_respected",
                ])
                .env(MODE, mode)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .unwrap()
        };
        let dir = exe.parent().unwrap();
        for mode in ["accept", "veto"] {
            let mut child = spawn(mode);
            let only_child =
                |pid: u32, name: &OsStr| pid == child.id() && Some(name) == exe.file_name();
            assert!(
                scan(&dir.join("not-the-target"), only_child)
                    .err()
                    .unwrap()
                    .contains(&child.id().to_string())
            );
            let mut apps = scan(dir, only_child).unwrap();
            assert_eq!(apps.len(), 1);
            let app = &apps[0];
            assert_eq!(
                app.image().unwrap().canonicalize().unwrap(),
                exe.canonicalize().unwrap()
            );
            let start = Instant::now();
            while Windows::inspect(child.id())
                .unwrap()
                .eligible()
                .unwrap()
                .is_none()
            {
                assert!(start.elapsed() < Duration::from_secs(8));
                std::thread::sleep(Duration::from_millis(10));
            }
            let budget = if mode == "veto" {
                Duration::from_secs(1)
            } else {
                Duration::from_secs(4)
            };
            let mut late = None;
            if mode == "accept" {
                let next = spawn("late");
                let snapshot = scan(dir, |pid, n| {
                    (pid == child.id() || pid == next.id()) && Some(n) == exe.file_name()
                })
                .unwrap();
                assert_eq!(snapshot.len(), 2);
                assert!(
                    confirm_set(&apps, &snapshot)
                        .unwrap_err()
                        .contains(&next.id().to_string())
                );
                apps = snapshot;
                let text = consent_text(&apps);
                assert!(
                    text.contains(&child.id().to_string()) && text.contains(&next.id().to_string())
                );
                assert!(confirm_set(&apps, &apps[..1]).is_ok());
                late = Some(next);
            }
            let result = wait_for_exit(&apps, budget, || false);
            if mode == "accept" {
                assert_eq!(result.unwrap(), None);
            } else {
                assert!(result.unwrap_err().contains(&format!("PID {}", child.id())));
                assert!(child.try_wait().unwrap().is_none());
                std::io::Write::write_all(&mut child.stdin.take().unwrap(), &[1]).unwrap();
            }
            assert!(child.wait().unwrap().success());
            if let Some(mut next) = late {
                assert!(next.wait().unwrap().success());
            }
            assert!(apps.iter().all(|p| p.exited().unwrap()));
        }
    }
}

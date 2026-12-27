//! Earlier installers posted WM_CLOSE to every visible top-level window.
//! On Windows winit has a second, invisible-to-the-user WS_VISIBLE popup.
//! Destroying that popup loses the queued quit event before run() returns.
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{EnumThreadWindows, GetClassNameW, WM_CLOSE, WM_NCDESTROY},
    },
};

const DISPATCHER: &str = "Winit Thread Event Target";
const SUBCLASS_ID: usize = 0x53495352;

fn is_class(window: HWND, class: &str) -> bool {
    let mut text = [0u16; 64];
    let n = unsafe { GetClassNameW(window, text.as_mut_ptr(), text.len() as i32) };
    n > 0 && text[..n as usize].iter().copied().eq(class.encode_utf16())
}

unsafe extern "system" fn protect_dispatcher(
    window: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_CLOSE {
        return 0;
    }
    // winit destroys this HWND directly at the end of the event loop.
    // Never consume WM_DESTROY, WM_NCDESTROY or session shutdown messages.
    unsafe {
        if msg == WM_NCDESTROY {
            RemoveWindowSubclass(window, Some(protect_dispatcher), id);
        }
        DefSubclassProc(window, msg, w, l)
    }
}

unsafe extern "system" fn protect(window: HWND, data: LPARAM) -> i32 {
    if is_class(window, DISPATCHER) {
        // Only the current GUI thread. No global hooks or cross-process writes.
        unsafe {
            if SetWindowSubclass(window, Some(protect_dispatcher), SUBCLASS_ID, 0) != 0 {
                *(data as *mut bool) = true;
            }
        }
    }
    1
}

pub(crate) fn install() -> bool {
    let mut attached = false;
    // EnumThreadWindows invokes the callback synchronously and never retains data.
    unsafe {
        EnumThreadWindows(
            GetCurrentThreadId(),
            Some(protect),
            (&mut attached as *mut bool) as LPARAM,
        );
    }
    attached
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::ComponentHandle;
    use std::cell::Cell;
    use std::ffi::c_void;
    use std::os::windows::process::CommandExt;
    use std::ptr::{null, null_mut};
    use std::rc::Rc;
    use std::time::Duration;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GW_OWNER, GetWindow, IsWindow, IsWindowVisible, PostMessageW,
    };

    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreateDesktopW(
            name: *const u16,
            device: *const u16,
            mode: *mut c_void,
            flags: u32,
            access: u32,
            sa: *mut c_void,
        ) -> *mut c_void;
        fn SetThreadDesktop(desk: *mut c_void) -> i32;
    }

    unsafe extern "system" fn collect(window: HWND, data: LPARAM) -> i32 {
        unsafe {
            if IsWindowVisible(window) != 0 && GetWindow(window, GW_OWNER).is_null() {
                let list = &mut *(data as *mut [HWND; 2]);
                if is_class(window, "Window Class") {
                    list[0] = window;
                }
                if is_class(window, DISPATCHER) {
                    list[1] = window;
                }
            }
        }
        1
    }

    fn pair() -> [HWND; 2] {
        let mut windows: [HWND; 2] = [null_mut(); 2];
        unsafe {
            EnumThreadWindows(
                GetCurrentThreadId(),
                Some(collect),
                (&mut windows as *mut [HWND; 2]) as LPARAM,
            );
        }
        assert!(!windows[0].is_null() && !windows[1].is_null());
        windows
    }

    #[test]
    fn legacy_close_keeps_the_event_loop_alive_until_the_main_window_accepts() {
        const CASE: &str = "SISR_TEST_DISPATCHER_CHILD";
        let Ok(order) = std::env::var(CASE) else {
            for order in [
                "main-first",
                "dispatcher-first",
                "main-first-veto",
                "dispatcher-first-veto",
            ] {
                let result=std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--exact","exit_guard::tests::legacy_close_keeps_the_event_loop_alive_until_the_main_window_accepts","--test-threads=1"])
                    .env(CASE,order).env("RUST_MIN_STACK","8388608")
                    .creation_flags(0x08000000).output().unwrap();
                assert!(
                    result.status.success()
                        && String::from_utf8_lossy(&result.stdout).contains("1 passed; 0 failed;"),
                    "{order} {:?}: {} {}",
                    result.status,
                    String::from_utf8_lossy(&result.stdout),
                    String::from_utf8_lossy(&result.stderr)
                );
            }
            return;
        };

        // A private desktop in a disposable test process. Never bring it to
        // the foreground. No real profile, device, engine or Steam session.
        let name: Vec<_> = format!("SISR-QA-close-{}\0", std::process::id())
            .encode_utf16()
            .collect();
        unsafe {
            let d = CreateDesktopW(name.as_ptr(), null(), null_mut(), 0, 0xc7, null_mut());
            assert!(!d.is_null());
            assert_ne!(SetThreadDesktop(d), 0);
        }
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(15));
            std::process::exit(45);
        });
        let window = crate::Studio::new().unwrap();
        assert!(install());
        let calls = Rc::new(Cell::new(0));
        let veto = order.ends_with("-veto");
        let seen = calls.clone();
        window.window().on_close_requested(move || {
            seen.set(seen.get() + 1);
            if veto && seen.get() == 1 {
                slint::Timer::single_shot(Duration::from_millis(80), move || {
                    let [main, dispatcher] = pair();
                    assert_ne!(unsafe { IsWindow(dispatcher) }, 0);
                    assert_ne!(unsafe { PostMessageW(main, WM_CLOSE, 0, 0) }, 0);
                });
                slint::CloseRequestResponse::KeepWindowShown
            } else {
                slint::CloseRequestResponse::HideWindow
            }
        });
        slint::Timer::single_shot(Duration::from_millis(90), move || {
            let mut ordered = pair();
            if order.starts_with("dispatcher-first") {
                ordered.reverse();
            }
            for h in ordered {
                assert_ne!(unsafe { PostMessageW(h, WM_CLOSE, 0, 0) }, 0);
            }
        });
        window.run().unwrap();
        assert_eq!(calls.get(), if veto { 2 } else { 1 });
    }
}

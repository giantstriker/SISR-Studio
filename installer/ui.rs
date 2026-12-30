//! One non-modal window for options, progress, decisions and Steam handoff.
use super::*;
use flow::{Job, Question, Update};
use std::{cell::RefCell, sync::mpsc};
mod draw;
mod folders;
mod host;
mod layout;
mod native;
#[cfg(test)]
mod tests;
use layout::*;
use native::*;

fn setup_label() -> &'static str {
    static LABEL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    LABEL.get_or_init(|| format!("安装程序 · {}", version::display(version())))
}

#[derive(Clone)]
enum Page {
    Ready,
    Drivers,
    Browse,
    Installing,
    Ask(Question),
    Failed,
    Done(Installed),
}

#[derive(Clone)]
struct View {
    page: Page,
    plan: Plan,
    repair: Drivers,
    step: Step,
    cancelling: bool,
    feedback: String,
    error: bool,
    location: String,
    destination: String,
    loading: bool,
    can_choose: bool,
    has_parent: bool,
    wrapped: bool,
    dpi: i32,
}
impl View {
    fn new(plan: Plan, dpi: i32) -> Self {
        Self {
            page: Page::Ready,
            plan,
            repair: Drivers::default(),
            step: Step::Unpack,
            cancelling: false,
            feedback: String::new(),
            error: false,
            location: String::new(),
            destination: String::new(),
            loading: false,
            can_choose: false,
            has_parent: false,
            wrapped: false,
            dpi,
        }
    }
}

struct Window {
    view: View,
    job: Option<Job>,
    answer: Option<mpsc::Sender<bool>>,
    browser: folders::Browser,
    exit_pending: bool,
    hot: HWND,
    field_font: HFONT,
}
impl Window {
    fn new(view: View) -> Self {
        Self {
            view,
            job: None,
            answer: None,
            browser: folders::Browser::default(),
            exit_pending: false,
            hot: null_mut(),
            field_font: null_mut(),
        }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        if !self.field_font.is_null() {
            unsafe {
                DeleteObject(self.field_font);
            }
        }
    }
}

// Never hold a mutable borrow while calling Win32. Focus changes and
// programmatic control updates may deliver nested messages synchronously.
thread_local! {
    static WINDOW:RefCell<Window>=RefCell::new(Window::new(View::new(Plan::new(PathBuf::new()),96)));
}
fn alter<T>(f: impl FnOnce(&mut Window) -> T) -> T {
    WINDOW.with(|u| f(&mut u.borrow_mut()))
}
fn view() -> View {
    WINDOW.with(|u| u.borrow().view.clone())
}

fn ready(h: HWND, feedback: &str) {
    alter(|u| {
        u.browser = folders::Browser::default();
        u.view.page = Page::Ready;
        u.view.cancelling = false;
        u.view.feedback = feedback.into();
        u.view.error = false;
    });
    host::layout(h, ACTION);
}

fn failed(h: HWND, reason: &str) {
    alter(|u| u.view.page = Page::Failed);
    set_text(
        item(h, NOTICE),
        &reason.replace("\r\n", "\n").replace('\n', "\r\n"),
    );
    host::layout(h, BACK);
}

fn start(h: HWND) {
    if alter(|u| u.job.is_some()) {
        return;
    }
    let dir = match flow::typed_dir(&text(item(h, DIR))) {
        Ok(p) => p,
        Err(e) => {
            alter(|u| {
                u.view.feedback = e;
                u.view.error = true;
            });
            unsafe {
                SetFocus(item(h, DIR));
            }
            invalidate(h);
            return;
        }
    };
    let plan = alter(|u| {
        u.view.plan.dir = dir;
        u.view.feedback.clear();
        u.view.error = false;
        u.view.plan.clone()
    });
    match Job::start(h, plan) {
        Ok(job) => {
            alter(|u| {
                u.job = Some(job);
                u.view.page = Page::Installing;
                u.view.step = Step::Unpack;
                u.view.cancelling = false;
                u.exit_pending = false;
            });
            host::layout(h, 0);
        }
        Err(e) => failed(h, &e),
    }
}

fn finish(h: HWND, result: Result<Installed, String>) {
    let exit = alter(|u| {
        u.job = None;
        u.answer = None;
        u.view.cancelling = false;
        std::mem::take(&mut u.exit_pending)
    });
    match result {
        Ok(info) => {
            let target = alter(|u| {
                u.view.page = Page::Done(info);
                u.view.feedback.clear();
                u.view.error = false;
                u.view.plan.target()
            });
            set_text(item(h, TARGET), &target);
            host::layout(h, ACTION);
        }
        Err(e) if e == studio_exit::CANCELLED => {
            if exit {
                unsafe {
                    DestroyWindow(h);
                }
            } else {
                ready(h, "已取消安装，未替换程序文件。");
            }
        }
        Err(e) => failed(h, &e),
    }
}

fn update(h: HWND) {
    loop {
        let next = alter(|u| u.job.as_ref().map(|j| j.rx.try_recv()));
        match next {
            None | Some(Err(mpsc::TryRecvError::Empty)) => break,
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                finish(h, Err("安装任务已中断，请检查安装目录。".into()));
                break;
            }
            Some(Ok(Update::Progress(step))) => {
                let reflow = alter(|u| {
                    let changed = u.view.step.cancellable() != step.cancellable();
                    u.view.step = step;
                    changed
                });
                if reflow {
                    host::layout(h, if step.cancellable() { BACK } else { 0 });
                } else {
                    invalidate(h);
                }
            }
            Some(Ok(Update::Confirm(q, answer))) => {
                set_text(item(h, NOTICE), q.detail());
                alter(|u| {
                    u.view.page = Page::Ask(q);
                    u.answer = Some(answer);
                });
                // Never preselect the destructive legacy fallback.
                host::layout(h, BACK);
                break;
            }
            Some(Ok(Update::Finished(result))) => {
                finish(h, result);
                break;
            }
        }
    }
}
fn respond(h: HWND, yes: bool, exit: bool) {
    let Some(tx) = alter(|u| {
        u.view.page = Page::Installing;
        u.exit_pending = exit;
        u.view.cancelling = !yes;
        u.view.step = if matches!(u.view.step, Step::Waiting) {
            Step::LegacyExit
        } else {
            Step::Inspect
        };
        u.answer.take()
    }) else {
        return;
    };
    host::layout(h, 0);
    if tx.send(yes).is_err() {
        update(h);
    }
}
fn cancel_wait(h: HWND, exit: bool) {
    if alter(|u| {
        if !u.job.as_ref().is_some_and(Job::cancel_wait) {
            return false;
        }
        u.view.cancelling = true;
        u.exit_pending = exit;
        true
    }) {
        host::layout(h, 0);
    }
}

fn close(h: HWND) {
    match view().page {
        Page::Installing => cancel_wait(h, true),
        Page::Ask(_) => respond(h, false, true),
        _ => unsafe {
            DestroyWindow(h);
        },
    }
}

fn copy_field(h: HWND, id: i32, write: impl FnOnce(HWND, &str) -> bool) {
    let v = view();
    if !matches!(v.page, Page::Done(_)) {
        return;
    }
    let (field, value, message) = match id {
        COPY_PATH => (TARGET, v.plan.target(), "程序路径已复制"),
        _ => return,
    };
    let ok = write(h, &value);
    alter(|u| {
        u.view.feedback = if ok {
            message
        } else {
            "剪贴板暂不可用，已选中内容，可按 Ctrl+C 重试。"
        }
        .into();
        u.view.error = !ok;
    });
    if !ok {
        let edit = item(h, field);
        unsafe {
            SetFocus(edit);
            SendMessageW(edit, 0xb1, 0, -1);
        }
    }
    invalidate(h);
}

fn click(h: HWND, id: i32) {
    let v = view();
    if !v.fields().iter().any(|w| w.id == id && w.enabled) {
        return;
    }
    match id {
        CLOSE => {
            close(h);
            return;
        }
        MINIMIZE => {
            unsafe {
                ShowWindow(h, 6);
            }
            return;
        }
        _ => (),
    }
    match (&v.page, id) {
        (Page::Ready, DESKTOP) => {
            alter(|u| u.view.plan.desktop = !u.view.plan.desktop);
            invalidate(item(h, id));
        }
        (Page::Ready, BROWSE) => {
            let dir = PathBuf::from(text(item(h, DIR)).trim().trim_matches('"'));
            folders::begin(h, Some(dir));
        }
        (Page::Ready, REPAIR) => {
            alter(|u| {
                u.view.page = Page::Drivers;
                u.view.repair = u.view.plan.drivers;
            });
            host::layout(h, HID);
        }
        (Page::Ready, ACTION) | (Page::Failed, ACTION) => start(h),
        (Page::Drivers, HID | USB) => {
            alter(|u| {
                let toggle = if id == HID {
                    &mut u.view.repair.hidhide
                } else {
                    &mut u.view.repair.usbip
                };
                *toggle = !*toggle;
            });
            invalidate(item(h, id));
        }
        (Page::Drivers, ACTION) => {
            alter(|u| u.view.plan.drivers = u.view.repair);
            ready(h, "");
        }
        (Page::Browse, DRIVES) => folders::begin(h, None),
        (Page::Browse, UP) => folders::up(h),
        (Page::Browse, ACTION) => {
            set_text(item(h, DIR), &v.destination);
            ready(h, "");
        }
        (Page::Installing, BACK) => cancel_wait(h, false),
        (Page::Ask(_), BACK | ACTION) => respond(h, id == ACTION, false),
        (Page::Done(_), COPY_PATH) => copy_field(h, id, native::copy),
        (Page::Done(_), ACTION) | (Page::Ready, BACK) => close(h),
        (_, BACK) => ready(h, ""),
        _ => (),
    }
}

pub(super) fn run() {
    let dir = super::existing_install_dir().or_else(|| special_dir(CSIDL_PROGRAM_FILES)
        .map(|dir| dir.join("SISR Studio")))
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files\SISR Studio"));
    host::run(Plan::new(dir));
}

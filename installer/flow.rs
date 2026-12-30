//! One installation at a time. The worker only ever posts notifications;
//! Windows controls, focus and inline answers belong to the UI thread.
use super::{
    APP, HWND, PostMessageW,
    studio_exit::{self, Wait},
};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
pub(super) const WAKE: u32 = 0x8001;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) struct Drivers {
    // Replacing a driver requires an explicit opt-in before starting.
    pub hidhide: bool,
    pub usbip: bool,
}
impl Drivers {
    pub fn note(self) -> &'static str {
        match (self.hidhide, self.usbip) {
            (false, false) => "沿用已有驱动，自动补齐缺少的驱动",
            (true, false) => "重新安装 HidHide，保留已有的 USB/IP",
            (false, true) => "重新安装 USB/IP，保留已有的 HidHide",
            (true, true) => "重新安装 HidHide 和 USB/IP",
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct Plan {
    pub dir: PathBuf,
    pub desktop: bool,
    pub drivers: Drivers,
}
impl Plan {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            desktop: true,
            drivers: Drivers::default(),
        }
    }

    pub fn target(&self) -> String {
        self.dir.join(APP).to_string_lossy().into_owned()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Installed {
    pub reboot: bool,
    pub registration_missing: bool,
    pub shortcuts_missing: bool,
}
impl Installed {
    pub fn note(self) -> String {
        let mut out = Vec::new();
        if self.reboot {
            out.push("重启 Windows 后驱动生效");
        }
        if self.registration_missing {
            out.push("卸载请运行 Uninstall.exe");
        }
        if self.shortcuts_missing {
            out.push("部分快捷方式未创建");
        }
        out.join("  ·  ")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    Unpack,
    Inspect,
    Waiting,
    LegacyExit,
    Helpers,
    Restore,
    RepairAccess,
    Files,
    Drivers,
    HidHide,
    UsbIp,
    Finish,
}

impl Step {
    pub fn cancellable(self) -> bool {
        matches!(self, Self::Waiting | Self::Helpers)
    }

    pub fn details(self) -> (usize, u8, &'static str) {
        match self {
            Self::Unpack => (0, 5, "正在校验并解压安装包"),
            Self::Inspect => (1, 25, "正在检查运行状态"),
            Self::Waiting => (1, 27, "正在等待 Studio 安全退出"),
            Self::LegacyExit => (1, 28, "正在退出旧版 Studio"),
            Self::Helpers => (1, 29, "正在等待手柄组件退出"),
            Self::Restore => (1, 31, "正在恢复手柄访问"),
            Self::RepairAccess => (1, 34, "正在修复 HidHide 并恢复手柄访问"),
            Self::Files => (2, 39, "正在更新程序文件"),
            Self::Drivers => (3, 55, "正在检查手柄驱动"),
            Self::HidHide => (3, 68, "正在安装 HidHide"),
            Self::UsbIp => (3, 84, "正在安装 USB/IP"),
            Self::Finish => (4, 95, "正在创建快捷方式和卸载入口"),
        }
    }
}
pub(super) const STEPS: [&str; 5] = [
    "校验并解压安装包",
    "准备安装环境",
    "更新程序文件",
    "配置手柄驱动",
    "创建快捷方式和卸载入口",
];

#[derive(Clone, Debug)]
pub(super) enum Question {
    Close(String),
    Legacy(String),
}
impl Question {
    pub fn title(&self) -> &'static str {
        match self {
            Self::Close(_) => "Studio 正在运行",
            Self::Legacy(_) => "旧版 Studio 无响应",
        }
    }
    pub fn detail(&self) -> &str {
        match self {
            Self::Close(s) | Self::Legacy(s) => s,
        }
    }
    pub fn action(&self) -> &'static str {
        match self {
            Self::Close(_) => "退出并继续",
            Self::Legacy(_) => "结束旧版进程",
        }
    }
}

pub(super) enum Update {
    Progress(Step),
    Confirm(Question, mpsc::Sender<bool>),
    Finished(Result<Installed, String>),
}
pub(super) struct Reporter {
    window: usize,
    tx: mpsc::Sender<Update>,
    wait: Arc<Mutex<Wait>>,
}
pub(super) struct Job {
    pub rx: mpsc::Receiver<Update>,
    wait: Arc<Mutex<Wait>>,
}

pub(super) fn pair(window: HWND) -> (Job, Reporter) {
    let (tx, rx) = mpsc::channel();
    let wait = Arc::new(Mutex::new(Wait::Idle));
    (
        Job {
            rx,
            wait: wait.clone(),
        },
        Reporter {
            window: window as usize,
            tx,
            wait,
        },
    )
}
impl Job {
    pub fn start(hwnd: HWND, plan: Plan) -> Result<Self, String> {
        let (job, reporter) = pair(hwnd);
        std::thread::Builder::new()
            .name("setup".into())
            .spawn(move || {
                let outcome = std::panic::catch_unwind(|| super::do_install(&reporter, &plan))
                    .unwrap_or_else(|_| Err("安装意外中断，请检查安装目录和驱动状态。".into()));
                reporter.send(Update::Finished(outcome));
            })
            .map_err(|e| format!("无法启动安装任务。{e}"))?;
        Ok(job)
    }

    pub fn cancel_wait(&self) -> bool {
        self.wait.lock().is_ok_and(|mut w| w.cancel())
    }
}
impl Reporter {
    pub(super) fn send(&self, event: Update) -> bool {
        self.tx.send(event).is_ok() && unsafe { PostMessageW(self.window as HWND, WAKE, 0, 0) != 0 }
    }

    pub fn step(&self, step: Step) {
        self.send(Update::Progress(step));
    }

    pub fn confirm(&self, question: Question) -> bool {
        let (yes, answer) = mpsc::channel();
        self.send(Update::Confirm(question, yes)) && answer.recv().unwrap_or(false)
    }

    pub fn waiting<T>(
        &self,
        step: Step,
        work: impl FnOnce(&dyn Fn() -> bool) -> Result<T, String>,
    ) -> Result<T, String> {
        let lock = || self.wait.lock().map_err(|_| studio_exit::CANCELLED.to_string());
        *lock()? = Wait::Active;
        self.step(step);
        let result = work(&|| !matches!(lock().as_deref(), Ok(Wait::Active)));
        lock()?.finish(result)
    }
}

pub(super) const PATH_LIMIT: usize = 518;

pub(super) fn typed_dir(raw: &str) -> Result<PathBuf, String> {
    // Count the extra guard character before trimming quotes or whitespace.
    // A paste stopped at the edit control's limit must never pick a shorter path.
    if raw.encode_utf16().count() > PATH_LIMIT {
        return Err("安装路径过长，请选择较短的目录。".into());
    }
    let text = raw.trim();
    let text = text
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(text);
    if text.is_empty() || text.chars().any(char::is_control) {
        return Err("请输入本机磁盘上的完整安装目录。".into());
    }
    let normalized = text.replace('/', "\\");
    let path = Path::new(&normalized);
    // Check on disk in the worker before extracting, closing Studio or replacing any file.
    super::check_path_syntax(path)?;
    Ok(path.components().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_paths_are_validated_without_truncating_or_duplicating_the_target() {
        for input in [
            r#""D:\应用\My Apps\SISR Studio""#,
            r"D:/应用/My Apps//SISR Studio/",
            r"D:\应用\My Apps\.\SISR Studio",
        ] {
            let plan = Plan::new(typed_dir(input).unwrap());
            assert_eq!(plan.target(), r"D:\应用\My Apps\SISR Studio\SISR Studio.exe");
        }
        for invalid in [
            "",
            "   ",
            "x",
            "x\0",
            r"C:\",
            r"C:apps",
            r"\\host\apps",
            r"C:\..\apps",
            r"C:\test.\file",
            r"C:\test:ads",
            r"C:\*",
            "C:\\apps\nother",
            r#""C:\app"#,
        ] {
            assert!(typed_dir(invalid).is_err(), "{invalid:?}");
        }
        let full = format!(
            "C:\\{}\\{}\\{}",
            "a".repeat(200),
            "b".repeat(200),
            "c".repeat(PATH_LIMIT - 405)
        );
        assert!(typed_dir(&full).is_ok());
        assert!(typed_dir(&format!("{full} ")).is_err());
        assert!(typed_dir(&format!("{}\u{1f3ae}", &full[..full.len() - 1])).is_err());
    }
}

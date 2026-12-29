//! Read-only polling of clean VDFs. A scan is a negative filter, never
//! permission to install a stale document, repair a file or publish a draft.
use crate::{Editor, Studio};
use slint::ComponentHandle;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, Receiver, SyncSender, TrySendError},
    },
};

struct Request {
    path: PathBuf,
    version: u64,
    ms: bool,
    base: Arc<str>,
}

pub(crate) struct Reply {
    request: Request,
    unchanged: bool,
}

impl Reply {
    fn check(request: Request, verified: &mut Option<Arc<str>>) -> Self {
        let unchanged = request
            .path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("vdf"))
            && std::fs::read(&request.path).is_ok_and(|disk| disk == request.base.as_bytes())
            && (!request.ms || lossless(&request.base, verified));
        Self { request, unchanged }
    }

    pub(crate) fn current(&self, ed: &Editor, ms: bool) -> bool {
        let q = &self.request;
        ed.path.as_ref() == Some(&q.path)
            && ed.version == q.version
            && ed.base == q.base.as_ref()
            && ed.base == ed.profile.text
            && !ed.sync_blocked
            && q.ms == ms
    }

    pub(crate) fn unchanged(&self) -> bool {
        self.unchanged
    }
}

// Memoize only an exact layout that already has lossless MS settings.
// An error or a required repair is always rechecked by Editor::sync.
fn lossless(base: &Arc<str>, verified: &mut Option<Arc<str>>) -> bool {
    if verified
        .as_ref()
        .is_some_and(|old| Arc::ptr_eq(old, base) || old == base)
    {
        return true;
    }
    let ok = matches!(
        crate::motion_ms::enforce_vdf_lossless_base(base),
        Ok((_, false))
    );
    *verified = ok.then(|| base.clone());
    ok
}

pub(crate) struct Watch {
    tx: SyncSender<Request>,
    rx: Receiver<Reply>,
    base: Option<Arc<str>>,
    busy: bool,
}

impl Watch {
    pub(crate) fn start(u: &Studio) -> Option<Self> {
        let (tx, requests) = mpsc::sync_channel(1);
        let (results, rx) = mpsc::sync_channel(1);
        let ui = u.as_weak();
        std::thread::Builder::new()
            .name("layout-watch".into())
            .spawn(move || {
                let mut verified = None;
                while let Ok(request) = requests.recv() {
                    let reply = Reply::check(request, &mut verified);
                    if results.send(reply).is_err()
                        || ui
                            .upgrade_in_event_loop(|w| w.invoke_poll_layout(true))
                            .is_err()
                    {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self {
            tx,
            rx,
            base: None,
            busy: false,
        })
    }

    pub(crate) fn take(&mut self) -> Option<Reply> {
        match self.rx.try_recv() {
            Ok(reply) => {
                self.busy = false;
                Some(reply)
            }
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.busy = false;
                None
            }
        }
    }

    /// At most one outstanding read, even if a removable drive is slow.
    /// No lock or wait on the UI thread. Use the normal sync path if the
    /// worker could not be started or has disconnected.
    pub(crate) fn request(&mut self, path: &Path, ed: &Editor, ms: bool) -> bool {
        if self.busy {
            // A slow read must not queue more work. The timer also drains
            // completed requests if an event-loop notification was missed.
            return true;
        }
        if self.base.as_deref() != Some(&ed.base) {
            self.base = Some(Arc::from(ed.base.as_str()));
        }
        let Some(base) = self.base.clone() else {
            return false;
        };
        let request = Request {
            path: path.to_owned(),
            version: ed.version,
            ms,
            base,
        };
        match self.tx.try_send(request) {
            Ok(()) => {
                self.busy = true;
                true
            }
            Err(TrySendError::Disconnected(_)) => false,
            Err(TrySendError::Full(_)) => true,
        }
    }
}

#[test]
fn unchanged_probe_rejects_late_answers_and_same_size_changes() {
    let root = std::env::temp_dir().join(format!(
        "studio-watch-{}-{}",
        std::process::id(),
        crate::version()
    ));
    std::fs::create_dir(&root).unwrap();
    let path = root.join("demo.vdf");
    let base = include_str!("../../templates/gamepad.vdf");
    std::fs::write(&path, base).unwrap();
    let mut ed = Editor::from_profile(&path, crate::profile::Profile::parse(base.into()).unwrap());
    let probe = |ed: &Editor| {
        Reply::check(
            Request {
                path: path.clone(),
                base: Arc::from(base),
                version: ed.version,
                ms: false,
            },
            &mut None,
        )
    };
    let ok = probe(&ed);
    assert!(ok.current(&ed, false) && ok.unchanged());
    assert!(!ok.current(&ed, true));
    ed.profile.text.push(' ');
    assert!(!ok.current(&ed, false));
    ed.profile.text.pop();
    ed.path = Some(root.join("other.vdf"));
    assert!(!ok.current(&ed, false));
    ed.path = Some(path.clone());
    ed.version = crate::version();
    assert!(!ok.current(&ed, false));
    let mut bytes = base.as_bytes().to_vec();
    bytes[0] ^= 1;
    std::fs::write(&path, bytes).unwrap();
    assert!(!probe(&ed).unchanged());
    std::fs::remove_file(&path).unwrap();
    assert!(!probe(&ed).unchanged());
    std::fs::remove_dir(root).unwrap();
}

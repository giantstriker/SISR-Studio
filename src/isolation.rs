use crate::{catalog, steam, ui::Studio};
use slint::{ComponentHandle, Timer, TimerMode};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::Write,
    path::Path,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering::SeqCst},
        mpsc,
    },
    thread,
    time::Duration,
};

static GLOBAL: AtomicBool = AtomicBool::new(false);
static EDIT: Mutex<()> = Mutex::new(());

pub fn game_edit() -> Result<MutexGuard<'static, ()>, String> {
    let lock = EDIT.lock().map_err(|_| "Steam Input 设置锁异常")?;
    if GLOBAL.load(SeqCst) {
        return Err("全局模式下不能启用其他游戏的 Steam Input".into());
    }
    Ok(lock)
}

// Keep per-game isolation while the relay reconnects. Only an explicit
// pause, leaving global mode or session teardown should release its lease.
pub(crate) fn should_isolate(w: &Studio) -> bool {
    isolation_state(
        GLOBAL.load(SeqCst),
        w.get_startup_check().is_empty() && !w.get_game_mode() && !w.get_paused(),
        w.get_running() && !w.get_stopping(),
    )
}

fn isolation_state(held: bool, enabled: bool, ready: bool) -> bool {
    enabled && (held || ready)
}

#[test]
fn transient_reconnect_does_not_release_game_overrides() {
    assert!(!isolation_state(false, true, false));
    assert!(isolation_state(false, true, true));
    assert!(isolation_state(true, true, false));
    assert!(!isolation_state(true, false, true));
    assert!(!isolation_state(true, false, false));
}

pub fn leave_global() -> bool {
    GLOBAL.swap(false, SeqCst)
}

type Originals = BTreeMap<u32, i32>;
fn save(path: &Path, values: &Originals) -> Result<(), String> {
    let tmp = path.with_extension("tmp");
    let mut file = File::create(&tmp).map_err(|e| e.to_string())?;
    file.write_all(&serde_json::to_vec(values).map_err(|e| e.to_string())?)
        .and_then(|_| file.sync_all())
        .map_err(|e| e.to_string())?;
    drop(file);
    fs::rename(tmp, path).map_err(|e| e.to_string())
}

fn reconcile(
    path: &Path,
    wanted: &[u32],
    seen: &mut BTreeSet<u32>,
    read: impl Fn(u32) -> Result<i32, String>,
    set: impl Fn(u32, i32, i32) -> Result<(), String>,
) -> Result<(), String> {
    let mut originals: Originals = match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| "Steam Input 恢复记录损坏")?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Originals::new(),
        Err(e) => return Err(e.to_string()),
    };
    if originals
        .iter()
        .any(|(&id, &v)| catalog::game_id(id).is_none() || !matches!(v, 1 | 2))
    {
        return Err("Steam Input 恢复记录无效".into());
    }
    seen.retain(|id| wanted.contains(id));
    let mut errors = vec![];
    for (id, prior) in originals.clone() {
        if wanted.contains(&id) {
            continue;
        }
        let result = read(id).and_then(|now| if now == 0 { set(id, 0, prior) } else { Ok(()) });
        if let Err(e) = result {
            errors.push(format!("未能恢复游戏 {id} 的 Steam Input · {e}"));
        } else {
            originals.remove(&id);
            save(path, &originals)?;
        }
    }
    for &id in wanted {
        if catalog::game_id(id).is_none() || seen.contains(&id) {
            continue;
        }
        let result = (|| -> Result<(), String> {
            let old = read(id)?;
            if old != 0 {
                if !matches!(old, 1 | 2) {
                    return Err("未知设置".into());
                }
                // An interrupted write or external edit must never become
                // the new baseline for a record we already own.
                if originals.get(&id).is_some_and(|v| *v != old) {
                    originals.remove(&id);
                    save(path, &originals)?;
                    seen.insert(id);
                    return Ok(());
                }
                originals.insert(id, old);
                save(path, &originals)?;
                if let Err(error) = set(id, old, 0) {
                    if let Ok(current) = read(id) {
                        if current != 0 && current != old {
                            originals.remove(&id);
                            save(path, &originals)?;
                            seen.insert(id);
                        }
                    }
                    return Err(error);
                }
            }
            seen.insert(id);
            Ok(())
        })();
        if let Err(e) = result {
            errors.push(format!("未能暂停游戏 {id} 的 Steam Input · {e}"));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join(" / "))
    }
}

pub struct Session {
    timer: Timer,
    wake: mpsc::Sender<()>,
    handle: Option<thread::JoinHandle<()>>,
}

impl Session {
    pub fn start(w: &Studio) -> Self {
        let (wake, rx) = mpsc::channel();
        let timer = Timer::default();
        let weak = w.as_weak();
        let tx = wake.clone();
        timer.start(TimerMode::Repeated, Duration::from_millis(150), move || {
            let Some(w) = weak.upgrade() else { return };
            let on = should_isolate(&w);
            if GLOBAL.swap(on, SeqCst) != on {
                let _ = tx.send(());
            }
        });
        let weak = w.as_weak();
        let handle = thread::spawn(move || {
            let dir = crate::root().join("Data");
            let mut seen = BTreeSet::new();
            let mut account = 0;
            let mut last_error = String::new();
            let mut active = false;
            let mut closing = false;
            let mut retries = 0;
            let mut lease = None;
            loop {
                let on = GLOBAL.load(SeqCst) && !closing;
                let user = catalog::input_account();
                if user != account {
                    seen.clear();
                    account = user;
                    active = false;
                }
                let path = dir.join(format!("input-session-{user}.json"));
                if user != 0 && (on || active || path.exists()) {
                    let result = (|| -> Result<(), String> {
                        if lease.is_none() {
                            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                            let file = File::options()
                                .read(true)
                                .write(true)
                                .create(true)
                                .truncate(false)
                                .open(dir.join("input-session.lock"))
                                .map_err(|e| e.to_string())?;
                            file.try_lock()
                                .map_err(|_| "其他实例正在管理 Steam Input")?;
                            lease = Some(file);
                        }
                        let ids = if on { catalog::input_games() } else { vec![] };
                        let _lock = EDIT.lock().map_err(|_| "Steam Input 设置锁异常")?;
                        let check = || {
                            if catalog::input_account() == user {
                                Ok(())
                            } else {
                                Err("Steam 账号已切换".to_string())
                            }
                        };
                        reconcile(
                            &path,
                            &ids,
                            &mut seen,
                            |id| {
                                check()?;
                                steam::game_override(id)
                            },
                            |id, expected, value| {
                                check()?;
                                if value == 0 && !GLOBAL.load(SeqCst) {
                                    return Err("已取消全局输出".into());
                                }
                                steam::set_game_override(id, expected, value)
                            },
                        )?;
                        if !on && path.exists() {
                            fs::remove_file(&path).map_err(|e| e.to_string())?;
                        }
                        Ok(())
                    })();
                    active = on;
                    if let Err(e) = result {
                        if e != last_error {
                            last_error = e.clone();
                            let _ = weak.upgrade_in_event_loop(move |w| crate::notify(&w, -1, e));
                        }
                        if closing && retries < 1 {
                            retries += 1;
                            continue;
                        }
                    } else {
                        if !on {
                            lease = None;
                        }
                        last_error.clear();
                    }
                }
                if closing {
                    break;
                }
                if let Ok(()) = rx.recv_timeout(Duration::from_millis(if last_error.is_empty() {
                    300
                } else {
                    4000
                })) {
                    if STOP.load(SeqCst) {
                        closing = true;
                    }
                }
            }
        });
        Self {
            timer,
            wake,
            handle: Some(handle),
        }
    }
}
static STOP: AtomicBool = AtomicBool::new(false);
impl Drop for Session {
    fn drop(&mut self) {
        self.timer.stop();
        GLOBAL.store(false, SeqCst);
        STOP.store(true, SeqCst);
        let _ = self.wake.send(());
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[test]
fn override_roundtrip_is_scoped_and_recoverable() {
    use std::cell::RefCell;
    let path = std::env::temp_dir().join(format!("sisr-session-{}.json", std::process::id()));
    let map = RefCell::new(BTreeMap::from([(11, 1), (12, 2), (13, 0), (14, 2)]));
    let read = |id| Ok(map.borrow()[&id]);
    let write = |id, expected, v| {
        assert_eq!(map.borrow()[&id], expected);
        map.borrow_mut().insert(id, v);
        Ok(())
    };
    let mut seen = BTreeSet::new();
    reconcile(
        &path,
        &[11, 12, 13, 14, 0, 241100, u32::MAX],
        &mut seen,
        read,
        write,
    )
    .unwrap();
    assert!(map.borrow().values().all(|v| *v == 0));
    map.borrow_mut().insert(14, 1);
    reconcile(&path, &[12, 13, 14], &mut seen, read, write).unwrap();
    assert_eq!(map.borrow()[&11], 1);
    assert_eq!(map.borrow()[&12], 0);
    reconcile(&path, &[], &mut BTreeSet::new(), read, write).unwrap();
    assert_eq!(
        *map.borrow(),
        BTreeMap::from([(11, 1), (12, 2), (13, 0), (14, 1)])
    );
    fs::remove_file(path).unwrap();
}

#[test]
fn preserve_an_external_edit_during_disable() {
    let path = std::env::temp_dir().join(format!("sisr-conflict-{}.json", std::process::id()));
    let value = std::cell::Cell::new(1);
    let mut seen = BTreeSet::new();
    assert!(
        reconcile(
            &path,
            &[42],
            &mut seen,
            |_| Ok(value.get()),
            |_, _, _| {
                value.set(2);
                Err("changed".into())
            }
        )
        .is_err()
    );
    for ids in [&[42][..], &[]] {
        reconcile(
            &path,
            ids,
            &mut seen,
            |_| Ok(value.get()),
            |_, _, _| panic!("unexpected overwrite"),
        )
        .unwrap();
    }
    assert_eq!(value.get(), 2);
    fs::remove_file(path).unwrap();
}

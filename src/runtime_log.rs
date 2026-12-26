use std::{
    fs,
    io::Write,
    path::Path,
    sync::Mutex,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

static LAST: Mutex<Option<(std::path::PathBuf, String, Instant)>> = Mutex::new(None);
const LIMIT: u64 = 2 * 1024 * 1024;

pub(crate) fn append(path: &Path, message: &str) {
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    let winusb = path.ends_with("winusb-errors.log");
    if winusb
        && last.as_ref().is_some_and(|(p, m, t)| {
            p == path && m == message && now.duration_since(*t).as_secs() < 30
        })
    {
        return;
    }
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let line = format!("[{ts}] {message}\n");
    if line.len() as u64 > LIMIT {
        return;
    }
    if fs::metadata(path).is_ok_and(|m| m.len() + line.len() as u64 > LIMIT)
        && fs::rename(path, path.with_extension("log.1")).is_err()
    {
        return;
    }
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(path)
        && file.write_all(line.as_bytes()).is_ok()
        && winusb
    {
        *last = Some((path.to_owned(), message.to_owned(), now));
    }
}

#[test]
fn duplicate_errors_and_rotation() {
    let dir = std::env::temp_dir().join(format!("sisr-log-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let p = dir.join("winusb-errors.log");
    append(&p, "first");
    append(&p, "first");
    assert_eq!(fs::read_to_string(&p).unwrap().lines().count(), 1);
    for i in 0..2 {
        fs::File::create(&p).unwrap().set_len(LIMIT).unwrap();
        append(&p, &i.to_string());
        assert_eq!(
            fs::metadata(p.with_extension("log.1")).unwrap().len(),
            LIMIT
        );
        assert!(fs::metadata(&p).unwrap().len() < 100);
    }
    fs::remove_dir_all(dir).unwrap();
}

//! Preserve the existing Steam shortcut identity and all unedited binary fields.
use crate::{catalog, desktop, root, ui::Studio};
use slint::ComponentHandle;
use std::{
    fs,
    io::Write,
    ops::Range,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
type Res<T> = Result<T, String>;
#[derive(Default)]
struct Slot {
    title: String,
    app: u32,
    fields: Vec<(String, Range<usize>)>,
}
fn token<'a>(s: &'a [u8], pos: &mut usize) -> Res<&'a [u8]> {
    let start = *pos;
    let n = s
        .get(start..)
        .and_then(|b| b.iter().position(|c| *c == 0))
        .ok_or("快捷方式字段未结束")?;
    *pos = start + n + 1;
    Ok(&s[start..start + n])
}
fn scan(s: &[u8], pos: &mut usize, depth: usize, items: &mut Vec<Slot>) -> Res<()> {
    if depth > 12 {
        return Err("快捷方式嵌套太深".into());
    }
    let mut item = Slot::default();
    loop {
        let kind = *s.get(*pos).ok_or("快捷方式内容不完整")?;
        *pos += 1;
        if kind == 8 {
            break;
        }
        let key = String::from_utf8_lossy(token(s, pos)?).to_ascii_lowercase();
        let start = *pos;
        match kind {
            0 => scan(s, pos, depth + 1, items)?,
            1 => {
                let data = token(s, pos)?;
                if depth == 2 {
                    if key == "appname" {
                        item.title = String::from_utf8_lossy(data).into_owned()
                    }
                    if matches!(key.as_str(), "exe" | "startdir" | "launchoptions") {
                        item.fields.push((key, start..*pos - 1))
                    }
                }
            }
            2 | 7 => {
                *pos += if kind == 2 { 4 } else { 8 };
                let data = s.get(start..*pos).ok_or("编号不完整")?;
                if depth == 2 && key == "appid" && kind == 2 {
                    item.app = u32::from_le_bytes(data.try_into().unwrap())
                }
            }
            _ => return Err("不支持此 Steam 快捷方式格式".into()),
        }
    }
    if depth == 2 && item.title.eq_ignore_ascii_case("SteamInput Studio") {
        items.push(item)
    }
    Ok(())
}
fn slot(s: &[u8]) -> Res<Slot> {
    let mut items = vec![];
    let mut pos = 0;
    scan(s, &mut pos, 0, &mut items)?;
    if items.len() != 1 || items[0].app == 0 || pos != s.len() {
        return Err("请检查 Steam 库，确保其中只有一个名为「SteamInput Studio」的快捷方式".into());
    }
    Ok(items.pop().unwrap())
}
fn update(s: &[u8], exe: &Path) -> Res<(u32, Vec<u8>)> {
    let info = slot(s)?;
    let folder = exe
        .parent()
        .and_then(Path::to_str)
        .ok_or("无法读取程序目录")?;
    let mut next = s.to_vec();
    for key in ["exe", "startdir", "launchoptions"] {
        if info.fields.iter().filter(|e| e.0 == key).count() != 1 {
            return Err("快捷方式缺少必要字段或存在重复项".into());
        }
    }
    for (key, range) in info.fields.into_iter().rev() {
        let value = match key.as_str() {
            "exe" => format!("\"{}\"", exe.display()),
            "startdir" => format!("{}\\", folder.trim_end_matches('\\')),
            _ => "--engine --studio-relay".to_owned(),
        };
        next.splice(range, value.bytes());
    }
    let check = slot(&next)?;
    if check.app != info.app {
        return Err("Steam 快捷方式编号校验失败".into());
    }
    Ok((info.app, next))
}
pub fn path() -> Option<PathBuf> {
    let dir = catalog::apps()?;
    Some(
        catalog::steam()?
            .join("userdata")
            .join(dir.parent()?.file_name()?)
            .join("config/shortcuts.vdf"),
    )
}
pub fn id() -> Option<u32> {
    slot(&fs::read(path()?).ok()?).ok().map(|s| s.app)
}
pub fn verify() -> Res<String> {
    let s = fs::read(path().ok_or("Steam 未登录")?).map_err(|e| e.to_string())?;
    let (id, buf) = update(&s, &std::env::current_exe().map_err(|e| e.to_string())?)?;
    Ok(format!(
        "快捷方式编号 {} 保持不变 · 是否需要更新 {} · 尚未保存",
        slot(&buf)?.app == id,
        buf != s
    ))
}
#[repr(C)]
struct ProcessEntry {
    size: u32,
    usage: u32,
    pid: u32,
    heap: usize,
    module: u32,
    threads: u32,
    parent: u32,
    priority: i32,
    flags: u32,
    exe: [u16; 260],
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> isize;
    fn Process32FirstW(h: isize, p: *mut ProcessEntry) -> i32;
    fn Process32NextW(h: isize, p: *mut ProcessEntry) -> i32;
    #[link_name = "CloseHandle"]
    fn close_snapshot(h: *mut std::ffi::c_void) -> i32;
}
fn running() -> bool {
    unsafe {
        let h = CreateToolhelp32Snapshot(2, 0);
        if h == -1 {
            return true;
        }
        let mut p: ProcessEntry = std::mem::zeroed();
        p.size = std::mem::size_of::<ProcessEntry>() as u32;
        let mut present = Process32FirstW(h, &mut p) != 0;
        let mut result = !present;
        while present {
            let end = p.exe.iter().position(|c| *c == 0).unwrap_or(260);
            if String::from_utf16_lossy(&p.exe[..end]).eq_ignore_ascii_case("steam.exe") {
                result = true;
                break;
            }
            present = Process32NextW(h, &mut p) != 0
        }
        close_snapshot(h as *mut _);
        result
    }
}
fn install(file: &Path, exe: &Path, id: u32) -> Res<()> {
    if file.is_symlink() || running() {
        return Err("Steam 仍在运行，快捷方式未更改".into());
    }
    let before = fs::read(file).map_err(|e| e.to_string())?;
    let (check, next) = update(&before, exe)?;
    if id != check {
        return Err("Steam 快捷方式已更改，请重新尝试".into());
    }
    if before == next {
        return Ok(());
    }
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let dir = root().join("Data/ShortcutBackups");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let backup = dir.join(format!("shortcuts-{ts}.vdf"));
    let temp = file.with_extension(format!("studio-{ts}.tmp"));
    let write = |p: &Path, b: &[u8]| -> Res<()> {
        fs::File::create_new(p)
            .and_then(|mut f| {
                f.write_all(b)?;
                f.sync_all()
            })
            .map_err(|e| e.to_string())?;
        if fs::read(p).map_err(|e| e.to_string())? != b {
            return Err("快捷方式写入校验失败".into());
        }
        Ok(())
    };
    write(&backup, &before)?;
    write(&temp, &next)?;
    if running() || fs::read(file).map_err(|e| e.to_string())? != before {
        let _ = fs::remove_file(temp);
        return Err("其他应用已修改快捷方式，本次操作已取消".into());
    }
    fs::rename(temp, file).map_err(|e| e.to_string())
}
pub fn start(u: &Studio) -> Res<()> {
    if u.get_dirty() || u.get_timeline() || u.get_running() {
        return Err("请先保存更改并停止当前输出".into());
    }
    let file = path().ok_or("请先登录 Steam")?;
    let source = fs::read(&file)
        .map_err(|_| "无法读取 Steam 快捷方式，请确认已在库中添加「SteamInput Studio」")?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let (id, after) = update(&source, &exe)?;
    let uri = PathBuf::from(format!(
        "steam://rungameid/{}",
        ((id as u64) << 32) | (2 << 24)
    ));
    if source == after {
        desktop::launch(&uri)?;
        let _ = u.hide();
        return Ok(());
    }
    if catalog::active() != 0 {
        return Err("请先关闭通过 Steam 启动的游戏和应用，再更新快捷方式。".into());
    }
    if !desktop::ask(
        "是否更新 Steam 库中「SteamInput Studio」的快捷方式，让它启动本应用？\n\nSteam 将重启一次。本应用会先备份快捷方式，并保留原程序、快捷方式编号和游戏布局。",
    ) {
        return Ok(());
    }
    let steam = catalog::steam().ok_or("未检测到 Steam")?.join("steam.exe");
    desktop::launch_with(&steam, Some("-shutdown"))?;
    u.set_status("正在等待 Steam 退出，随后将自动更新快捷方式…".into());
    let weak = u.as_weak();
    let t = Instant::now();
    fn check(
        w: slint::Weak<Studio>,
        t: Instant,
        file: PathBuf,
        exe: PathBuf,
        steam: PathBuf,
        uri: PathBuf,
        id: u32,
    ) {
        let Some(u) = w.upgrade() else { return };
        if running() {
            if t.elapsed() > Duration::from_secs(55) {
                u.set_status("Steam 尚未完全退出，快捷方式未更改".into());
                u.set_busy(false);
                return;
            }
            slint::Timer::single_shot(Duration::from_millis(650), move || {
                check(w, t, file, exe, steam, uri, id)
            });
            return;
        }
        u.set_busy(false);
        match install(&file, &exe, id).and_then(|_| desktop::launch(&uri)) {
            Ok(()) => {
                u.set_status("Steam 快捷方式已更新".into());
                if !u.get_dirty() {
                    let _ = u.hide();
                }
            }
            Err(e) => {
                u.set_status(e.into());
                let _ = desktop::launch_with(&steam, Some("-silent"));
            }
        }
    }
    u.set_busy(true);
    slint::Timer::single_shot(Duration::from_secs(2), move || {
        check(weak, t, file, exe, steam, uri, id)
    });
    Ok(())
}
#[test]
fn preserve() {
    let data=b"\0shortcuts\0\00\0\x02appid\0\x2a\0\0\0\x01AppName\0SteamInput Studio\0\x01Exe\0old\0\x01StartDir\0abc\0\x01LaunchOptions\0xyz\0\x02LastPlayTime\0\x55\x66\0\0\x08\x08\x08";
    let (id, buf) = update(data, Path::new("C:/test/Studio.exe")).unwrap();
    assert_eq!(id, 42);
    assert_eq!(&buf[buf.len() - 20..], &data[data.len() - 20..]);
    assert_eq!(
        update(&buf, Path::new("C:/test/Studio.exe")).unwrap().1,
        buf
    );
    assert!(update(&data[..data.len() - 1], Path::new("C:/a.exe")).is_err());
}

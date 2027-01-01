//! Preserve the existing Steam shortcut identity and all unedited binary fields.
pub(crate) mod art;
mod registration;
mod status;
use crate::{catalog, desktop, root, ui::Studio};
pub use registration::{register_offline, setup};
use slint::ComponentHandle;
use std::{
    io::Write,
    ops::Range,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
type Res<T> = Result<T, String>;
pub const ENTRY_EXE: &str = "SISR Studio.exe";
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
const TITLES: &[&str] = &[
    "SISR Studio",
    "SISRStudio",
    "SISR-Studio",
    "SteamInput Studio",
    "SteamInputStudio",
    "Steam Input Studio Rust",
    "SteamInput Studio Rust",
    "Steam Input Studio",
    "steam-input-studio",
];
pub fn studio_title(title: &str) -> bool {
    TITLES.iter().any(|n| title.eq_ignore_ascii_case(n))
}
fn studio_executable(value: &[u8]) -> bool {
    let path = String::from_utf8_lossy(value);
    let Some(name) = Path::new(path.trim().trim_matches('"')).file_name() else {
        return false;
    };
    // Steam defaults to the executable stem when adding a non-Steam app.
    // Keep the old executable names in sync with the recognized titles.
    let file = Path::new(name);
    name.eq_ignore_ascii_case(ENTRY_EXE)
        || (file
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            && file
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(studio_title))
}
// The legacy lookup remains tolerant. Automatic registration has stricter
// requirements because appending needs a complete, unambiguous inventory.
#[derive(Default)]
struct Library {
    strict: bool,
    rows: std::collections::HashSet<u32>,
    ids: std::collections::HashSet<u32>,
    items: Vec<Slot>,
}
fn scan(s: &[u8], pos: &mut usize, depth: usize, lib: &mut Library) -> Res<()> {
    if depth > 12 {
        return Err("快捷方式嵌套太深".into());
    }
    let mut item = Slot::default();
    let mut keys = std::collections::HashSet::new();
    loop {
        let kind = *s.get(*pos).ok_or("快捷方式内容不完整")?;
        *pos += 1;
        if kind == 8 {
            break;
        }
        let key = String::from_utf8_lossy(token(s, pos)?).to_ascii_lowercase();
        let start = *pos;
        if lib.strict {
            match depth {
                0 => {
                    if kind != 0 || key != "shortcuts" || !keys.insert(key.clone()) {
                        return Err("Steam 快捷方式根节点异常".into());
                    }
                }
                1 => {
                    let index = key.parse::<u32>().map_err(|_| "快捷方式序号非数字")?;
                    if kind != 0
                        || key != index.to_string()
                        || !lib.rows.insert(index)
                        || lib.rows.len() > 65536
                    {
                        return Err("快捷方式序号异常或重复".into());
                    }
                }
                2 => {
                    if matches!(
                        key.as_str(),
                        "appid" | "appname" | "exe" | "startdir" | "launchoptions"
                    ) && (kind != if key == "appid" { 2 } else { 1 }
                        || !keys.insert(key.clone()))
                    {
                        return Err("快捷方式关键字段异常或重复".into());
                    }
                }
                _ => {}
            }
        }
        match kind {
            0 => scan(s, pos, depth + 1, lib)?,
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
                    item.app =
                        u32::from_le_bytes(data.try_into().map_err(|_| "无效的快捷方式编号")?)
                }
            }
            _ => return Err("不支持此 Steam 快捷方式格式".into()),
        }
    }
    if lib.strict {
        if depth == 0 && keys.is_empty() {
            return Err("Steam 快捷方式根节点缺失".into());
        }
        if depth == 2 {
            if item.app == 0
                || !lib.ids.insert(item.app)
                || item.title.is_empty()
                || !keys.contains("exe")
            {
                return Err("Steam 快捷方式编号冲突或缺少名称、程序".into());
            }
            lib.items.push(item);
        }
        return Ok(());
    }
    // Steam uses the executable stem as its default title for a manually re-added shortcut.
    // Only accept alternate names for this app's executable, never a similarly named game.
    if depth == 2
        && (item.title.eq_ignore_ascii_case("SteamInput Studio")
            || (studio_title(&item.title)
                && item
                    .fields
                    .iter()
                    .any(|(key, range)| key == "exe" && studio_executable(&s[range.clone()]))))
    {
        lib.items.push(item)
    }
    Ok(())
}
fn slot(s: &[u8]) -> Res<Slot> {
    let mut lib = Library::default();
    let mut pos = 0;
    scan(s, &mut pos, 0, &mut lib)?;
    let mut items = lib.items;
    if items.len() != 1 || items[0].app == 0 || pos != s.len() {
        return Err("请检查 Steam 库，确保仅保留一个 SISR Studio 快捷方式（可沿用旧名称）".into());
    }
    items.pop().ok_or_else(|| "未找到 SISR Studio 入口".into())
}
fn field<'a>(row: &Slot, source: &'a [u8], name: &str) -> Res<&'a str> {
    let mut fields = row.fields.iter().filter(|item| item.0 == name);
    let span = fields.next().ok_or("快捷方式缺少启动字段")?;
    if fields.next().is_some() {
        return Err("快捷方式字段重复".into());
    }
    let value = source.get(span.1.clone()).ok_or("快捷方式字段范围无效")?;
    std::str::from_utf8(value).map_err(|_| "入口字段不是有效文本".into())
}
fn unquote(raw: &str) -> Option<&str> {
    let text = raw.trim();
    let value = if let Some(open) = text.strip_prefix('"') {
        open.strip_suffix('"')?
    } else {
        text
    };
    (!value.contains(['"', '\0', '\r', '\n'])).then_some(value)
}
fn exe_value(raw: &str) -> Option<&str> {
    let text = unquote(raw)?;
    (!text.ends_with(['\\', '/']) && Path::new(text).is_absolute()).then_some(text)
}
fn equivalent(raw: &str, path: &Path) -> bool {
    exe_value(raw).is_some_and(|s| {
        s.replace('/', "\\")
            .eq_ignore_ascii_case(&path.to_string_lossy().replace('/', "\\"))
    })
}
fn same_directory(raw: &str, path: &Path) -> bool {
    unquote(raw).is_some_and(|s| {
        Path::new(s).is_absolute()
            && s.replace('/', "\\")
                .trim_end_matches('\\')
                .eq_ignore_ascii_case(
                    path.to_string_lossy()
                        .replace('/', "\\")
                        .trim_end_matches('\\'),
                )
    })
}

pub(crate) const OPTIONS: &str = "--engine --studio-relay";

// Runtime lookup only. Registration and edits still require one unambiguous
// entry across the whole library. Never pick a duplicate by order or title.
fn runtime_slot(source: &[u8], exe: &Path) -> Res<Slot> {
    let mut lib = Library::default();
    let mut pos = 0;
    scan(source, &mut pos, 0, &mut lib)?;
    if pos != source.len() || lib.items.is_empty() {
        return Err("未找到 SISR Studio 入口".into());
    }
    if lib.items.len() > 1 {
        // Reject duplicate IDs and malformed identity fields before choosing.
        let mut checked = Library { strict: true, ..Default::default() };
        let mut cursor = 0;
        scan(source, &mut cursor, 0, &mut checked)?;
        lib.items.retain(|row| field(row, source, "exe").is_ok_and(|s| equivalent(s, exe)));
    }
    if lib.items.len() != 1 || lib.items[0].app == 0 {
        return Err("请检查 Steam 库，确保仅保留一个 SISR Studio 快捷方式（可沿用旧名称）".into());
    }
    Ok(lib.items.remove(0))
}

fn launch_id(source: &[u8], exe: &Path) -> Res<u32> {
    let info = runtime_slot(source, exe)?;
    if !equivalent(field(&info, source, "exe")?, exe)
        || !matches!(field(&info, source, "launchoptions")?.trim(), "" | OPTIONS)
    {
        return Err("请先在界面更新 Steam 快捷方式".into());
    }
    Ok(info.app)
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
    if equivalent(field(&info, s, "exe")?, exe)
        && same_directory(field(&info, s, "startdir")?, Path::new(folder))
        && field(&info, s, "launchoptions")?.trim() == OPTIONS
    {
        return Ok((info.app, next));
    }
    for (key, range) in info.fields.into_iter().rev() {
        let value = match key.as_str() {
            "exe" => format!("\"{}\"", exe.display()),
            "startdir" => format!("{}\\", folder.trim_end_matches('\\')),
            _ => OPTIONS.to_owned(),
        };
        next.splice(range, value.bytes());
    }
    let check = slot(&next)?;
    // Steam's layout directory is keyed by the exact shortcut title. Keeping
    // AppID alone would lose the link to layouts under a previous product name.
    if check.app != info.app || check.title != info.title {
        return Err("Steam 快捷方式编号或名称校验失败".into());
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
pub fn identity() -> Option<(u32, String)> {
    let bytes = registration::read_library(path()?).ok()?;
    let item = runtime_slot(&bytes, &std::env::current_exe().ok()?).ok()?;
    Some((item.app, item.title.to_ascii_lowercase()))
}
pub fn id() -> Option<u32> {
    identity().map(|s| s.0)
}
// Keep the historical fallback stable when Steam temporarily locks shortcuts.vdf.
// A readable shortcut always uses its actual title, including "SISR Studio".
pub const DEFAULT_FOLDER: &str = "sisrstudio";
pub fn layout_folder() -> String {
    identity()
        .map(|s| s.1)
        .unwrap_or_else(|| DEFAULT_FOLDER.into())
}
pub fn verify() -> Res<String> {
    let s = registration::read_library(path().ok_or("Steam 未登录")?).map_err(|e| e.to_string())?;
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
            present = Process32NextW(h, &mut p) != 0;
            if !present && std::io::Error::last_os_error().raw_os_error() != Some(18) {
                // Only ERROR_NO_MORE_FILES establishes that the scan completed.
                result = true;
            }
        }
        close_snapshot(h as *mut _);
        result
    }
}
fn install(file: &Path, exe: &Path, expected: &(u32, String)) -> Res<()> {
    registration::update_existing(file, exe, expected)
}

// The Steam client takes the 64-bit game ID for non-Steam shortcuts.
// Live Input and VDF selection still use the 32-bit app ID.
pub(crate) fn launch_uri(id: u32) -> String {
    let game_id = (u64::from(id) << 32) | (2 << 24);
    format!("steam://rungameid/{game_id}")
}

#[test]
fn shortcut_launch_uri_preserves_high_bit_and_shortcut_marker() {
    assert_eq!(launch_uri(0x8000_0000), "steam://rungameid/9223372036888330240");
}

pub fn start(u: &Studio) -> Res<()> {
    if u.get_dirty() || u.get_timeline() || u.get_running() {
        return Err("请先保存更改并停止当前输出".into());
    }
    let file = path().ok_or("请先登录 Steam")?;
    let source = registration::read_library(&file)
        .map_err(|_| "无法读取 Steam 快捷方式，请确认库中已有 SISR Studio 或旧版入口")?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if slot(&source).is_err() && let Ok(id) = launch_id(&source, &exe) {
        desktop::launch(&PathBuf::from(launch_uri(id)))?;
        let _ = u.hide();
        return Ok(());
    }
    let (id, after) = update(&source, &exe)?;
    let uri = PathBuf::from(launch_uri(id));
    if source == after {
        let _ = art::install();
        desktop::launch(&uri)?;
        let _ = u.hide();
        return Ok(());
    }
    if catalog::active() != 0 {
        return Err("请先关闭通过 Steam 启动的游戏和应用，再更新快捷方式。".into());
    }
    let title = slot(&source)?.title;
    if !desktop::ask(&format!(
        "是否将 Steam 库中的「{title}」指向当前 SISR Studio？\n\nSteam 将重启一次。本应用会先备份快捷方式，再更新目标、工作目录和启动参数，保留原名称、编号和布局目录。"
    )) {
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
        expected: (u32, String),
    ) {
        let Some(u) = w.upgrade() else { return };
        if running() {
            if t.elapsed() > Duration::from_secs(55) {
                u.set_status("Steam 尚未完全退出，快捷方式未更改".into());
                u.set_busy(false);
                return;
            }
            slint::Timer::single_shot(Duration::from_millis(650), move || {
                check(w, t, file, exe, steam, uri, expected)
            });
            return;
        }
        u.set_busy(false);
        match install(&file, &exe, &expected).and_then(|_| {
            let _ = art::install_at(&file, &exe);
            desktop::launch(&uri)
        }) {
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
        check(weak, t, file, exe, steam, uri, (id, title))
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

#[test]
fn recognize_manually_added_shortcut_and_reject_ambiguous_entries() {
    let entry=b"\x02appid\0\x2a\0\0\0\x01AppName\0SteamInputStudio\0\x01Exe\0\"C:\\App\\SteamInputStudio.exe\"\0\x01StartDir\0abc\0\x01LaunchOptions\0\0\x08";
    let single = [b"\0shortcuts\0\00\0".as_slice(), entry, b"\x08\x08"].concat();
    let item = slot(&single).unwrap();
    assert_eq!((item.app, item.title.as_str()), (42, "SteamInputStudio"));
    let (_, updated) = update(&single, Path::new("C:/App/SteamInputStudio.exe")).unwrap();
    assert_eq!(slot(&updated).unwrap().title, item.title);
    let other = String::from_utf8(single.clone())
        .unwrap()
        .replace("SteamInputStudio.exe", "other.exe");
    assert!(slot(other.as_bytes()).is_err());
    let two = [
        b"\0shortcuts\0\00\0".as_slice(),
        entry,
        b"\x001\0",
        entry,
        b"\x08\x08",
    ]
    .concat();
    assert!(slot(&two).is_err());
}

#[cfg(test)]
mod branding_tests {
    use super::*;

    fn shortcuts(rows: &[(&str, &str)]) -> Vec<u8> {
        let mut data = b"\0shortcuts\0".to_vec();
        for (index, (title, exe)) in rows.iter().enumerate() {
            data.extend_from_slice(format!("\0{index}\0\x02appid\0").as_bytes());
            data.extend_from_slice(&(0xf1234567u32 + index as u32).to_le_bytes());
            data.extend_from_slice(
                format!("\x01AppName\0{title}\0\x01Exe\0\"C:/Old/{exe}\"\0").as_bytes(),
            );
            data.extend_from_slice(b"\x01StartDir\0C:/Old\0\x01LaunchOptions\0\0");
            data.extend_from_slice(b"\x01icon\0custom.ico\0\x00tags\0\x010\0tools\0\x08\x08");
        }
        data.extend_from_slice(b"\x08\x08");
        data
    }

    #[test]
    fn duplicate_titles_select_only_the_current_binary_without_redirecting_updates() {
        let a = ("SISR Studio", "a/SISR Studio.exe");
        let b = ("SISR Studio", "b/SISR Studio.exe");
        let exe = Path::new("C:/Old/B/SISR Studio.exe");
        let data = shortcuts(&[a,b]);
        assert_eq!(launch_id(&data,exe).unwrap(),0xf1234568);
        assert_eq!(launch_id(&shortcuts(&[b,a]),exe).unwrap(),0xf1234567);
        assert!(update(&data,exe).is_err());
        assert!(runtime_slot(&shortcuts(&[b,b]),exe).is_err());
        assert!(runtime_slot(&data,Path::new("C:/Other/SISR Studio.exe")).is_err());
    }

    #[test]
    fn upgrade_keeps_original_appid_and_layout_directory_for_every_title() {
        let exe = Path::new("C:/New Folder").join(ENTRY_EXE);
        assert_eq!(ENTRY_EXE, "SISR Studio.exe");
        assert_eq!(DEFAULT_FOLDER, "sisrstudio");
        for (title, old) in [
            ("SISR Studio", "SISR Studio.exe"),
            ("SISR Studio", "SISRStudio.exe"),
            ("SISR Studio", "SteamInputStudio.exe"),
            ("SISRStudio", "SISRStudio.exe"),
            ("sisr-studio", "SISR-Studio.exe"),
            ("SteamInput Studio", "SteamInputStudio.exe"),
            ("SteamInputStudio", "SteamInputStudio.exe"),
            ("Steam Input Studio Rust", "steam-input-studio.exe"),
            ("Steam Input Studio Rust", "Steam Input Studio Rust.exe"),
            ("SteamInput Studio Rust", "SteamInputStudio.exe"),
            ("SteamInput Studio Rust", "SteamInput Studio Rust.exe"),
            ("Steam Input Studio", "SteamInputStudio.exe"),
            ("Steam Input Studio", "Steam Input Studio.exe"),
            ("steam-input-studio", "steam-input-studio.exe"),
        ] {
            let original = shortcuts(&[(title, old)]);
            let (id, updated) = update(&original, &exe).unwrap();
            let item = slot(&updated).unwrap();
            assert_eq!(id, 0xf1234567);
            assert_eq!(item.app, id);
            assert_eq!(item.title, title);
            let text = String::from_utf8_lossy(&updated);
            assert!(text.contains(&format!("\"{}\"", exe.display())));
            assert!(text.contains("--engine --studio-relay"));
            assert!(text.contains("custom.ico\0\x00tags\0\x010\0tools\0"));
            assert_eq!(update(&updated, &exe).unwrap().1, updated);
        }
    }

    #[test]
    fn official_entry_recognition_checks_the_whole_file_name() {
        assert!(studio_executable(br#""C:/Studio/SISR STUDIO.EXE""#));
        for name in [
            "SISR Studio",
            "SISR Studio.dll",
            "SISR Studio.exe.bak",
            "SISR Studio Demo.exe",
        ] {
            assert!(!studio_executable(name.as_bytes()));
        }
    }

    #[test]
    fn mixed_old_and_new_shortcuts_are_ambiguous_and_unrelated_games_are_ignored() {
        let old = ("SteamInputStudio", "SteamInputStudio.exe");
        let new = ("SISR Studio", ENTRY_EXE);
        assert!(slot(&shortcuts(&[old, new])).is_err());
        let other = ("SISR Studio", "SomeGame.exe");
        assert!(slot(&shortcuts(&[other])).is_err());
        assert!(slot(&shortcuts(&[("SISR Studio Demo", "SISRStudio.exe")])).is_err());
        let source = shortcuts(&[other, new]);
        let (id, updated) = update(&source, &Path::new("C:/New").join(ENTRY_EXE)).unwrap();
        assert_eq!(id, 0xf1234568);
        let first = shortcuts(&[other]).len() - 2;
        assert_eq!(source[..first], updated[..first]);
    }
}

pub(crate) fn registered_id() -> Res<u32> {
    let source =
        registration::read_library(path().ok_or("请先登录 Steam")?).map_err(|e| e.to_string())?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    launch_id(&source, &exe)
}

// Only forward an ordinary desktop launch to this exact, configured entry.
// Explicit relay arguments prevent another handoff even if Steam loses its environment.
pub(crate) fn forward_to_steam() -> Res<()> {
    if !running() || catalog::active() != 0 {
        return Err("Steam 未空闲".into());
    }
    let source = registration::read_library(path().ok_or("请先登录 Steam")?).map_err(|e| e.to_string())?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let id = launch_id(&source, &exe)?;
    if field(&runtime_slot(&source, &exe)?, &source, "launchoptions")?.trim() != OPTIONS {
        return Err("请先在界面更新 Steam 快捷方式".into());
    }
    desktop::launch(&PathBuf::from(launch_uri(id)))
}

pub(crate) fn launch_registered() -> Res<u32> {
    let id = registered_id()?;
    desktop::launch(&PathBuf::from(launch_uri(id)))?;
    Ok(id)
}

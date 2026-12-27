//! Prepare and verify binary KeyValues without rewriting unknown properties.
use super::super::{
    ENTRY_EXE, Library, OPTIONS, Res, Slot, equivalent, exe_value, field, same_directory, scan,
    studio_executable, studio_title, unquote, update,
};
use std::path::Path;

const EMPTY: &[u8] = b"\0shortcuts\0\x08\x08";
pub(super) const NAME: &str = "SISR Studio";

pub(super) const MAX_BYTES: u64 = 16 * 1024 * 1024;

pub(super) struct Plan {
    pub after: Vec<u8>,
    pub ids: Vec<u32>,
    pub app: u32,
    pub title: String,
    pub old_exe: Option<String>,
    pub old_start: String,
    pub old_args: String,
}

pub(super) fn validate_library(source: &[u8]) -> Res<()> {
    inventory(source).map(|_| ())
}
fn inventory(source: &[u8]) -> Res<Library> {
    if source.len() as u64 > MAX_BYTES {
        return Err("Steam 快捷方式文件过大".into());
    }
    let mut lib = Library {
        strict: true,
        ..Default::default()
    };
    let mut pos = 0;
    scan(source, &mut pos, 0, &mut lib)?;
    if pos != source.len() || !source.ends_with(&[8, 8]) || lib.items.len() != lib.rows.len() {
        return Err("Steam 快捷方式格式无法确认".into());
    }
    Ok(lib)
}
fn find<'a>(lib: &'a Library, data: &[u8], exe: &Path) -> Res<Option<&'a Slot>> {
    let mut found = None;
    for row in &lib.items {
        let span = row
            .fields
            .iter()
            .find(|v| v.0 == "exe")
            .ok_or("缺少程序路径")?;
        let value = &data[span.1.clone()];
        let official = studio_title(&row.title);
        let same = std::str::from_utf8(value)
            .ok()
            .is_some_and(|s| equivalent(s, exe));
        if !official && !same && !studio_executable(value) {
            continue;
        }
        if !official || !studio_executable(value) || found.is_some() || row.app < 0x80000000 {
            return Err("库内有重名、更名或多个 Studio 入口，未覆盖".into());
        }
        if exe_value(field(row, data, "exe")?).is_none() {
            return Err("旧入口的程序路径不明确".into());
        }
        found = Some(row);
    }
    Ok(found)
}
fn kv(buf: &mut Vec<u8>, ty: u8, key: &str) {
    buf.push(ty);
    buf.extend_from_slice(key.as_bytes());
    buf.push(0);
}
fn string(buf: &mut Vec<u8>, key: &str, text: &str) {
    kv(buf, 1, key);
    buf.extend_from_slice(text.as_bytes());
    buf.push(0);
}
fn number(buf: &mut Vec<u8>, key: &str, n: u32) {
    kv(buf, 2, key);
    buf.extend_from_slice(&n.to_le_bytes());
}
fn append(data: &[u8], lib: &Library, exe: &Path) -> Res<Plan> {
    let target = format!("\"{}\"", exe.display());
    let folder = exe.parent().ok_or("无程序目录")?;
    let index = match lib.rows.iter().max() {
        Some(n) => n.checked_add(1).ok_or("Steam 快捷方式序号已满")?,
        None => 0,
    };
    let id = crc32fast::hash(format!("{target}{NAME}").as_bytes()) | 0x80000000;
    if lib.ids.contains(&id) {
        return Err("Steam 快捷方式编号与已有游戏冲突".into());
    }
    let mut out = data[..data.len() - 2].to_vec();
    kv(&mut out, 0, &index.to_string());
    number(&mut out, "appid", id);
    string(&mut out, "AppName", NAME);
    string(&mut out, "Exe", &target);
    string(
        &mut out,
        "StartDir",
        &format!("{}\\", folder.display().to_string().trim_end_matches('\\')),
    );
    string(&mut out, "icon", "");
    string(&mut out, "ShortcutPath", "");
    string(&mut out, "LaunchOptions", OPTIONS);
    for (key, n) in [
        ("IsHidden", 0),
        ("AllowDesktopConfig", 1),
        ("AllowOverlay", 1),
        ("OpenVR", 0),
        ("Devkit", 0),
    ] {
        number(&mut out, key, n);
    }
    string(&mut out, "DevkitGameID", "");
    number(&mut out, "DevkitOverrideAppID", 0);
    number(&mut out, "LastPlayTime", 0);
    string(&mut out, "FlatpakAppID", "");
    kv(&mut out, 0, "tags");
    out.extend_from_slice(&[8, 8, 8, 8]);
    Ok(Plan {
        ids: lib.ids.iter().copied().collect(),
        app: id,
        after: out,
        title: NAME.into(),
        old_exe: None,
        old_start: String::new(),
        old_args: String::new(),
    })
}

pub(super) fn verify(data: &[u8], exe: &Path, app: u32, title: &str) -> Res<()> {
    let lib = inventory(data)?;
    let row = find(&lib, data, exe)?.ok_or("未找到已登记的快捷方式")?;
    if row.app != app
        || row.title != title
        || !equivalent(field(row, data, "exe")?, exe)
        || !same_directory(
            field(row, data, "startdir")?,
            exe.parent().ok_or("无程序目录")?,
        )
        || field(row, data, "launchoptions")?.trim() != OPTIONS
    {
        return Err("Steam 入口编号、名称、程序路径或启动参数未通过核对".into());
    }
    Ok(())
}

pub(super) fn plan(old: Option<&[u8]>, exe: &Path) -> Res<Plan> {
    if !exe.is_absolute()
        || !exe
            .file_name()
            .is_some_and(|v| v.eq_ignore_ascii_case(ENTRY_EXE))
        || exe
            .to_str()
            .is_none_or(|s| s.contains(['\0', '"', '\n', '\r']))
    {
        return Err("请用正式的 SISR Studio.exe 添加入口".into());
    }
    let data = old.unwrap_or(EMPTY);
    let lib = inventory(data)?;
    let next = if let Some(row) = find(&lib, data, exe)? {
        let args = field(row, data, "launchoptions")?;
        if !matches!(args.trim(), "" | "--engine" | OPTIONS) {
            return Err("已有入口带自定义启动参数，未覆盖".into());
        }
        let prior = field(row, data, "exe")?;
        let old_folder = exe_value(prior)
            .and_then(|s| Path::new(s).parent())
            .ok_or("原程序路径无效")?;
        let start = field(row, data, "startdir")?;
        if unquote(start) != Some("")
            && !same_directory(start, old_folder)
            && !same_directory(start, exe.parent().ok_or("安装目录无效")?)
        {
            return Err("已有入口使用自定义工作目录，未覆盖".into());
        }
        let (_, after) = update(data, exe)?;
        Plan {
            ids: lib.ids.iter().copied().collect(),
            app: row.app,
            title: row.title.clone(),
            after,
            old_exe: Some(prior.into()),
            old_start: start.into(),
            old_args: args.into(),
        }
    } else {
        append(data, &lib, exe)?
    };
    verify(&next.after, exe, next.app, &next.title)?;
    Ok(next)
}

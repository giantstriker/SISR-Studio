//! Frontend only. Never localize a command, a profile, or a stored setting.
//! The Slint view retains canonical labels for hit testing and editor logic.
mod pack;
use crate::ui::Studio;
use pack::Pack;
use std::{
    cell::RefCell,
    collections::HashMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::OnceLock,
};
const ZH: &str = "zh-CN";
const EN: &str = "en-US";
const AUTO: &str = "system";
const KEY: &str = "UILanguage";

fn english() -> &'static Pack {
    static BUILTIN: OnceLock<Pack> = OnceLock::new();
    BUILTIN
        .get_or_init(|| Pack::parse(pack::ENGLISH, None).expect("validated built-in UI dictionary"))
}

fn system_language() -> String {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
        fn LCIDToLocaleName(id: u32, name: *mut u16, count: i32, flags: u32) -> i32;
    }
    let mut name = [0u16; 85];
    // The thread's formatting locale can differ from the Windows display language.
    let id = unsafe { GetUserDefaultUILanguage() };
    let n = unsafe { LCIDToLocaleName(id.into(), name.as_mut_ptr(), name.len() as i32, 0) };
    if n > 1 && n <= name.len() as i32 {
        String::from_utf16_lossy(&name[..n as usize - 1])
    } else if id & 0x3ff == 4 {
        ZH.into()
    } else {
        EN.into()
    }
}

fn folder(smoke: bool) -> PathBuf {
    let dir = crate::root();
    // Keep a writable portable copy self-contained. The installed edition has
    // a predictable per-user directory, including when launched elevated.
    if !smoke
        && (crate::editor_files::root() != dir
            || ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"]
                .into_iter()
                .filter_map(std::env::var_os)
                .any(|p| dir.starts_with(PathBuf::from(p))))
        && let Some(local) = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    {
        return local.join("SISR Studio/Languages");
    }
    dir.join("Languages")
}

#[derive(Clone)]
struct Choice {
    id: String,
    name: String,
    path: Option<PathBuf>,
}
fn choices(dir: &Path) -> Vec<Choice> {
    let mut values = vec![
        Choice {
            id: AUTO.into(),
            name: "跟随系统".into(),
            path: None,
        },
        Choice {
            id: ZH.into(),
            name: "简体中文".into(),
            path: None,
        },
        Choice {
            id: EN.into(),
            name: "English".into(),
            path: None,
        },
    ];
    let Ok(files) = fs::read_dir(dir) else {
        return values;
    };
    let mut files = files
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name().and_then(|f| f.to_str()).is_some_and(|n| {
                let n = n.to_ascii_lowercase();
                n.ends_with(".json") && !n.ends_with(".example.json")
            })
        })
        .take(128)
        .collect::<Vec<_>>();
    files.sort();
    for file in files {
        let Some(p) = Pack::read(&file, english()) else {
            continue;
        };
        if values.iter().any(|c| c.id.eq_ignore_ascii_case(&p.id)) {
            continue;
        }
        values.push(Choice {
            id: p.id,
            name: p.name,
            path: Some(file),
        });
    }
    values
}

fn resolve(list: &[Choice], requested: &str, system: &str) -> usize {
    let exact = |s: &str| {
        list.iter()
            .position(|c| c.id.eq_ignore_ascii_case(s))
            .filter(|&i| i != 0)
    };
    if let Some(n) = exact(requested).or_else(|| exact(system)) {
        return n;
    }
    let base = system.split(['-', '_']).next().unwrap_or("");
    if base.eq_ignore_ascii_case("zh") {
        1
    } else {
        exact(base).unwrap_or(2)
    }
}

#[derive(Default)]
struct Language {
    list: Vec<Choice>,
    selected: usize,
    active: usize,
    system: String,
    custom: Option<Pack>,
    dir: PathBuf,
    cache: HashMap<String, String>,
    smoke: bool,
    audit: Option<std::collections::BTreeSet<String>>,
}

impl Language {
    fn select(&mut self, key: &str) -> Result<(), String> {
        let n = resolve(&self.list, key, &self.system);
        let custom = if let Some(path) = &self.list[n].path {
            Some(
                Pack::read(path, english())
                    .filter(|p| p.id == self.list[n].id)
                    .ok_or("语言包已更改或无法读取，请重新打开列表")?,
            )
        } else {
            None
        };
        self.custom = custom;
        self.active = n;
        self.selected = self
            .list
            .iter()
            .position(|c| c.id.eq_ignore_ascii_case(key))
            .unwrap_or(0);
        self.cache.clear();
        Ok(())
    }

    fn render(&self, s: &str, depth: u8) -> String {
        if self.active <= 1 || depth > 6 || s.is_empty() || s.len() > 8192 {
            return s.into();
        }
        let clean = s.trim();
        if clean.is_empty() {
            return s.into();
        }
        if clean.len() != s.len() {
            let i = s.len() - s.trim_start().len();
            return format!(
                "{}{}{}",
                &s[..i],
                self.render(clean, depth + 1),
                &s[i + clean.len()..]
            );
        }
        if s.get(s.len().saturating_sub(4)..)
            .is_some_and(|v| v.eq_ignore_ascii_case(".vdf"))
            && !s.contains(['·', '，', ' '])
        {
            return s.into();
        }
        if s.is_ascii() && self.custom.is_none() {
            return s.into();
        }
        let arg = |v: &str| {
            if (s.starts_with("操作集 · ")
                || s.starts_with("操作集  · ")
                || s.starts_with("切换到「")
                || s.starts_with("删除「"))
                && v != "默认操作集"
            {
                return v.to_owned();
            }
            // Filenames and paths are data. Template fields are never fed back
            // into the template parser or interpreted as action identifiers.
            if v.contains('\\')
                || (v.contains('/') && !v.contains(" / "))
                || v.get(v.len().saturating_sub(4)..)
                    .is_some_and(|s| s.eq_ignore_ascii_case(".vdf"))
            {
                v.into()
            } else {
                self.render(v, depth + 1)
            }
        };
        if let Some(p) = &self.custom {
            if let Some(v) = p.lookup(s, arg) {
                return v;
            }
        }
        if self.custom.as_ref().is_none_or(|p| p.english_fallback)
            && let Some(v) = english().lookup(s, arg)
        {
            return v;
        }
        // Prefer whole labels, including their decorations, over fragments.
        for prefix in ["✓ ", "PS ", "NS ", "Xbox "] {
            if let Some(tail) = s.strip_prefix(prefix)
                && !tail.is_ascii()
            {
                return format!("{prefix}{}", self.render(tail, depth + 1));
            }
        }
        for suffix in [" ▼", " ↑", " ↓"] {
            if let Some(caption) = s.strip_suffix(suffix) {
                return format!("{}{suffix}", self.render(caption, depth + 1));
            }
        }
        for sep in [
            "\n", "  ·  ", " · ", "  /  ", " / ", "  |  ", " → ", "  ", " + ", "、",
        ] {
            if s.contains(sep) {
                let parts = s
                    .split(sep)
                    .map(|v| self.render(v, depth + 1))
                    .collect::<Vec<_>>();
                return parts.join(if sep == "、" { ", " } else { sep });
            }
        }
        s.into()
    }

    fn translate(&mut self, s: &str) -> String {
        if let Some(v) = self.cache.get(s) {
            return v.clone();
        }
        let out = self.render(s, 0);
        if self.active == 2
            && let Some(log) = self.audit.as_mut()
            && log.len() < 12000
            && !s.is_empty()
        {
            log.insert(format!("{s}\t{out}"));
        }
        if self.active > 1 && s.len() < 1024 && !s.is_ascii() {
            if self.cache.len() >= 3072 {
                self.cache.clear()
            }
            self.cache.insert(s.into(), out.clone());
        }
        out
    }
}

thread_local! {
    static UI:RefCell<Language>=RefCell::new(Language::default());
}
pub fn tr(s: &str) -> String {
    UI.with_borrow_mut(|l| l.translate(s))
}
pub fn wide(s: &str) -> Vec<u16> {
    tr(s).encode_utf16().chain([0]).collect()
}
pub fn install(w: &Studio, prefs: &serde_json::Value, smoke: bool) {
    let dir = folder(smoke);
    let key = if smoke {
        std::env::var("SISR_QA_LANGUAGE").unwrap_or_else(|_| ZH.into())
    } else {
        prefs[KEY].as_str().unwrap_or(AUTO).to_owned()
    };
    let mut l = Language {
        list: choices(&dir),
        dir,
        system: system_language(),
        smoke,
        audit: (smoke && std::env::var_os("SISR_QA_STRINGS").is_some()).then(Default::default),
        ..Language::default()
    };
    if l.select(&key).is_err() {
        let _ = l.select(if l.system.to_ascii_lowercase().starts_with("zh") {
            ZH
        } else {
            EN
        });
    }
    UI.replace(l);
    w.on_localized(|s, _| tr(s.as_str()).into());
    refresh(w);
}

fn refresh(w: &Studio) {
    let enabled = UI.with_borrow(|l| l.active > 1);
    w.set_language_revision(if enabled {
        w.get_language_revision().wrapping_add(1).max(1)
    } else {
        0
    });
}

pub fn set_title(s: &str) -> String {
    if s == "默认操作集" {
        tr(s)
    } else {
        s.into()
    }
}

pub fn label() -> String {
    UI.with_borrow(|l| {
        l.list
            .get(l.selected)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "跟随系统".into())
    })
}

pub fn reload(w: &Studio) {
    UI.with_borrow_mut(|l| {
        let key = l
            .list
            .get(l.selected)
            .map(|c| c.id.clone())
            .unwrap_or_else(|| AUTO.into());
        l.list = choices(&l.dir);
        if l.select(&key).is_err() {
            let _ = l.select(EN);
        }
    });
    refresh(w);
}

pub fn count() -> i32 {
    UI.with_borrow(|l| l.list.len() as i32)
}
pub fn menu() -> Vec<(String, String)> {
    UI.with_borrow(|l| {
        l.list
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let name = if i == 0 {
                    l.render(&c.name, 0)
                } else {
                    c.name.clone()
                };
                (
                    format!("{} {name}", if i == l.selected { "●" } else { "  " }),
                    format!("uilang:{}", c.id),
                )
            })
            .collect()
    })
}

pub fn select(w: &Studio, key: &str) -> Result<(), String> {
    let smoke = UI.with_borrow_mut(|l| -> Result<bool, String> {
        if !l.list.iter().any(|c| c.id == key) {
            return Err("语言包不可用".into());
        }
        l.select(key)?;
        Ok(l.smoke)
    })?;
    refresh(w);
    if !smoke {
        crate::desktop::update_setting(&crate::root().join("Data"), KEY, key.into())
            .map_err(|e| format!("本次选择已生效，但未能保存偏好 · {e}"))?;
    }
    Ok(())
}
pub fn prepare_folder() -> Result<PathBuf, String> {
    let dir = UI.with_borrow(|l| l.dir.clone());
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join("en-US.example.json");
    match fs::File::create_new(file) {
        Ok(mut f) => f
            .write_all(pack::ENGLISH.as_bytes())
            .map_err(|e| e.to_string())?,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.to_string()),
    }
    Ok(dir)
}

pub fn auditing_english() -> bool {
    UI.with_borrow(|l| l.active == 2 && l.audit.is_some())
}

pub fn finish_audit() {
    if let Some(log) = UI.with_borrow_mut(|l| l.audit.take()) {
        let _ = fs::write(
            crate::root().join("qa-ui-strings.json"),
            serde_json::to_vec(&log).unwrap_or_default(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn user_choice_wins_over_windows_and_invalid_packs_are_ignored() {
        let dir = std::env::temp_dir().join(format!(
            "studio-lang-{}-{}",
            std::process::id(),
            crate::version()
        ));
        fs::create_dir(&dir).unwrap();
        let custom = r#"{"schema":1,"id":"fr-FR","name":"Français","fallback":"en-US","strings":{"应用设置":"Préférences"}}"#;
        fs::write(dir.join("a.JSON"), format!("\u{feff}{custom}")).unwrap();
        fs::write(dir.join("b.json"), custom).unwrap();
        fs::write(dir.join("invalid.json"), "bad").unwrap();
        fs::write(dir.join("built-in.json"), custom.replace("fr-FR", "en-us")).unwrap();
        fs::write(
            dir.join("ignored.example.json"),
            custom.replace("fr-FR", "fr-CA"),
        )
        .unwrap();
        let list = choices(&dir);
        assert_eq!(list.len(), 4);
        for (choice, system, index) in [
            (AUTO, "zh-TW", 1),
            (AUTO, "zh-Hans", 1),
            (AUTO, "en-GB", 2),
            (AUTO, "ja-JP", 2),
            (EN, "zh-CN", 2),
            (ZH, "en-US", 1),
            ("unknown", "zh-CN", 1),
            (AUTO, "fr-fr", 3),
        ] {
            assert_eq!(resolve(&list, choice, system), index);
        }
        let mut l = Language {
            list,
            system: "en-US".into(),
            ..Default::default()
        };
        l.select("fr-FR").unwrap();
        assert_eq!(l.translate("应用设置"), "Préférences");
        assert_eq!(l.translate("  保存设置"), "  Save");
        assert_eq!(l.translate("已识别 102 个布局文件"), "102 layouts found");
        assert_eq!(l.translate("手柄.vdf"), "手柄.vdf");
        l.select(ZH).unwrap();
        assert_eq!(l.translate("应用设置"), "应用设置");
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn captions_keep_names_and_translate_nested_controls() {
        let l = Language {
            active: 2,
            ..Default::default()
        };
        assert_eq!(
            l.render("切换操作集  ·  选择目标   ▼", 0),
            "Switch action set  ·  Select target  ▼"
        );
        assert_eq!(
            l.render("组合键修饰键  ·  LB / L1   ▼", 0),
            "Chord modifier  ·  LB / L1  ▼"
        );
        assert_eq!(l.render("手柄 × + 重置视角 ↑", 0), "Pad × + Reset view ↑");
        assert_eq!(l.render("操作集 · 应用设置  ▼", 0), "Set · 应用设置  ▼");
        assert_eq!(l.render("背键 / 侧键", 0), "Rear / Side");
    }

    #[test]
    fn ui_preference_survives_settings_updates_without_translating_profile_data() {
        let dir = std::env::temp_dir().join(format!(
            "studio-pref-{}-{}",
            std::process::id(),
            crate::version()
        ));
        crate::desktop::update_setting(&dir, "Profile", "应用设置.vdf".into()).unwrap();
        crate::desktop::update_setting(&dir, KEY, EN.into()).unwrap();
        crate::desktop::update_setting(&dir, "LiveSync", true.into()).unwrap();
        let value: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.join("settings.json")).unwrap()).unwrap();
        assert_eq!(value[KEY], EN);
        assert_eq!(value["Profile"], "应用设置.vdf");
        fs::remove_dir_all(dir).unwrap();
    }
}

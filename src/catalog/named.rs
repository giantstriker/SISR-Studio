//! Explicit template creation. Merely opening a game never creates a VDF.
use super::{is_link, require_mapping, target};
use crate::{Editor, profile::Profile, vdf};
use std::path::Path;

pub(super) fn stem(name: &str) -> Result<&str, String> {
    let name = name.trim();
    let s = match name.rsplit_once('.') {
        Some((s, ext)) if ext.eq_ignore_ascii_case("vdf") => s,
        _ => name,
    };
    let base = s
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let reserved = matches!(
        base.as_str(),
        "CON" | "AUX" | "PRN" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        base.strip_prefix(prefix).is_some_and(|n| {
            matches!(
                n,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    });
    if s.is_empty()
        || super::is_internal_stem(s)
        || s.ends_with([' ', '.'])
        || reserved
        || s.chars().any(char::is_control)
        || s.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|'])
        || s.encode_utf16().count() > 251
    {
        return Err("请输入有效的布局名称，不能使用路径、保留名或文件名禁用字符。".into());
    }
    Ok(s)
}

pub(super) fn customize(template: &str, name: &str, out: &Path) -> Result<String, String> {
    let root = vdf::read(template)?;
    let folder = out
        .parent()
        .and_then(Path::file_name)
        .and_then(|s| s.to_str())
        .ok_or("无效的布局目录")?;
    let url = if name.eq_ignore_ascii_case(root.text("controller_type")) {
        format!("autosave://{}", out.to_str().ok_or("无效的布局目录")?)
    } else {
        format!("usercloud://{folder}/{name}")
    };
    // Root-level metadata only. Localization titles, actions, nested URLs,
    // duplicate keys and unknown commands stay byte-for-byte intact.
    let mut text = template.to_owned();
    let mut extra = String::new();
    for (key, value) in [("title", name), ("url", url.as_str())] {
        if root.get(key).is_none() {
            extra.push_str(&format!("\n\t\"{key}\"\t{}", vdf::quote(value)));
        }
    }
    for item in root.children.iter().rev() {
        let value = if item.name.eq_ignore_ascii_case("title") {
            name
        } else if item.name.eq_ignore_ascii_case("url") {
            &url
        } else {
            continue;
        };
        if item.value.is_none() {
            return Err("模板中的布局标题或链接不是文本。".into());
        }
        text.replace_range(item.span.clone(), &vdf::quote(value));
    }
    if !extra.is_empty() {
        extra.push('\n');
        text.insert_str(root.span.start + 1, &extra);
    }
    require_mapping(&Profile::parse(text.clone())?)?;
    Ok(text)
}

const DEFAULT_GAMEPAD_VDF: &str = include_str!("../../templates/gamepad.vdf");

pub fn create_named(
    game: bool,
    name: &str,
    template: &str,
    mode: i32,
) -> Result<(Editor, bool), String> {
    let dir = target(game).ok_or("请先登录 Steam 并选择映射目标")?;
    create_in(&dir, name, template, mode, || {
        target(game).as_ref() == Some(&dir)
    })
}

/// In Steam Game Mode, automatically creates a named `controller.vdf` in the
/// active game's layout directory when the game has no named VDF yet, adapting
/// `controller_type` for all three controller families (Xbox / PS / NS).
pub fn ensure_default_game_vdf(mode: i32) -> Result<(Editor, bool), String> {
    let dir = target(true).ok_or("请先启动需要映射的 Steam 游戏")?;
    ensure_default_game_vdf_in(&dir, mode, || target(true).as_ref() == Some(&dir))
}

fn ensure_default_game_vdf_in(
    dir: &Path,
    mode: i32,
    still_current: impl Fn() -> bool,
) -> Result<(Editor, bool), String> {
    let candidate = dir.join("controller.vdf");
    if candidate.is_file() && !is_link(&candidate) && still_current() {
        let doc = Editor::load(&candidate)?;
        let expected = super::output::types(true)
            .get(mode as usize)
            .map(|entry| entry.1)
            .ok_or_else(|| "未知手柄类型".to_string())?;
        if doc.profile.controller == expected {
            return Ok((doc, false));
        }
        let (typed, _) = super::output::for_output(&doc, mode, true)?;
        return Ok((typed, false));
    }
    create_in(dir, "controller", DEFAULT_GAMEPAD_VDF, mode, still_current)
}

fn create_in(
    dir: &Path,
    name: &str,
    template: &str,
    mode: i32,
    still_current: impl Fn() -> bool,
) -> Result<(Editor, bool), String> {
    let name = stem(name)?;
    if is_link(dir) || dir.parent().is_none_or(is_link) || !still_current() {
        return Err("目标游戏、账号或目录已改变，请重新确认。".into());
    }
    super::output::create(dir, name, template, mode, still_current)
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    const GAMEPAD: &str = include_str!("../../templates/gamepad.vdf");
    const FPS: &str = include_str!("../../templates/keyboard-mouse-fps.vdf");

    #[test]
    fn custom_title_preserves_template_contents_and_denies_unsafe_names() {
        assert_eq!(stem(" 自用布局.VDF ").unwrap(), "自用布局");
        assert_eq!(stem("_studio_virtual_自用.vdf").unwrap(), "_studio_virtual_自用");
        for name in [
            "", ".vdf", "..", "foo.", r"..\bad", "bad/name", "CON", "Lpt1.foo", "NUL.vdf", "b:alt",
            "a\nb", "_studio_physical", "_STUDIO_PHYSICAL.vdf", "_studio_virtual",
            "_studio_virtual_1798161248_3.vdf", "_studio_physical_1798161248_4",
        ] {
            assert!(stem(name).is_err(), "{name}");
        }
        for template in [GAMEPAD, FPS] {
            let out = Path::new("config/824270/自用布局.vdf");
            let text = customize(template, "自用布局", out).unwrap();
            let doc = vdf::read(&text).unwrap();
            assert_eq!(doc.text("title"), "自用布局");
            assert_eq!(doc.text("url"), "usercloud://824270/自用布局");
            let source = vdf::read(template).unwrap();
            for key in ["localization", "group", "preset"] {
                let sections = |root: &vdf::Entry, text: &str| {
                    root.all(key)
                        .map(|s| text[s.span.clone()].to_string())
                        .collect::<Vec<_>>()
                };
                assert_eq!(sections(&source, template), sections(&doc, &text));
            }
        }
    }

    #[test]
    fn create_requires_stable_target_and_never_reuses_or_overwrites_a_name() {
        let parent = std::env::temp_dir().join(format!(
            "studio-named-{}-{}",
            std::process::id(),
            crate::version()
        ));
        let dir = parent.join("730");
        assert!(create_in(&dir, "布局", GAMEPAD, 1, || false).is_err());
        assert!(create_in(&dir, "布局", "not vdf", 1, || true).is_err());
        assert!(!dir.exists());
        let (first, created) = create_in(&dir, "布局", GAMEPAD, 1, || true).unwrap();
        assert!(created && first.file == "布局.vdf");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        let path = first.path.unwrap();
        assert!(create_in(&dir, "布局.vdf", FPS, 1, || true).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), first.profile.text);
        fs::remove_file(path).unwrap();
        let (custom, _) = create_in(&dir, "我的布局__PS.vdf", FPS, 2, || true).unwrap();
        assert_eq!(custom.file, "我的布局__PS.vdf");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_file(custom.path.unwrap()).unwrap();
        fs::remove_dir(dir).unwrap();
        fs::remove_dir(parent).unwrap();
    }

    #[test]
    fn ensure_default_game_vdf_creates_controller_vdf_for_all_three_modes() {
        let parent = std::env::temp_dir().join(format!(
            "studio-default-game-{}-{}",
            std::process::id(),
            crate::version()
        ));
        for (mode, appid) in [(0, "730"), (1, "570"), (2, "440")] {
            let dir = parent.join(appid);
            let (doc, created) = ensure_default_game_vdf_in(&dir, mode, || true).unwrap();
            assert!(created, "mode {mode} should create controller.vdf");
            assert_eq!(doc.file, "controller.vdf");
            assert!(dir.join("controller.vdf").is_file());
            let expected_prefix = match mode {
                0 => "controller_xbox",
                1 => "controller_ps",
                _ => "controller_switch",
            };
            assert!(
                doc.profile.controller.starts_with(expected_prefix),
                "mode {mode} got unexpected controller_type {}",
                doc.profile.controller
            );
            // Second call reuses existing controller.vdf without failing
            let (reused, created2) = ensure_default_game_vdf_in(&dir, mode, || true).unwrap();
            assert!(!created2);
            assert_eq!(reused.file, "controller.vdf");
        }
        let _ = fs::remove_dir_all(parent);
    }
}

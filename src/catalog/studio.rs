//! Studio shortcuts use their own layout folder. A settings preview must not
//! activate a layout, migrate gyro settings, or convert the controller family.
use super::*;

pub(crate) fn choices() -> Result<(PathBuf, Vec<PathBuf>), String> {
    let dir = target(false).ok_or("请先登录 Steam")?;
    if is_link(&dir) || dir.parent().is_none_or(is_link) {
        return Err("不支持目录链接".into());
    }
    let mut files: Vec<_> = children(&dir)
        .into_iter()
        .filter(|p| !shared::runtime(p) && !is_internal_layout(p) && inspect_mapping(p).is_ok())
        .collect();
    files.sort_by_cached_key(|p| p.to_string_lossy().to_lowercase());
    Ok((dir, files))
}

pub(crate) fn copy_saved(path: &Path) -> Result<PathBuf, String> {
    if !is_current_layout(path, false) || shared::runtime(path) {
        return Err("当前游戏或布局目录已变化，请重新选择".into());
    }
    let source = inspect_mapping(path)?;
    let dest = copy_in_place(path, &source.text, || is_current_layout(path, false))?;
    crate::motion_ms::copy_profile_sidecar(path, &dest);
    Ok(dest)
}

fn copy_in_place(src: &Path, raw: &str, current: impl Fn() -> bool) -> Result<PathBuf, String> {
    let stem = src
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("文件名无效")?;
    for n in 2..=1000 {
        let path = src.with_file_name(format!("{stem} ({n}).vdf"));
        if is_link(&path) || path.try_exists().map_err(|e| e.to_string())? {
            continue;
        }
        let text = retarget(raw, &path, stem)?;
        if !current() || fs::read_to_string(src).as_deref().ok() != Some(raw) {
            return Err("复制来源或目标已改变，请重新选择".into());
        }
        batch::commit(
            vec![
                (src.to_owned(), Some(raw.to_owned()), raw.to_owned()),
                (path.clone(), None, text),
            ],
            &crate::desktop::backup_dir().join("session"),
        )?;
        return Ok(path);
    }
    Err("目标目录中的副本过多".into())
}

#[test]
fn independent_copy_never_modifies_a_source_or_a_sibling() {
    let root = std::env::temp_dir().join(format!("sisr-ux-duplicate-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let src = root.join("日常.vdf");
    let earlier = root.join("日常 (2).vdf");
    let raw = r#""controller_mappings" { "unknown" "untouched" "settings" { "delay" "2899" } }"#;
    fs::write(&src, raw).unwrap();
    fs::write(&earlier, "do not replace").unwrap();
    assert!(copy_in_place(&src, raw, || false).is_err());
    assert!(copy_in_place(&src, "stale", || true).is_err());
    let new = copy_in_place(&src, raw, || true).unwrap();
    assert_eq!(new, root.join("日常 (3).vdf"));
    assert_eq!(fs::read_to_string(&src).unwrap(), raw);
    assert_eq!(fs::read_to_string(&earlier).unwrap(), "do not replace");
    assert_eq!(fs::read_to_string(&new).unwrap(), raw);
    fs::remove_dir_all(root).unwrap();
}

//! A layout keeps its selected path for every controller. Only the root
//! controller_type is device-specific when switching an existing document.
use super::{batch, is_link, mapped, named};
use crate::{Editor, profile::Profile, sync::{Change, conflict::{Conflict, Selection}}, vdf};
use std::{fs, path::Path};

type Family = [(&'static str, &'static str); 3];
pub(super) const TYPES: Family = [
    ("Xbox", "controller_xbox360"),
    ("PS", "controller_ps4"),
    ("NS", "controller_switch2_pro"),
];

fn with_model(model: i32) -> Family {
    let mut family = TYPES;
    // DualSense and Edge have different device IDs but share Steam's PS5 VDF type.
    if matches!(model, 2 | 3) {
        family[1].1 = "controller_ps5";
    }
    family
}

pub(super) fn types(game: bool) -> Family {
    let mut family = with_model(if game {
        crate::ps::physical()
    } else {
        crate::ps::model()
    });
    if game && !crate::hid::mapped::source_bridge()
        && let Some(kind) = crate::physical::selected_kind()
    {
        for member in &mut family {
            member.1 = kind;
        }
        return family;
    }
    family[2].1 = if crate::ps::ns_model() == 2 {
        "controller_switch2_pro"
    } else {
        "controller_switch_pro"
    };
    family
}

fn kind_for(mode: i32, game: bool) -> Result<&'static str, String> {
    types(game)
        .get(mode as usize)
        .map(|entry| entry.1)
        .ok_or_else(|| "未知手柄类型".into())
}

// Preserve the title, URL, capabilities, comments, nested keys and unknown
// settings byte for byte. Refuse malformed or ambiguous root declarations.
// Steam's mode-shift target is a bare group ID, without the empty
// display-name fields emitted by earlier Studio versions for normal commands.
fn repair_shift_tokens(text: &mut String) -> Result<(), String> {
    if !text.contains("mode_shift ") { return Ok(()); }
    let root = vdf::read(text)?;
    let mut replacements = Vec::new();
    for binding in root.all("group")
        .filter_map(|g| g.get("inputs"))
        .flat_map(|inputs| &inputs.children)
        .filter_map(|input| input.get("activators"))
        .flat_map(|acts| &acts.children)
        .filter_map(|act| act.get("bindings"))
        .flat_map(|bindings| bindings.all("binding"))
    {
        let Some(cmd) = binding.value.as_deref().and_then(|v| v.strip_suffix(", , ")) else { continue };
        let mut parts = cmd.split_whitespace();
        if let (Some("mode_shift"), Some(src), Some(id), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
            && src.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            && id.parse::<u32>().is_ok()
        {
            replacements.push((binding.span.clone(), vdf::quote(cmd)));
        }
    }
    for (span, value) in replacements.into_iter().rev() {
        text.replace_range(span, &value);
    }
    Ok(())
}

#[test]
fn legacy_touch_shift_keeps_only_the_bare_group_id() {
    let input = r#"controller_mappings { group { inputs { touch { activators { Full_Press { bindings {
        binding "mode_shift right_joystick 45, , "
        binding "key_press 3, , "
        binding "mode_shift joystick 9, custom, "
    } } } } } } }"#;
    let mut text = input.to_string();
    repair_shift_tokens(&mut text).unwrap();
    repair_shift_tokens(&mut text).unwrap();
    assert_eq!(text, input.replace("right_joystick 45, , ", "right_joystick 45"));
}

pub(super) fn typed(source: &str, kind: &str) -> Result<String, String> {
    let root = vdf::read(source)?;
    let mut entries = root.all("controller_type");
    let mut text = source.to_owned();
    if let Some(entry) = entries.next() {
        if entries.next().is_some() {
            return Err("布局包含多个手柄类型，已保留原文件".into());
        }
        let previous = entry
            .value
            .as_deref()
            .ok_or("手柄类型不是文本，已保留原文件")?;
        if previous != kind {
            if source[entry.span.clone()].starts_with('"') {
                text.replace_range(entry.span.clone(), &vdf::quote(kind));
            } else {
                text.replace_range(entry.span.clone(), kind);
            }
        }
    } else {
        let newline = if source.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let start = root.span.start + 1;
        let end = if source[start..].starts_with(newline) {
            ""
        } else {
            newline
        };
        text.insert_str(
            start,
            &format!("{newline}\t\"controller_type\"\t{}{end}", vdf::quote(kind)),
        );
    }
    repair_shift_tokens(&mut text)?;
    if crate::motion_ms::owns_steam_mapping()
        && let Ok((converted, true)) = crate::motion_ms::enforce_vdf_lossless_base(&text)
    {
        text = converted;
    }
    Ok(text)
}

// Only newly created documents get a new title and URL.
pub(super) fn render(source: &str, path: &Path, kind: &str) -> Result<String, String> {
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("无效文件名")?;
    named::customize(&typed(source, kind)?, name, path)
}

pub(super) fn create(
    dir: &Path,
    base: &str,
    source: &str,
    mode: i32,
    current: impl Fn() -> bool,
) -> Result<(Editor, bool), String> {
    // The callers pass a stem. A user's literal "name.vdf.vdf" must not
    // collapse onto a different "name.vdf" when copying or creating it.
    let filename = format!("{base}.vdf");
    if named::stem(&filename)? != base {
        return Err("布局文件名无效".into());
    }
    let path = dir.join(filename);
    if is_link(dir) || is_link(&path) || !current() {
        return Err("映射目标或目录已改变".into());
    }
    if path.try_exists().map_err(|e| e.to_string())? {
        return Err("已有同名布局，请直接打开或换一个名称".into());
    }
    let game = dir
        .file_name()
        .and_then(|s| s.to_str())
        .and_then(|s| s.parse().ok())
        .and_then(super::game_id)
        .is_some();
    let kind = kind_for(mode, game)?;
    let text = render(source, &path, kind)?;
    if !current() || kind_for(mode, game)? != kind {
        return Err("创建期间映射目标已改变".into());
    }
    // The exclusive publication also creates missing directories, refusing
    // reparse points and racing files without truncating anything.
    batch::commit(
        vec![(path.clone(), None, text.clone())],
        &crate::desktop::backup_dir().join("session"),
    )?;
    let doc = mapped(&path)?;
    if doc.base != text || !current() || kind_for(mode, game)? != kind {
        return Err("布局已创建，但文件或映射目标发生变化，请重新打开".into());
    }
    Ok((doc, true))
}

// The boolean indicates a controller_type change, never a newly created VDF.
pub fn for_output(ed: &Editor, mode: i32, game: bool) -> Result<(Editor, bool), String> {
    let path = ed.path.as_deref().ok_or("请先选择布局")?;
    if ed.sync_blocked || ed.profile.text != ed.base {
        return Err("请先保存当前目标的布局".into());
    }
    let kind = kind_for(mode, game)?;
    update_as(
        ed,
        kind,
        false,
        &crate::desktop::backup_dir().join("session"),
        || super::is_current_layout(path, game) && kind_for(mode, game).ok() == Some(kind),
    )
}

pub fn for_selection(ed: &Editor, mode: i32, game: bool) -> Result<(Editor, bool), String> {
    for_output(ed, mode, game)
}

// Kept for the existing editor API. Saving edits touches only the open VDF.
pub fn save_family(
    ed: &mut Editor,
    game: bool,
    mode: i32,
    backups: &Path,
) -> Result<Change, String> {
    let path = ed.path.clone().ok_or("请先选择布局")?;
    let kind = kind_for(mode, game)?;
    save_as(ed, kind, backups, || {
        super::is_current_layout(&path, game) && kind_for(mode, game).ok() == Some(kind)
    })
}

fn save_as(
    ed: &mut Editor,
    kind: &str,
    backups: &Path,
    current: impl Fn() -> bool,
) -> Result<Change, String> {
    if !current() {
        return Err("映射目标发生变化，已暂停同步".into());
    }
    // Continue to accept an external Steam edit when no local edit is pending.
    let dirty = ed.profile.text != ed.base;
    if !dirty && matches!(ed.sync(false, backups)?, Change::Read) {
        return Ok(Change::Read);
    }
    // Compare the user's actual edit time, not the later autosync timer tick.
    // Without an edit timestamp the existing exact-byte guard remains authoritative.
    let path = ed.path.as_deref().ok_or("缺少映射文件")?;
    let mut expected = None;
    let mut retained = None;
    if dirty && let Some(local) = ed.edited_at {
        let stamp = || {
            fs::metadata(path)
                .and_then(|m| m.modified())
                .map_err(|e| e.to_string())
        };
        let remote = stamp()?;
        let disk = fs::read_to_string(path).map_err(|e| e.to_string())?;
        if disk != ed.base {
            if remote != stamp()? || !current() {
                return Err("布局仍在修改，已暂停保存".into());
            }
            let disk_profile = Profile::parse(disk.clone())?;
            super::require_mapping(&disk_profile)?;
            if disk != ed.profile.text {
                let mut info = Conflict::new(ed, &disk, Some(&disk_profile), Some(remote));
                let draft = remote >= local;
                let older = if draft { &ed.profile.text } else { &disk };
                info.preserve(backups, &ed.file, older, draft)?;
                retained = Some(info);
            }
            if remote == local && disk != ed.profile.text {
                ed.conflict = retained;
                return Err("两边修改时间相同，已保留草稿和磁盘文件".into());
            }
            if remote > local || disk == ed.profile.text {
                let mut next = mapped(path)?;
                next.profile = next.profile.keep_external_layer(&ed.profile);
                if next.base != disk {
                    return Err("Steam 正在保存布局，请稍后重试".into());
                }
                if let Some(mut info) = retained {
                    info.selection = Selection::Disk;
                    next.conflict = Some(info);
                }
                *ed = next;
                return Ok(Change::Read);
            }
            expected = Some(disk);
        }
    }
    let old = expected.map(|disk| std::mem::replace(&mut ed.base, disk));
    let result = update_as(ed, kind, dirty, backups, current);
    if let Some(base) = old {
        ed.base = base;
    }
    let (doc, changed) = result?;
    // An explicit retry of a previously unreadable document can be a no-op.
    // update_as has revalidated the target, kind and exact bytes at this point.
    ed.edited_at = None;
    ed.sync_blocked = false;
    if !dirty && !changed {
        return Ok(Change::No);
    }
    // Do not discard the user's undo/redo history when a write completes.
    if let Some(mut info) = retained {
        info.selection = Selection::Local;
        ed.conflict = Some(info);
    }
    ed.profile = doc.profile;
    ed.base = doc.base;
    ed.saved = doc.saved;
    Ok(Change::Written)
}

fn update_as(
    ed: &Editor,
    kind: &str,
    saving: bool,
    backups: &Path,
    current: impl Fn() -> bool,
) -> Result<(Editor, bool), String> {
    let path = ed.path.as_deref().ok_or("缺少源文件")?;
    if !current() || is_link(path) || path.parent().is_none_or(is_link) {
        return Err("源布局或映射目标发生变化，已暂停同步".into());
    }
    let text = typed(&ed.profile.text, kind)?;
    let changed = text != ed.base;
    if changed {
        // Validate before publication. commit checks the exact previous bytes
        // under a file handle, including against concurrent edits by Steam.
        super::require_mapping(&Profile::parse(text.clone())?)?;
        if !current() {
            return Err("映射目标发生变化，已暂停同步".into());
        }
        let files = vec![(path.to_owned(), Some(ed.base.clone()), text.clone())];
        if saving {
            batch::commit(files, backups)?;
            if let Err(error) = super::shared::save(path, &text, backups) {
                // Roll back only the exact transport revision we just wrote.
                batch::commit_transient(vec![(path.to_owned(), Some(text), ed.base.clone())], backups)?;
                return Err(error);
            }
        } else {
            batch::commit_transient(files, backups)?;
        }
    }
    let mut doc = mapped(path)?;
    if !current() || doc.base != text || doc.profile.controller != kind {
        return Err("布局或目标已改变，请重新加载".into());
    }
    // mapped() deliberately opens only base presets. Stay on the selected
    // layer when saving the same document, including an automatic save.
    if let Some(layer) = ed.profile.layer.as_deref() {
        doc.profile = Profile::parse_selected(doc.profile.text, Some(layer))?;
    }
    Ok((doc, changed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};

    const RAW: &str = include_str!("../../templates/gamepad.vdf");

    fn sandbox() -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "sisr-one-layout-{}-{}",
            std::process::id(),
            crate::version()
        ));
        fs::create_dir(&root).unwrap();
        root
    }

    #[test]
    fn revalidated_same_bytes_resume_after_transient_read_error() {
        let root = sandbox();
        let path = root.join("retry.vdf");
        fs::write(&path, RAW).unwrap();
        let mut doc = mapped(&path).unwrap();
        doc.sync_blocked = true;
        assert!(save_as(&mut doc, "controller_ps4", &root, || false).is_err());
        let still_blocked = doc.sync_blocked;
        let saved = save_as(&mut doc, "controller_ps4", &root, || true).unwrap();
        let recovered = !doc.sync_blocked;
        fs::remove_dir_all(root).unwrap();
        assert!(still_blocked && recovered && matches!(saved, Change::No));
    }

    #[test]
    fn saving_while_editing_a_layer_preserves_its_index_and_edits() {
        let root = sandbox();
        let path = root.join("layer.vdf");
        let original = Profile::parse(include_str!("../../examples/demo.vdf").into())
            .unwrap()
            .add_layer(0, "测试层")
            .unwrap();
        let id = original.layers(&original.sets[0].id)[0].0.clone();
        let idx = original.sets.len();
        fs::write(&path, &original.text).unwrap();
        let mut doc = mapped(&path).unwrap();
        let active = Profile::parse_selected(doc.base.clone(), Some(&id)).unwrap();
        let next = active.replace(idx, 0, "key_press Z").unwrap();
        doc.profile = Profile::parse_selected(next.text, Some(&id)).unwrap();
        assert!(matches!(
            save_as(&mut doc, "controller_ps4", &root.join("session"), || true),
            Ok(Change::Written)
        ));
        fs::remove_dir_all(root).unwrap();
        assert_eq!(doc.profile.layer.as_deref(), Some(id.as_str()));
        assert_eq!(doc.profile.sets[idx].id, id);
        assert!(doc.profile.replace(idx, 0, "key_press G").is_ok());
    }

    #[test]
    fn external_disk_refresh_keeps_the_selected_layer_unless_it_was_removed() {
        let root = sandbox();
        let path = root.join("selected.vdf");
        let plain = include_str!("../../examples/demo.vdf");
        let layered = Profile::parse(plain.into())
            .unwrap()
            .add_layer(0, "测试层")
            .unwrap();
        let id = layered.layers(&layered.sets[0].id)[0].0.clone();
        fs::write(&path, &layered.text).unwrap();
        let mut doc = mapped(&path).unwrap();
        doc.profile = Profile::parse_selected(doc.base.clone(), Some(&id)).unwrap();
        let modified = doc
            .profile
            .replace(doc.profile.sets.len() - 1, 0, "key_press Q")
            .unwrap();
        fs::write(&path, &modified.text).unwrap();
        assert!(matches!(doc.sync(false, &root), Ok(Change::Read)));
        assert_eq!(doc.profile.layer.as_ref(), Some(&id));
        assert_eq!(doc.profile.sets.last().unwrap().id, id);
        assert_eq!(doc.profile.text, modified.text);
        assert_eq!(fs::read_to_string(&path).unwrap(), modified.text);
        let old_index = doc.profile.sets.len() - 1;
        let with_new_set = Profile::parse(modified.text.clone())
            .unwrap()
            .manage_set(0, 1, "外部新增")
            .unwrap();
        fs::write(&path, &with_new_set.text).unwrap();
        assert!(matches!(doc.sync(false, &root), Ok(Change::Read)));
        assert_eq!(doc.profile.layer.as_ref(), Some(&id));
        assert_eq!(doc.profile.visible_set(old_index), old_index + 1);
        assert_eq!(doc.profile.sets[doc.profile.visible_set(old_index)].id, id);
        doc.history.push(crate::Revision {
            text: modified.text,
            rules: Default::default(),
        });
        assert!(doc.restore_revision(false).unwrap());
        assert_eq!(doc.profile.visible_set(old_index + 1), old_index);
        assert!(doc.restore_revision(true).unwrap());
        assert_eq!(doc.profile.visible_set(old_index), old_index + 1);
        assert_eq!(doc.profile.layer.as_ref(), Some(&id));
        fs::write(&path, plain).unwrap();
        assert!(matches!(doc.sync(false, &root), Ok(Change::Read)));
        assert!(doc.profile.layer.is_none());
        assert_eq!(doc.profile.text, plain);
        assert_eq!(fs::read_to_string(&path).unwrap(), plain);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn changes_only_the_root_type_and_rejects_ambiguous_documents() {
        let original = concat!(
            "\u{feff}controller_mappings {\r\n",
            " // controller_type in a comment must survive\r\n",
            " Controller_Type controller_ps4\r\n",
            " controller_caps 35085311\r\n",
            " future { controller_type controller_ps4 } }"
        );
        assert_eq!(typed(original, "controller_ps4").unwrap(), original);
        let changed = typed(original, "controller_ps5").unwrap();
        assert_eq!(
            changed,
            original.replacen("controller_ps4", "controller_ps5", 1)
        );
        assert_eq!(typed(&changed, "controller_ps4").unwrap(), original);
        let absent = "controller_mappings {\r\n\tfuture { controller_type controller_ps4 }\r\n}";
        let inserted = typed(absent, "controller_xbox360").unwrap();
        assert_eq!(
            vdf::read(&inserted).unwrap().text("controller_type"),
            "controller_xbox360"
        );
        assert!(inserted.ends_with(&absent[absent.find('{').unwrap() + 1..]));
        for bad in [
            "controller_mappings { controller_type controller_ps4 Controller_Type controller_ps5 }",
            "controller_mappings { controller_type { nested controller_ps4 } }",
            "controller_mappings {",
        ] {
            assert!(typed(bad, "controller_ps5").is_err());
        }
    }

    #[test]
    fn create_uses_the_user_name_without_any_generated_suffix() {
        let root = sandbox();
        let dir = root.join("730");
        assert!(create(&dir, "取消", RAW, 2, || false).is_err());
        assert!(create(&dir, "无效", RAW, 9, || true).is_err());
        assert!(!dir.exists());
        for (name, mode) in [
            ("默认", 1),
            ("练习__PS4", 2),
            ("训练 Xbox", 0),
            ("默认.vdf", 0),
        ] {
            let (doc, created) = create(&dir, name, RAW, mode, || true).unwrap();
            assert!(created);
            assert_eq!(doc.path, Some(dir.join(format!("{name}.vdf"))));
            let layout = vdf::read(&doc.base).unwrap();
            assert_eq!(layout.text("title"), name);
            assert_eq!(layout.text("url"), format!("usercloud://730/{name}"));
            assert_eq!(
                layout.text("controller_type"),
                kind_for(mode, true).unwrap()
            );
            assert!(create(&dir, name, RAW, mode, || true).is_err());
            assert_eq!(fs::read_to_string(doc.path.unwrap()).unwrap(), doc.base);
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 4);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn five_models_switch_in_place_even_with_a_conflicting_old_sibling() {
        let root = sandbox();
        let path = root.join("训练__PS.vdf");
        let sibling = root.join("训练__Xbox.vdf");
        let backups = root.join("session");
        fs::write(&path, RAW).unwrap();
        fs::write(&sibling, "unrelated existing document").unwrap();
        let mut doc = mapped(&path).unwrap();
        for (mode, model, kind, expected_change) in [
            (1, 1, "controller_ps4", false),
            (1, 2, "controller_ps5", true),
            (1, 3, "controller_ps5", false),
            (0, 3, "controller_xbox360", true),
            (2, 3, "controller_switch2_pro", true),
            (1, 1, "controller_ps4", true),
        ] {
            let target = with_model(model)[mode].1;
            assert_eq!(target, kind);
            let (next, changed) = update_as(&doc, target, false, &backups, || true).unwrap();
            assert_eq!(changed, expected_change);
            assert_eq!(next.path.as_ref(), Some(&path));
            assert_eq!(next.profile.controller, kind);
            assert_eq!(next.base, typed(RAW, kind).unwrap());
            assert_eq!(fs::read_to_string(&path).unwrap(), next.base);
            assert_eq!(
                fs::read_to_string(&sibling).unwrap(),
                "unrelated existing document"
            );
            assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
            doc = next;
        }
        assert_eq!(doc.base, RAW);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn single_document_save_keeps_edits_and_refuses_external_conflicts() {
        let root = sandbox();
        let path = root.join("测试.vdf");
        let backups = root.join("session");
        fs::write(&path, RAW).unwrap();
        let mut doc = mapped(&path).unwrap();
        let xbox = TYPES[0].1;
        assert!(update_as(&doc, xbox, false, &backups, || false).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), RAW);
        doc.remember_revision(doc.base.clone());
        doc.profile = doc.profile.replace(0, 0, "key_press Q").unwrap();
        let expected = typed(&doc.profile.text, xbox).unwrap();
        assert!(matches!(
            save_as(&mut doc, xbox, &backups, || true),
            Ok(Change::Written)
        ));
        assert_eq!(doc.history.len(), 1);
        assert_eq!(doc.base, expected);
        assert_eq!(doc.saved, expected);
        assert_eq!(doc.profile.text, expected);
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
        assert!(backups.is_dir());
        assert!(matches!(
            save_as(&mut doc, xbox, &backups, || true),
            Ok(Change::No)
        ));
        fs::write(&path, RAW).unwrap();
        assert!(update_as(&doc, xbox, false, &backups, || true).is_err());
        assert!(matches!(
            save_as(&mut doc, xbox, &backups, || true),
            Ok(Change::Read)
        ));
        doc.profile = doc.profile.replace(0, 0, "key_press W").unwrap();
        fs::write(&path, &expected).unwrap();
        assert!(save_as(&mut doc, xbox, &backups, || true).is_err());
        assert!(doc.profile.text.contains("key_press W"));
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
        fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
#[test]
fn simultaneous_edits_compare_edit_time_and_archive_the_loser() {
    use std::time::Duration;
    let dir = std::env::temp_dir().join(format!(
        "sisr-conflict-{}-{}",
        std::process::id(),
        crate::version()
    ));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("layout.vdf");
    let backups = dir.join("session");
    let raw = include_str!("../../templates/gamepad.vdf");
    for order in [-1, 0, 1] {
        fs::write(&path, raw).unwrap();
        let mut ed = mapped(&path).unwrap();
        let other = ed.profile.replace(0, 0, "key_press B").unwrap().text;
        ed.profile = ed.profile.replace(0, 0, "key_press X").unwrap();
        fs::write(&path, &other).unwrap();
        let t = path.metadata().unwrap().modified().unwrap();
        ed.edited_at = Some(match order {
            -1 => t - Duration::from_millis(1),
            1 => t + Duration::from_millis(1),
            _ => t,
        });
        let result = save_as(&mut ed, TYPES[0].1, &backups, || true);
        match order {
            -1 => assert!(matches!(result, Ok(Change::Read))),
            1 => assert!(matches!(result, Ok(Change::Written))),
            _ => assert!(result.is_err()),
        }
        let info = ed.conflict.as_ref().unwrap();
        assert_eq!(info.selection,match order { -1=>Selection::Disk, 1=>Selection::Local, _=>Selection::Paused });
        assert_eq!(info.disk.time, Some(t));
        let copy=info.copy.as_ref().unwrap();
        assert_eq!(copy.parent(),Some(backups.as_path()));
        let preserved=fs::read_to_string(copy).unwrap();
        assert!(preserved.contains(if order == 1 {"key_press B"}else{"key_press X"}));
        assert!(info.local.example.ends_with(" · X"),"{}",info.local.example);
        assert!(info.disk.example.ends_with(" · B"),"{}",info.disk.example);
        let disk = fs::read_to_string(&path).unwrap();
        if order == 1 {
            assert!(disk.contains("key_press X"))
        } else {
            assert_eq!(disk, other)
        }
        if order == 0 {
            assert!(ed.profile.text.contains("key_press X"));
        }
    }
    assert!(
        fs::read_dir(&backups)
            .unwrap()
            .flatten()
            .any(|e| fs::read_to_string(e.path()).is_ok_and(|s| s.contains("key_press X")))
    );
    fs::remove_dir_all(dir).unwrap();
}

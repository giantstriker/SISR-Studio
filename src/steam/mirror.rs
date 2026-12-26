//! Physical-controller layout mirrors and stale-file cleanup.
use super::*;

fn physical_controller_type() -> &'static str {
    if crate::hid::mapped::source_bridge() {
        return "controller_ps4";
    }
    for (id, _) in crate::hid::pads() {
        let up = id.to_ascii_uppercase();
        if up.contains("VID_054C&PID_0CE6") || up.contains("VID_054C&PID_0DF2") {
            return "controller_ps5";
        }
        if up.contains("VID_054C&PID_09CC") || up.contains("VID_054C&PID_05C4") {
            return "controller_ps4";
        }
        if up.contains("VID_057E&PID_2069") {
            return "controller_switch2_pro";
        }
        if up.contains("VID_057E&PID_2009") {
            return "controller_switch_pro";
        }
        if up.contains("VID_045E&") {
            return "controller_xbox360";
        }
    }
    // Default to controller_xbox360 for Xbox / XInput / third-party PC controllers
    // (which do not expose Sony/Nintendo HID VID/PIDs in crate::hid::pads()).
    "controller_xbox360"
}

pub(super) fn is_physical_mirror_stem(stem: &str) -> bool {
    catalog::is_internal_stem(stem)
}

pub(super) fn cleanup_stale_internal_files(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("vdf"))
            && let Some(stem) = p.file_stem().and_then(|s| s.to_str())
        {
            let lower = stem.to_ascii_lowercase();
            if lower.starts_with("_studio_physical_")
                || lower == "_studio_virtual"
                || lower.starts_with("_studio_virtual_")
            {
                let _ = std::fs::remove_file(&p);
            }
        }
    }
}

// The caller holds SUBMIT across the source selection and the mirror write.
pub(super) fn submit(
    id: u32,
    layout: Layout<'_>,
    repair: bool,
    observed: Option<&Value>,
) -> Option<Res<Value>> {
    let Layout {
        path: src,
        text,
        permit,
        ..
    } = layout;
    if !layout.current() || catalog::is_internal_layout(src) {
        return None;
    }
    let dir = src.parent()?;
    let mirrored = match catalog::physical_layout(text, physical_controller_type()) {
        Ok(text) => text,
        Err(e) => return Some(Err(e)),
    };
    // Make a read-only check after acquiring SUBMIT. Recheck the same slot,
    // device identity and selection again in JS immediately before selection.
    let check = match request_input(
        id,
        None,
        None,
        Some(json!({"inspectMirror":true,"protectEditor":true})),
        None,
    ) {
        Ok(v) => v,
        Err(e) => return Some(Err(e)),
    };
    if check["editorBusy"] == true || check["mirrorChanged"] == true {
        return Some(Ok(check));
    }
    if check["connected"] == false && observed.is_none() && !crate::hid::mapped::source_bridge() {
        // A virtual-only session has no physical peer to update.
        return None;
    }
    let guard = &check["mirrorGuard"];
    if !guard["identity"].is_string() || !guard["url"].is_string() {
        return Some(Err("未确认 Steam 中转手柄".into()));
    }
    if observed.is_some_and(|prior| prior != guard) {
        return Some(Ok(json!({"mirrorChanged":true})));
    }
    let mirrored = if crate::motion_ms::enabled() {
        crate::motion_ms::enforce_vdf_lossless_base(&mirrored)
            .map(|(s, _)| s)
            .unwrap_or(mirrored)
    } else {
        mirrored
    };
    if !repair {
        cleanup_stale_internal_files(dir);
    }
    static MIRROR_TMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = MIRROR_TMP.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dst = dir.join("_studio_physical.vdf");
    let tmp = dir.join(format!("_studio_physical.{}.{seq}.tmp", std::process::id()));
    let wrote = match publish(layout, &dst, &tmp, &mirrored, repair) {
        Ok(wrote) => wrote,
        Err(reason) => {
            let reply =
                Ok(json!({"applied":false,"verified":false,"mirrorConflict":true,"reason":reason}));
            log_sync(&reply, 0);
            return Some(reply);
        }
    };
    if wrote {
        let t0 = std::time::Instant::now();
        let mres = request_input(
            id,
            Some(Layout {
                path: &dst,
                text: &mirrored,
                source: Some((src, text)),
                permit,
            }),
            None,
            Some(json!({"physicalMirror":true,"mirrorGuard":guard})),
            None,
        );
        log_sync(&mres, t0.elapsed().as_millis() as u64);
        Some(mres)
    } else {
        None
    }
}

// A Steam edit can change the contents without ever changing the selected URL.
// Only repair the derived mirror for the already selected, clean main document.
pub(super) fn stale(src: &Path, source_url: &str) -> bool {
    let leaf = source_url
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !source_url.is_empty() && leaf.trim_end_matches(".vdf") != "_studio_physical" {
        return false;
    }
    let dst = src.with_file_name("_studio_physical.vdf");
    !catalog::is_internal_layout(src) && !dst.is_symlink() && is_newer_than(src, &dst)
}

// A user may deliberately select an older layout. In that case the previous
// mirror is disposable only if it can still be regenerated from a named VDF.
// Compare full bytes rather than titles, file lengths or timestamps alone.
fn reproducible(dst: &Path, previous: &[u8]) -> bool {
    let Some(dir) = dst.parent() else {
        return false;
    };
    let Ok(text) = std::str::from_utf8(previous) else {
        return false;
    };
    let Ok(doc) = crate::vdf::read(text) else {
        return false;
    };
    let kind = doc.text("controller_type");
    if kind.is_empty() {
        return false;
    }
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| {
            let path = entry.path();
            if catalog::is_internal_layout(&path)
                || path.is_symlink()
                || !path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("vdf"))
            {
                return false;
            }
            let Ok(src) = std::fs::read_to_string(path) else {
                return false;
            };
            let Ok(copy) = catalog::physical_layout(&src, kind) else {
                return false;
            };
            copy == text
                || crate::motion_ms::enforce_vdf_lossless_base(&copy)
                    .is_ok_and(|(base, changed)| changed && base == text)
        })
}

fn publish(
    layout: Layout<'_>,
    dst: &Path,
    tmp: &Path,
    content: &str,
    repair: bool,
) -> Result<bool, &'static str> {
    use std::fs;
    let src = layout.path;
    if dst.is_symlink() || src.is_symlink() {
        return Err("unsafe path");
    }
    // An external edit to the derived file during staging wins too. Never
    // replace unreadable files or silently promote a newly created duplicate.
    let read = || match fs::read(dst) {
        Ok(data) => Ok(Some(data)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    };
    let before = read().map_err(|_| "unreadable mirror")?;
    let current = || layout.current() && !dst.is_symlink() && (!repair || stale(src, ""));
    if !current() {
        return Ok(false);
    }
    if before.as_deref() == Some(content.as_bytes()) {
        return Ok(!repair);
    }
    if let Some(old) = before.as_deref()
        && !is_newer_than(src, dst)
        && !reproducible(dst, old)
    {
        return Err("newer or simultaneous independent mirror edit");
    }
    crate::sync::write_file(tmp, content).map_err(|_| "cannot stage mirror")?;
    if current() && read().is_ok_and(|now| now == before) && fs::rename(tmp, dst).is_ok() {
        return Ok(true);
    }
    let _ = fs::remove_file(tmp);
    Err("mirror changed during staging or could not be replaced")
}

#[test]
fn same_url_newer_joystick_mouse_replaces_old_physical_q_only() {
    use std::fs;
    let root = std::env::temp_dir().join(format!(
        "sisr-peer-{}-{}",
        std::process::id(),
        crate::version()
    ));
    fs::create_dir(&root).unwrap();
    let src = root.join("layout.vdf");
    let dst = root.join("_studio_physical.vdf");
    let tmp = root.join("stage.tmp");
    let text = r#"controller_mappings { "controller_type" "controller_ps5" "group" { "id" "8" "mode" "joystick_mouse" "inputs" {} } }"#;
    let old = text
        .replace("joystick_mouse", "dpad")
        .replace("{}", r#"{ "dpad_south" { "binding" "key_press Q" } }"#);
    fs::write(&src, text).unwrap();
    fs::write(&dst, &old).unwrap();
    let stamp = |t| {
        fs::File::options()
            .write(true)
            .open(&dst)
            .unwrap()
            .set_modified(t)
            .unwrap()
    };
    let t = modified(&src).unwrap();
    let output = catalog::physical_layout(text, "controller_ps4").unwrap();
    let permit = WritePermit::default();
    let layout = Layout {
        path: &src,
        text,
        source: None,
        permit: &permit,
    };
    stamp(t + Duration::from_secs(1));
    assert!(!publish(layout, &dst, &tmp, &output, true).unwrap());
    assert!(publish(layout, &dst, &tmp, &output, false).is_err());
    assert_eq!(fs::read_to_string(&dst).unwrap(), old);
    // Choosing a different layout still works when the newer mirror is
    // recognizably generated from the previous named document.
    fs::write(root.join("previous.vdf"), &old).unwrap();
    assert!(publish(layout, &dst, &tmp, &output, false).unwrap());
    fs::write(&dst, &old).unwrap();
    stamp(t - Duration::from_secs(87));
    assert!(stale(&src, "usercloud://sisr studio/_studio_physical"));
    assert!(!stale(&src, "autosave://another.vdf"));
    assert!(
        !publish(
            Layout {
                text: "wrong",
                ..layout
            },
            &dst,
            &tmp,
            &output,
            true
        )
        .unwrap()
    );
    assert_eq!(fs::read_to_string(&dst).unwrap(), old);
    assert!(publish(layout, &dst, &tmp, &output, true).unwrap());
    assert_eq!(fs::read_to_string(&src).unwrap(), text);
    let result = fs::read_to_string(&dst).unwrap();
    assert!(
        result.contains("controller_ps4")
            && result.contains("joystick_mouse")
            && !result.contains("key_press Q")
    );
    assert!(!publish(layout, &dst, &tmp, &output, true).unwrap());
    fs::remove_dir_all(root).unwrap();
}

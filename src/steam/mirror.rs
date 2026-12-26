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

pub(super) fn mirror_to_physical(id: u32, src: &Path) -> Option<Res<Value>> {
    send_mirror(id, src, None, false)
}
pub(super) fn repair(id: u32, src: &Path, expected: &str) -> Option<Res<Value>> {
    send_mirror(id, src, Some(expected), true)
}
pub(super) fn submit(id: u32, src: &Path, expected: &str) -> Option<Res<Value>> {
    send_mirror(id, src, Some(expected), false)
}
fn send_mirror(id: u32, src: &Path, expected: Option<&str>, repair: bool) -> Option<Res<Value>> {
    if src
        .file_stem()
        .and_then(|n| n.to_str())
        .is_some_and(is_physical_mirror_stem)
    {
        return None;
    }
    let dir = src.parent()?;
    let text = std::fs::read_to_string(src).ok()?;
    if expected.is_some_and(|s| s != text) {
        return None;
    }
    let mirrored = catalog::physical_layout(&text, physical_controller_type()).ok()?;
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
    let wrote = publish(src, &text, &dst, &tmp, &mirrored, repair);
    if wrote {
        let t0 = std::time::Instant::now();
        let mres = request_input(
            id,
            Some(Layout { path: &dst, text: &mirrored, source: Some((src, &text)) }),
            None,
            Some(json!({"physicalMirror": true})),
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

fn publish(
    src: &Path,
    expected: &str,
    dst: &Path,
    tmp: &Path,
    content: &str,
    repair: bool,
) -> bool {
    use std::fs;
    if dst.is_symlink() || src.is_symlink() {
        return false;
    }
    let current =
        || fs::read_to_string(src).is_ok_and(|s| s == expected) && (!repair || stale(src, ""));
    if !current() {
        return false;
    }
    if fs::read_to_string(dst).is_ok_and(|s| s == content) {
        return !repair;
    }
    if crate::sync::write_file(tmp, content).is_err() {
        return false;
    }
    if current() && fs::rename(tmp, dst).is_ok() {
        return true;
    }
    let _ = fs::remove_file(tmp);
    false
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
    stamp(t + Duration::from_secs(1));
    assert!(!publish(&src, text, &dst, &tmp, &output, true));
    stamp(t - Duration::from_secs(87));
    assert!(stale(&src, "usercloud://sisr studio/_studio_physical"));
    assert!(!stale(&src, "autosave://another.vdf"));
    assert!(!publish(&src, "wrong", &dst, &tmp, &output, true));
    assert_eq!(fs::read_to_string(&dst).unwrap(), old);
    assert!(publish(&src, text, &dst, &tmp, &output, true));
    assert_eq!(fs::read_to_string(&src).unwrap(), text);
    let result = fs::read_to_string(&dst).unwrap();
    assert!(
        result.contains("controller_ps4")
            && result.contains("joystick_mouse")
            && !result.contains("key_press Q")
    );
    assert!(!publish(&src, text, &dst, &tmp, &output, true));
    fs::remove_dir_all(root).unwrap();
}

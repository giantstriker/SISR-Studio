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
    if src
        .file_stem()
        .and_then(|n| n.to_str())
        .is_some_and(is_physical_mirror_stem)
    {
        return None;
    }
    let dir = src.parent()?;
    let text = std::fs::read_to_string(src).ok()?;
    let phys_type = physical_controller_type();
    let mirrored = if let Some(pos) = text.find("\"controller_type\"") {
        let rest = &text[pos + "\"controller_type\"".len()..];
        if let Some(q1) = rest.find('"') {
            let after_q1 = &rest[q1 + 1..];
            if let Some(q2) = after_q1.find('"') {
                let mut out = String::with_capacity(text.len() + 24);
                out.push_str(&text[..pos + "\"controller_type\"".len() + q1 + 1]);
                out.push_str(phys_type);
                out.push_str(&after_q1[q2..]);
                out
            } else {
                text
            }
        } else {
            text
        }
    } else {
        text
    };
    let mirrored = if crate::motion_ms::enabled() {
        crate::motion_ms::enforce_vdf_lossless_base(&mirrored)
            .map(|(s, _)| s)
            .unwrap_or(mirrored)
    } else {
        mirrored
    };
    cleanup_stale_internal_files(dir);
    static MIRROR_TMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = MIRROR_TMP.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dst = dir.join("_studio_physical.vdf");
    let tmp = dir.join(format!("_studio_physical.{}.{seq}.tmp", std::process::id()));
    let wrote = if std::fs::write(&tmp, &mirrored).is_ok() {
        if std::fs::rename(&tmp, &dst).is_ok() {
            true
        } else {
            let _ = std::fs::remove_file(&tmp);
            std::fs::write(&dst, &mirrored).is_ok()
        }
    } else {
        std::fs::write(&dst, &mirrored).is_ok()
    };
    if wrote {
        let t0 = std::time::Instant::now();
        let mres = request_input(
            id,
            Some(&dst),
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

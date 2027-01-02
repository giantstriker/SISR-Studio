//! Physical-controller layout mirrors and stale-file cleanup.
use super::*;

use crate::controller::Controller;
use crate::hid::mapped;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

static CONFIRMED_SOURCE: AtomicU64 = AtomicU64::new(0);

// Capture identity as well as model. A replacement of the same model can
// arrive in the same Steam slot with the same hardware serial.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Peer {
    model: Option<Controller>,
    generation: u64,
    input_revision: u64,
}
impl Peer {
    fn current() -> Option<Self> {
        let generation = mapped::source_generation();
        let model = if mapped::source_bridge() {
            Some(mapped::source_controller()?)
        } else {
            None
        };
        (generation == mapped::source_generation() && mapped::source_bridge() == model.is_some())
            .then_some(Self { model, generation, input_revision: crate::physical::revision() })
    }
    fn gate(self, mut value: Value) -> Value {
        value["relayGeneration"] = json!(self.generation);
        value["inputRevision"] = json!(self.input_revision);
        if let Some(model) = self.model {
            value["relayModel"] = json!(model as u8);
        }
        value
    }
}

pub(super) fn valid_gate(gate: &Value) -> bool {
    let Some(generation) = gate["relayGeneration"].as_u64() else { return true };
    Peer::current().is_some_and(|p| p.generation == generation
        && gate["inputRevision"].as_u64().is_none_or(|r| r==p.input_revision)
        && p.model.map(|model| model as u64) == gate["relayModel"].as_u64())
}

pub(super) fn awaiting_relay(observation: &Value) -> bool {
    let Some(peer) = Peer::current().filter(|p| p.model.is_some()) else {return false};
    if peer.generation == CONFIRMED_SOURCE.load(SeqCst) {return false;}
    let Some(url) = observation["mirrorGuard"]["url"].as_str() else {return false};
    let leaf = url.rsplit(['/', '\\']).next().unwrap_or_default().to_ascii_lowercase();
    url.is_empty() || leaf.trim_end_matches(".vdf") == "_studio_physical"
}

fn physical_controller_type() -> &'static str {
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
            if catalog::is_internal_stem(stem)
                && !stem.eq_ignore_ascii_case(catalog::INTERNAL_PHYSICAL_STEM)
                && entry.file_type().is_ok_and(|kind| kind.is_file())
            {
                let _ = std::fs::remove_file(&p);
            }
        }
    }
}

// With one shared Xbox key, selecting the primary may already have changed
// this exact peer to the intended layout. Never accept a new peer, a third
// layout, or an ambiguous filename, even after a successful primary write.
fn same_selection(
    prior: &Value,
    guard: &Value,
    shared: bool,
    selected: impl FnOnce(&str) -> bool,
) -> bool {
    prior == guard || (shared
        && prior["identity"].is_string()
        && prior["identity"] == guard["identity"]
        && prior["sharedXboxPeer"] == guard["sharedXboxPeer"]
        && prior["url"].is_string()
        && guard["url"].as_str().is_some_and(selected))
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
    let Some(peer) = Peer::current() else { return Some(Err("中转手柄正在切换".into())) };
    // Make a read-only check after acquiring SUBMIT. Recheck the same slot,
    // device identity and selection again in JS immediately before selection.
    let check = match request_input(
        id,
        None,
        None,
        Some(peer.gate(json!({"inspectMirror":true,"protectEditor":true}))),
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
    if Peer::current() != Some(peer) || observed.is_some_and(|prior| {
        !same_selection(prior, guard, check["sharedXbox"] == true, |url| {
            resolve_steam_vdf(url, false, id)
                .is_some_and(|(selected, _, _)| selected == src && layout.current())
        })
    }) {
        return Some(Ok(json!({"mirrorChanged":true})));
    }
    if check["sharedXbox"] == true {
        if peer.model != Some(Controller::Xbox) || !layout.current()
            || !crate::vdf::read(text).is_ok_and(|v| !super::controller_type_mismatched(v.text("controller_type"), "controller_xbox360"))
        {
            return Some(Ok(json!({"mirrorChanged":true})));
        }
        // A second name for the same Steam device key would also replace
        // the primary layout. Use the exact original, guarded by both reads.
        let res = request_input(id, Some(layout), None, Some(peer.gate(json!({
            "physicalMirror":true, "sharedXbox":true, "mirrorGuard":guard
        }))), None);
        if Peer::current() != Some(peer) {
            return Some(Ok(json!({"mirrorChanged":true})));
        }
        if res.as_ref().is_ok_and(|v|v["applied"] == true && v["verified"] == true) {
            CONFIRMED_SOURCE.store(peer.generation, SeqCst);
        }
        return Some(res);
    }
    // Use the Steam slot just verified under the mirror guard. A receiver
    // can stay plugged in while every controller on it is asleep.
    let controller = if peer.model.is_none()
        && let Some(kind) = check["controllerType"].as_str().filter(|s| s.starts_with("controller_")
            && s.bytes().all(|b| b.is_ascii_alphanumeric() || b==b'_'))
    {
        kind
    } else if peer.model.is_none() && check["gordon"] == true {
        crate::hid::gordon::TYPE
    } else {
        peer.model.map(Controller::steam_type).unwrap_or_else(physical_controller_type)
    };
    // Preserve Edge-specific switches on the synthetic GIH device only.
    let controller = if peer.model == Some(Controller::Edge)
        && crate::guide_relay::eligible(crate::hid::winusb::physical_kind()) {
        "controller_ps5_edge"
    } else { controller };
    let mirrored = match catalog::physical_layout(text, controller) {
        Ok(text) => text,
        Err(e) => return Some(Err(e)),
    };
    let guide = peer.model == Some(Controller::Edge)
        && crate::guide_relay::eligible(crate::hid::winusb::physical_kind());
    let (mirrored,slot)=match crate::guide_relay::mirror(mirrored,guide) {
        Ok(v)=>v, Err(e)=>return Some(Err(e)),
    };
    let mirrored = if crate::motion_ms::owns_steam_mapping() {
        crate::motion_ms::enforce_vdf_lossless_base(&mirrored)
            .map(|(s, _)| s)
            .unwrap_or(mirrored)
    } else {
        mirrored
    };
    if !repair {
        cleanup_stale_internal_files(dir);
    }
    let dst = dir.join("_studio_physical.vdf");
    let wrote = match publish_checked(layout, &dst, &mirrored, repair, || Peer::current() == Some(peer)) {
        Ok(wrote) => wrote,
        Err(reason) => {
            let reply =
                Ok(json!({"applied":false,"verified":false,"mirrorConflict":true,"reason":reason}));
            log_sync(&reply, 0);
            return Some(reply);
        }
    };
    if Peer::current() != Some(peer) {
        return Some(Ok(json!({"mirrorChanged":true})));
    }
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
            Some(peer.gate(json!({"physicalMirror":true,"mirrorGuard":guard}))),
            None,
        );
        if Peer::current() != Some(peer) {
            return Some(Ok(json!({"mirrorChanged":true})));
        }
        if peer.model.is_some() && mres.as_ref().is_ok_and(|v| v["applied"] == true && v["verified"] == true) {
            crate::guide_relay::confirm(peer.generation, slot);
            CONFIRMED_SOURCE.store(peer.generation, SeqCst);
        }
        log_sync(&mres, t0.elapsed().as_millis() as u64);
        Some(mres)
    } else {
        None
    }
}

// A Steam edit can change the contents without ever changing the selected URL.
// Only repair the derived mirror for the already selected, clean main document.
pub(super) fn wrong_model(src:&Path)->bool {
    let Some(kind)=crate::physical::selected_kind() else {return false};
    let dst=src.with_file_name("_studio_physical.vdf");
    if dst.is_symlink(){return false}
    std::fs::read_to_string(dst).ok().and_then(|s|crate::vdf::read(&s).ok())
        .is_none_or(|doc| super::controller_type_mismatched(doc.text("controller_type"),kind))
}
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
    !catalog::is_internal_layout(src) && !dst.is_symlink() && (!dst.exists() || is_newer_than(src, &dst))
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
            if matches!(kind, "controller_ps5" | "controller_ps5_edge") {
                for legacy in [false, true] {
                    let rendered = if legacy {
                        crate::guide_relay::previous_mirror(copy.clone())
                    } else {
                        crate::guide_relay::mirror(copy.clone(), true)
                    };
                    if let Ok((alt, 1 | 2)) = rendered
                        && (alt == text || crate::motion_ms::enforce_vdf_lossless_base(&alt)
                            .is_ok_and(|(s, _)| s == text)) {
                        return true;
                    }
                }
            }
            copy == text
                || crate::motion_ms::enforce_vdf_lossless_base(&copy)
                    .is_ok_and(|(base, changed)| changed && base == text)
        })
}

#[cfg(test)]
fn publish(layout: Layout<'_>, dst: &Path, content: &str, repair: bool) -> Result<bool,&'static str> {
    publish_checked(layout, dst, content, repair, || true)
}

fn publish_checked(
    layout: Layout<'_>,
    dst: &Path,
    content: &str,
    repair: bool,
    peer_still_present: impl Fn() -> bool,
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
    let current = || peer_still_present() && layout.current() && !dst.is_symlink() && (!repair || stale(src, ""));
    if !current() {
        return Ok(false);
    }
    let same = before.as_deref() == Some(content.as_bytes());
    if !same && let Some(old) = before.as_deref()
        && !is_newer_than(src, dst)
        && !reproducible(dst, old)
    {
        return Err("newer or simultaneous independent mirror edit");
    }
    if !current() {
        return Ok(false);
    }
    // Hold both checked source and destination until publication completes.
    // A path claimed during the exchange is never overwritten.
    let previous = before.as_deref().map(std::str::from_utf8).transpose()
        .map_err(|_| "unreadable mirror")?;
    catalog::publish_physical(src, layout.text, previous, content)
        .map_err(|_| "mirror changed during staging or could not be replaced")?;
    Ok(!same || !repair)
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
    assert!(!publish(layout, &dst, &output, true).unwrap());
    assert!(publish(layout, &dst, &output, false).is_err());
    assert_eq!(fs::read_to_string(&dst).unwrap(), old);
    // Choosing a different layout still works when the newer mirror is
    // recognizably generated from the previous named document.
    fs::write(root.join("previous.vdf"), &old).unwrap();
    let seen = std::cell::Cell::new(0);
    assert!(!publish_checked(layout, &dst, &output, false, || {
        seen.set(seen.get()+1);
        seen.get()==1
    }).unwrap());
    assert_eq!(fs::read_to_string(&dst).unwrap(),old);
    assert!(publish(layout, &dst, &output, false).unwrap());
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
            &output,
            true
        )
        .unwrap()
    );
    assert_eq!(fs::read_to_string(&dst).unwrap(), old);
    assert!(publish(layout, &dst, &output, true).unwrap());
    assert_eq!(fs::read_to_string(&src).unwrap(), text);
    let result = fs::read_to_string(&dst).unwrap();
    assert!(
        result.contains("controller_ps4")
            && result.contains("joystick_mouse")
            && !result.contains("key_press Q")
    );
    assert!(!publish(layout, &dst, &output, true).unwrap());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn shared_xbox_guard_accepts_only_the_primary_selection_on_the_same_peer() {
    let first = json!({"identity":"A","url":"old"});
    let guard = json!({"identity":"A","url":"desired"});
    assert!(same_selection(&first, &first, false, |_| panic!("unchanged")));
    assert!(same_selection(&first, &guard, true, |s|s=="desired"));
    assert!(!same_selection(&first, &guard, false, |_|true));
    assert!(!same_selection(&first, &guard, true, |_|false));
    assert!(!same_selection(&first,&json!({"identity":"B","url":"desired"}),true, |_|true));
    assert!(!same_selection(&Value::Null,&guard,true, |_|true));
    let pinned = json!({"identity":"A","sharedXboxPeer":"B","url":"old"});
    let different = json!({"identity":"A","sharedXboxPeer":"C","url":"desired"});
    assert!(!same_selection(&pinned, &different, true, |_| true));
    assert!(!same_selection(&pinned, &guard, true, |_| true));
}

#[test]
fn touchpad_edits_follow_the_input_across_every_game_output() {
    use crate::profile::Profile;
    for (source, zone, command) in [
        ("左触控板","left_trackpad","key_press SPACE"),
        ("右触控板","right_trackpad","xinput_button A"),
        ("中触控板","center_trackpad","mouse_button LEFT"),
    ] {
        let initial = Profile::parse(r#""controller_mappings" {
            "controller_type" "controller_xbox360"
            "unknown_option" "keep"
            "preset" { "id" "0" "name" "Default" }
        }"#.into()).unwrap();
        let direction=format!("{source}上");
        let p=initial.set_quick_mode(0,source,"four_buttons").unwrap()
            .add(0,&direction,0,command).unwrap()
            .write_setting(0,0,&direction,"haptic_intensity","2").unwrap();
        let mut current=p.text.clone();
        for output in Controller::ALL {
            current=catalog::physical_layout(&current,output.steam_type()).unwrap();
            for relay in [Controller::Ds4,Controller::DualSense,Controller::Edge] {
                let text=catalog::physical_layout(&current,relay.steam_type()).unwrap();
                let mirror=Profile::parse(text.clone()).unwrap();
                assert_eq!(mirror.controller,relay.steam_type());
                assert_eq!(mirror.quick_mode(0,zone).as_deref(),Some("four_buttons"));
                assert!(mirror.sets[0].rows.iter().any(|r|r.source==direction));
                assert_eq!(mirror.read_setting(0,0,&direction,"haptic_intensity").as_deref(),Some("2"));
                assert!(text.contains(command) && text.contains("unknown_option"));
                assert_eq!(catalog::physical_layout(&text,output.steam_type()).unwrap(),current);
            }
        }
        assert_eq!(catalog::physical_layout(&current,"controller_xbox360").unwrap(),p.text);
    }
}

#[test]
fn relay_hint_is_present_only_for_the_verified_source() {
    for model in Controller::ALL {
        let guard = Peer { model: Some(model), generation: 19, input_revision: 0 }.gate(json!({}));
        assert_eq!(guard["relayModel"],model as u8);
        assert_eq!(guard["relayGeneration"],19);
        assert_eq!(super::target_controller_type(model as i32),Some(model.steam_type()));
    }
    let direct = Peer { model: None, generation: 19, input_revision: 0 }.gate(json!({}));
    assert!(direct.get("relayModel").is_none());
    assert!(super::target_controller_type(-1).is_none());
    assert!(super::target_controller_type(6).is_none());
}

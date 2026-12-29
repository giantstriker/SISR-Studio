//! Steam may assign two Xbox 360 controllers the same fallback serial.
//! Pin only the new local controller observed across an owned attachment.
//! Steam's nXInputIndex is a player assignment, not a Windows XInput slot.
use super::{Value, json, request_input};
use crate::controller::Controller;
use crate::hid::mapped;
use std::{
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub(crate) struct Snapshot {
    context: String,
    pads: Vec<String>,
}

struct Pin {
    generation: u64,
    context: String,
    identity: String,
}

static PIN: Mutex<Option<Pin>> = Mutex::new(None);

fn current() -> Option<u64> {
    let generation = mapped::source_generation();
    (mapped::source_controller() == Some(Controller::Xbox)
        && generation == mapped::source_generation())
    .then_some(generation)
}

// No monitor, polling or disk work when the source is not an Xbox. The
// optional discovery request never runs on the UI thread or blocks input.
fn scan(recovery: bool) -> Option<(Snapshot, bool)> {
    let out =
        || crate::hid::windows_release_candidates(1).map(|v| v.iter().filter(|m| **m == 0).count());
    let count = out()?;
    if count > 1 || recovery && count != 0 {
        return None;
    }
    let v = request_input(0, None, None, Some(json!({"snapshotXbox":true})), None).ok()?;
    let context = v["context"].as_str()?.to_owned();
    let list = v["xbox"].as_array()?;
    if list.len() > 2 || out()? != count {
        return None;
    }
    let mut pads = Vec::new();
    for pad in list {
        let s = pad.as_str()?;
        if s.len() > 150 || pads.iter().any(|p| p == s) {
            return None;
        }
        pads.push(s.to_owned());
    }
    Some((Snapshot { context, pads }, count == 1))
}

// B cannot be the first controller if it was absent before and after A's
// arrival. With B already active, require an unchanged, previously observed
// B and exactly one addition. Never guess by order or the most recent slot.
fn appeared<'a>(before: Option<&Snapshot>, now: &'a Snapshot, output: bool) -> Option<&'a str> {
    match &now.pads[..] {
        [one] if !output => Some(one),
        [a, b] if output && a != b => {
            let old = before.filter(|s| s.context == now.context)?;
            let [kept] = old.pads.as_slice() else {
                return None;
            };
            if kept == a {
                Some(b)
            } else if kept == b {
                Some(a)
            } else {
                None
            }
        }
        _ => None,
    }
}

pub(crate) fn before_attach() -> Option<Snapshot> {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    thread::Builder::new()
        .name("Xbox before attach".into())
        .spawn(move || {
            // Capture B only if the game-facing USB device was already present.
            let snapshot = scan(false)
                .filter(|(s, b)| *b && s.pads.len() == 1)
                .map(|(s, _)| s);
            let _ = tx.send(snapshot);
        })
        .ok()?;
    rx.recv_timeout(Duration::from_millis(180)).ok().flatten()
}

static RECOVERY: Mutex<Option<Instant>> = Mutex::new(None);

fn remember(generation: u64, now: Snapshot, output: bool, before: Option<&Snapshot>) -> bool {
    let Some(identity) = appeared(before, &now, output) else {
        return false;
    };
    let mut pin = PIN.lock().unwrap_or_else(|e| e.into_inner());
    if current() == Some(generation) {
        *pin = Some(Pin {
            generation,
            identity: identity.to_owned(),
            context: now.context,
        });
        true
    } else {
        false
    }
}

fn same_session<'a>(pin: Option<&'a Pin>, generation: u64, context: &str) -> Option<&'a str> {
    pin.filter(|p| p.generation == generation && p.context == context)
        .map(|p| p.identity.as_str())
}

// The Steam client can be restarted without restarting the USB bridge.
// Only a successful foreground request may trigger this bounded retry.
// A simultaneous Xbox output cannot be disambiguated after a restart:
// wait for evidence (such as a change of output), never reuse its slot.
pub(super) fn recover(context: &str) {
    let Some(generation) = current() else { return };
    {
        let pin = PIN.lock().unwrap_or_else(|e| e.into_inner());
        if same_session(pin.as_ref(), generation, context).is_some() {
            return;
        }
    }
    let now = Instant::now();
    let mut last = RECOVERY.lock().unwrap_or_else(|e| e.into_inner());
    if last.is_some_and(|t| now.duration_since(t) < Duration::from_secs(5)) {
        return;
    }
    *last = Some(now);
    drop(last);
    let expected = context.to_owned();
    // Do not block an active layout request or recurse into discovery.
    let _ = thread::Builder::new()
        .name("Xbox relay refresh".into())
        .spawn(move || {
            if current() != Some(generation) {
                return;
            }
            if let Some((pads, false)) = scan(true)
                && pads.context == expected
            {
                remember(generation, pads, false, None);
            }
        });
}

pub(crate) fn after_attach(before: Option<Snapshot>) {
    let Some(generation) = current() else { return };
    *RECOVERY.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    let _ = thread::Builder::new()
        .name("Xbox relay discovery".into())
        .spawn(move || {
            for delay in [0, 75, 120, 250, 500, 1000, 1600, 2000] {
                if delay > 0 {
                    thread::sleep(Duration::from_millis(delay));
                }
                if current() != Some(generation) {
                    return;
                }
                let Some((now, output)) = scan(false) else {
                    continue;
                };
                if remember(generation, now, output, before.as_ref()) {
                    return;
                }
            }
        });
}

// A different Steam context invalidates the pin even if the old index and
// serial have already been assigned to another device.
pub(super) fn hint(context: &str) -> Value {
    let Some(generation) = current() else {
        return Value::Null;
    };
    let pin = PIN.lock().unwrap_or_else(|e| e.into_inner());
    match same_session(pin.as_ref(), generation, context) {
        Some(identity) => Value::String(identity.to_owned()),
        None => json!(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn list(pads: &[&str]) -> Snapshot {
        Snapshot {
            context: "steam-session".into(),
            pads: pads.iter().map(|p| p.to_string()).collect(),
        }
    }

    #[test]
    fn a_restarted_client_or_reattached_controller_needs_its_own_identity() {
        let pin = Pin {
            generation: 7,
            context: "steam-session".into(),
            identity: "1,x".into(),
        };
        assert_eq!(same_session(Some(&pin), 7, "steam-session"), Some("1,x"));
        assert_eq!(same_session(Some(&pin), 8, "steam-session"), None);
        assert_eq!(same_session(Some(&pin), 7, "new-session"), None);
        let mut fresh = list(&["1,x"]);
        fresh.context = "new-session".into();
        assert_eq!(appeared(None, &fresh, true), None);
        assert_eq!(appeared(None, &fresh, false), Some("1,x"));
        fresh.pads.push("2,x".into());
        assert_eq!(appeared(None, &fresh, false), None);
        assert_eq!(appeared(None, &fresh, true), None);
    }

    #[test]
    fn source_must_be_the_only_new_controller_in_the_same_client() {
        let before = list(&["1,x"]);
        for now in [list(&["1,x", "0,x"]), list(&["0,x", "1,x"])] {
            assert_eq!(appeared(Some(&before), &now, true), Some("0,x"));
            assert_eq!(appeared(None, &now, true), None);
            assert_eq!(appeared(Some(&before), &now, false), None);
            let changed = Snapshot {
                context: "another".into(),
                ..now
            };
            assert_eq!(appeared(Some(&before), &changed, true), None);
        }
        for pads in [
            &[][..],
            &["1,x"],
            &["2,x", "0,x"],
            &["1,x", "1,x"],
            &["1,x", "2,x", "3,x"],
        ] {
            assert_eq!(appeared(Some(&before), &list(pads), true), None);
        }
        assert_eq!(appeared(None, &list(&["7,x"]), false), Some("7,x"));
    }
}

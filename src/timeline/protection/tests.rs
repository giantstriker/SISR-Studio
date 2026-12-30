use super::*;
use crate::{profile::Profile, timeline::Event::*};

pub(super) fn sample(start: u32, end: u32) -> (String, String, Rules) {
    let raw = include_str!("../../../examples/demo.vdf");
    let p = Profile::parse(raw.into()).unwrap();
    let mut d = Timeline::load(&p, 0, 0).unwrap();
    d.extended = true;
    d.lanes[0] = vec![Delay(start), Down(0), Delay(end), Up(0)];
    let next = d.compile().unwrap();
    let rules = Rules::default()
        .revised(&d, &p.sets[0].id, &next.text)
        .unwrap();
    let mut clipped = next.text.clone();
    for (key, n) in [("delay_start", start), ("delay_end", end)] {
        if n > NORMAL_DELAY {
            clipped = clipped.replace(&format!(r#""{key}" "{n}""#), &format!(r#""{key}" "1000""#));
        }
    }
    (next.text, clipped, rules)
}

#[test]
fn restores_only_changed_delay_tokens_in_current_text() {
    let (old, clipped, rules) = sample(3500, 2500);
    assert_ne!(old, clipped);
    let external = |doc: &str| {
        doc.replace("key_press ESCAPE", "key_press Q")
            .replace("\"version\" \"3\"", "// 测试注释\n\"version\" \"3\"")
            .replace("\"delay_end\"", "\"end_delay\"")
    };
    let after = external(&clipped);
    let edits = rules.transition(&old, &after).unwrap();
    assert_eq!(edits.len(), 2);
    assert_eq!(patch(&after, edits).unwrap(), external(&old));
    let partial = clipped.replacen("\"1000\"", "\"3500\"", 1);
    let edits = rules.transition(&old, &partial).unwrap();
    assert_eq!(edits.len(), 1);
    assert_eq!(patch(&partial, edits).unwrap(), old);
    let plain = clipped.replace("\"1000\"", "1000");
    assert_eq!(
        patch(&plain, rules.transition(&old, &plain).unwrap()).unwrap(),
        old.replace("\"3500\"", "3500").replace("\"2500\"", "2500")
    );
    assert!(rules.transition(&old, &old).is_none());
    assert!(rules.transition(&clipped, &clipped).is_none());
}

#[test]
fn no_automatic_repair_after_retarget_deletion_or_foreign_settings() {
    let (base, cap, policy) = sample(3500, 40);
    assert!(policy.transition(&base, &cap).is_some());
    assert!(
        policy
            .transition(&base, &cap.replace(r#""40""#, r#""1000""#))
            .is_none()
    );
    let (raw, clip, mut rules) = sample(60000, 3000);
    for (a, b) in [
        ("\"1000\"", "\"999\""),
        ("\"1000\"", "\"1001\""),
        ("\"1000\"", "\"60001\""),
        (
            "\"delay_start\"",
            "\"delay_start\" \"1000\" \"start_delay\"",
        ),
        ("\"delay_start\"", "\"delay_start\" \"1\" \"delay_start\""),
        ("\"delay_end\"", "\"vendor\""),
        ("\"button_a\"", "\"button_b\""),
        ("\"Full_Press\"", "\"Long_Press\""),
        ("xinput_button A", "xinput_button B"),
        ("\"button_diamond active\"", "\"button_diamond inactive\""),
        ("\"id\" \"0\"", "\"id\" \"91\""),
        ("\"settings\"", "\"settings\" {} \"settings\""),
        ("\"settings\"", "\"settings\" { trigger 2 } \"settings\""),
        ("\"delay_start\"", "\"toggle\" \"1\" \"delay_start\""),
        (
            "\"group_source_bindings\" { \"1\"",
            "\"group_source_bindings\" { \"0\" \"button_diamond active\" \"1\"",
        ),
        ("\"four_buttons\"", "\"dpad\""),
    ] {
        let altered = clip.replacen(a, b, 1);
        assert_ne!(altered, clip, "fixture {a}");
        assert!(
            rules.transition(&raw, &altered).is_none(),
            "unsafe repair {a} → {b}"
        );
    }
    assert!(rules.transition(&raw, &format!("{clip} {clip}")).is_none());
    rules.retain_after_edit(&clip, &clip.replace("1000", "600"));
    assert!(rules.0.is_empty());
}

#[test]
fn activation_requires_opt_in_and_manual_recovery_only_edits_draft() {
    let (raw, clip, mut rules) = sample(15_000, 6_000);
    let clean = Profile::parse(raw.clone()).unwrap();
    let p = Profile::parse(clip.clone()).unwrap();
    let mut d = Timeline::load(&p, 0, 0).unwrap();
    Rules::default().open(&mut d, "0");
    assert!(!d.extended() && !d.recoverable());
    rules.open(&mut d, "0");
    assert!(d.extended() && d.recoverable());
    d.recover_original(&p).unwrap();
    assert_eq!(d.compile().unwrap().text, raw);
    assert_eq!(p.text, clip);
    assert_eq!(d.basis.as_deref(), Some(clip.as_str()));
    let mut other = Timeline::load(&clean, 1, 0).unwrap();
    rules.open(&mut other, "1");
    assert!(!other.extended());
    let mut turn_off = Timeline::load(&clean, 0, 0).unwrap();
    rules.open(&mut turn_off, "0");
    turn_off.extended = false;
    assert_eq!(turn_off.compile().unwrap().text, raw);
    rules = rules.revised(&turn_off, "0", &raw).unwrap();
    assert!(rules.0.is_empty());
    turn_off.lanes[0][0] = Delay(2000);
    assert!(turn_off.compile().is_err());
}

#[test]
fn multiple_activators_and_multiple_macros_preserve_their_individual_values() {
    let (one, _, rules) = sample(2500, 3500);
    let p = Profile::parse(one).unwrap();
    let mut m = Timeline::load(&p, 0, 0).unwrap();
    rules.open(&mut m, "0");
    m.at = None;
    m.add("F".into(), "key_press F".into()).unwrap();
    let updated = m.compile().unwrap();
    let rules = rules.revised(&m, "0", &updated.text).unwrap();
    let mut other = Timeline::load(&updated, 1, 0).unwrap();
    other.lanes[0].insert(0, Delay(8000));
    other.extended = true;
    let raw = other.compile().unwrap().text;
    let rules = rules.revised(&other, "1", &raw).unwrap();
    let capped = raw
        .replace("\"2500\"", "\"1000\"")
        .replace("\"3500\"", "\"1000\"")
        .replace("\"6000\"", "\"1000\"")
        .replace("\"8000\"", "\"1000\"");
    let edits = rules.transition(&raw, &capped).unwrap();
    assert_eq!(edits.len(), 4);
    assert_eq!(patch(&capped, edits).unwrap(), raw);
    let changed = capped.replace("key_press F,", "key_press B,");
    let edits = rules.transition(&raw, &changed).unwrap();
    assert_eq!(edits.len(), 1);
    assert!(patch(&changed, edits).unwrap().contains("key_press B,"));
}

#[test]
fn collapsed_press_pair_can_be_recovered_or_disarmed_without_discarding_edits() {
    let (start, _, rules) = sample(1100, 100);
    let base = Profile::parse(start).unwrap();
    let mut d = Timeline::load(&base, 0, 0).unwrap();
    rules.open(&mut d, "0");
    d.steps.push(d.steps[0].clone());
    d.lanes[0].extend([Delay(100), Down(1), Delay(100), Up(1)]);
    let exact = d.compile().unwrap();
    let rules = rules.revised(&d, "0", &exact.text).unwrap();
    let clip = Profile::parse(
        exact
            .text
            .replace("\"1100\"", "\"1000\"")
            .replace("\"1300\"", "\"1000\""),
    )
    .unwrap();
    let mut draft = Timeline::load(&clip, 0, 0).unwrap();
    rules.open(&mut draft, "0");
    assert!(draft.recoverable());
    assert!(draft.times().is_err());
    let mut changed = draft.clone();
    changed.lanes[0][0] = Delay(99);
    assert!(changed.recover_original(&clip).is_err());
    let mut flags = draft.clone();
    flags.steps[0].raw = Some("{}".into());
    assert!(flags.recover_original(&clip).is_err());
    let mut off = draft.clone();
    off.extended = false;
    assert_eq!(off.compile().unwrap().text, clip.text);
    assert!(rules.revised(&off, "0", &clip.text).unwrap().0.is_empty());
    draft.recover_original(&clip).unwrap();
    assert_eq!(draft.compile().unwrap().text, exact.text);
}

#[test]
fn changing_other_bindings_does_not_revoke_a_clamped_macro() {
    let (original, clip, mut rules) = sample(3500, 40);
    let other = format!(
        "// shift all spans\n{}",
        clip.replace("key_press ESCAPE", "key_press Q")
    );
    rules.retain_after_edit(&clip, &other);
    let p = Profile::parse(other.clone()).unwrap();
    let mut draft = Timeline::load(&p, 0, 0).unwrap();
    rules.open(&mut draft, "0");
    assert!(draft.recoverable());
    draft.recover_original(&p).unwrap();
    assert_eq!(
        draft.compile().unwrap().text,
        other.replace("\"1000\"", "\"3500\"")
    );
    rules.retain_after_edit(&original, &clip);
    assert!(rules.0.is_empty());
}

#[test]
fn global_switch_is_the_only_source_of_delay_permission() {
    let (text, clipped, rules) = sample(2500, 60_000);
    for raw in [&text, &clipped] {
        let profile = Profile::parse(raw.clone()).unwrap();
        for set in 0..2 {
            for allow in [true, false, true] {
                let mut d = Timeline::load(&profile, set, 0).unwrap();
                rules.open_for_settings(&mut d, &profile.sets[set].id, allow);
                assert_eq!(d.extended(), allow);
                assert_eq!(d.delay_ms("60000").is_ok(), allow);
                assert_eq!(d.recoverable(), allow && set == 0 && raw == &clipped);
                if !allow {
                    assert!(d.recover_original(&profile).is_err());
                }
                assert_eq!(&profile.text, raw, "opening a macro changed the layout");
            }
        }
    }
}

#[test]
fn only_long_sequences_require_protection() {
    for (start, end) in [(0, 0), (999, 10), (1000, 1000), (1001, 0), (0, 60_000)] {
        let (_, _, rules) = sample(start, end);
        assert_eq!(
            rules.0.len(),
            usize::from(start > NORMAL_DELAY || end > NORMAL_DELAY)
        );
    }
    let (text, _, rules) = sample(4500, 3500);
    let p = Profile::parse(text).unwrap();
    let mut d = Timeline::load(&p, 0, 0).unwrap();
    rules.open_for_settings(&mut d, &p.sets[0].id, true);
    d.lanes[0] = vec![Down(0), Delay(200), Up(0)];
    let short = d.compile().unwrap();
    assert!(
        rules
            .revised(&d, &p.sets[0].id, &short.text)
            .unwrap()
            .0
            .is_empty()
    );
}

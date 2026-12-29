//! Exercise Steam's native activator list together with the editor-only lane map.
use super::*;

fn layout() -> String {
    include_str!("../../examples/demo.vdf").replacen(
        r#""Full_Press" { "bindings" { "binding" "xinput_button A, , " } }"#,
        r#""Full_Press" { "bindings" { "binding" "key_press X, custom, " "binding" "key_press Y, , " }
            "settings" { "cycle" "1" "toggle" "0" "activator_invert_input" "1" "future" { "id" "42" } } }
            // Different trigger between the two regular presses.
            "Long_Press" { "bindings" { "binding" "key_press F10, , " } "settings" { "hold_time" "300" } }
            "Full_Press" { "bindings" { "binding" "controller_action empty_sub_command, , "
                "binding" "key_press Z, 回车 \"原名\", extension" }
                "settings" { "cycle" "0" "toggle" "1" "interruptable" "1" "vendor" "unchanged" } }"#,
        1,
    )
}

fn flags(m: &Timeline, lane: usize) -> [&'static str; 4] {
    let reference = FLAGS.map(|(_, key)| m.lane_flag(lane, key));
    assert_eq!(m.lane_flags(lane), reference);
    reference
}

#[test]
fn paint_flags_follow_each_edit_and_preserve_unset_or_invalid_settings() {
    let profile = Profile::parse(layout()).unwrap();
    let mut t = Timeline::open_input(&profile, 0, "下方键", 0).unwrap();
    assert_eq!(flags(&t, usize::MAX), ["空"; 4]);
    assert_eq!(flags(&t, 0)[0], "混合");
    t.toggle_lane_flag(0, "cycle:1").unwrap();
    assert_eq!(flags(&t, 0)[0], "开");
    for raw in [None, Some("{"), Some(r#"{ settings "bad" }"#),
        Some(r#"{ settings { invert 1 toggle x } }"#)] {
        for step in &mut t.steps { step.raw = raw.map(str::to_owned); }
        flags(&t, 0);
    }
}

#[test]
fn large_lane_paint_matches_independent_switch_queries() {
    let profile = Profile::parse(layout()).unwrap();
    let mut t = Timeline::open_input(&profile, 0, "下方键", 0).unwrap();
    let measure = std::env::var("SISR_QA_MACRO_TIMING").is_ok_and(|v| v == "1");
    let size = if measure { 1024 } else { 64 };
    t.steps = vec![t.steps[0].clone(); size];
    t.lanes = vec![(0..size).flat_map(|i| [Event::Down(i), Event::Up(i)]).collect()];
    let expected = flags(&t, 0);
    if !measure { return; }
    let time = |batch| {
        let start = std::time::Instant::now();
        let timeline = std::hint::black_box(&t);
        let result = if batch {
            timeline.lane_flags(0)
        } else {
            FLAGS.map(|(_, key)| timeline.lane_flag(0, key))
        };
        let us = start.elapsed().as_micros();
        assert_eq!(result, expected);
        us
    };
    for i in 0..31 {
        let (old, new) = if i % 2 == 0 {
            (time(false), time(true))
        } else {
            let new = time(true);
            (time(false), new)
        };
        println!("SISR_LANE {size} {old} {new}");
    }
}

fn reopen(m: &Timeline) -> Timeline {
    let (id, lanes) = m.encode_lanes().unwrap();
    let saved = m.compile().unwrap().text;
    let parsed = Profile::parse(saved.clone()).unwrap();
    let mut reopened = Timeline::open_input(&parsed, 0, "下方键", 0).unwrap();
    let terms = reopened.times().unwrap();
    assert_eq!(reopened.identity(&terms).unwrap(), id);
    reopened.decode_lanes(&id, &lanes, &terms);
    assert_eq!(reopened.compile().unwrap().text, saved);
    reopened
}

#[test]
fn edit_z_to_t_without_rewriting_other_activators_or_filling_unset_flags() {
    let raw = layout();
    let profile = Profile::parse(raw.clone()).unwrap();
    let mut m = Timeline::open_input(&profile, 0, "下方键", 0).unwrap();
    assert_eq!(m.count(), 2);
    assert_eq!(m.steps[0].label(), "X + Y");
    assert_eq!(m.steps[1].label(), "Z");
    m.lanes.push(vec![]);
    m.drop_at((0, 2), 1, &[0, 0]).unwrap();
    assert_eq!(m.compile().unwrap().text, raw);
    assert_eq!(flags(&m, 0), ["开", "关", "未设", "开"]);
    assert_eq!(flags(&m, 1), ["关", "开", "开", "未设"]);
    m.edit_key("T", "key_press T", 0).unwrap();
    m.toggle_lane_flag(1, "interruptable:0").unwrap();
    let expected = raw.replacen("key_press Z", "key_press T", 1).replacen(
        r#""interruptable" "1""#,
        r#""interruptable" "0""#,
        1,
    );
    assert_eq!(m.compile().unwrap().text, expected);
    let again = reopen(&m);
    assert_eq!(again.steps[1].label(), "T");
    assert_eq!(flags(&again, 0), ["开", "关", "未设", "开"]);
    assert_eq!(flags(&again, 1), ["关", "开", "关", "未设"]);
}

#[test]
fn pasted_combination_owns_its_flags_after_a_cross_lane_move() {
    let profile = Profile::parse(layout()).unwrap();
    let mut m = Timeline::open_input(&profile, 0, "下方键", 0).unwrap();
    m.lanes.extend([vec![], vec![]]);
    m.drop_at((0, 0), 1, &[0, 0, 0]).unwrap();
    m.mark(vec![(1, 0)]);
    m.copy_blocks().unwrap();
    m.paste_blocks().unwrap();
    m.drop_at((1, 2), 2, &[0, 0, 0]).unwrap();
    for change in [
        "cycle:0",
        "toggle:1",
        "interruptable:1",
        "activator_invert_input:0",
    ] {
        m.toggle_lane_flag(2, change).unwrap();
    }
    let again = reopen(&m);
    assert_eq!(flags(&again, 0), ["关", "开", "开", "未设"]);
    assert_eq!(flags(&again, 1), ["开", "关", "未设", "开"]);
    assert_eq!(flags(&again, 2), ["关", "开", "开", "关"]);
    let out = again.compile().unwrap().text;
    assert_eq!(out.matches("key_press X, custom, ").count(), 2);
    assert_eq!(out.matches("key_press Y, , ").count(), 2);
    assert_eq!(out.matches(r#""future" { "id" "42" }"#).count(), 2);
    assert_eq!(out.matches("empty_sub_command").count(), 1);
    assert_eq!(out.matches("key_press F10").count(), 1);
}

#[test]
fn malformed_second_flag_aborts_the_entire_lane_edit() {
    let raw = layout().replacen(r#""toggle" "1""#, r#""toggle" { "vendor" "future" }"#, 1);
    let profile = Profile::parse(raw.clone()).unwrap();
    let mut m = Timeline::open_input(&profile, 0, "下方键", 0).unwrap();
    assert_eq!(m.lane_flag(0, "toggle"), "混合");
    assert!(m.toggle_lane_flag(0, "toggle:1").is_err());
    assert_eq!(m.compile().unwrap().text, raw);
}

#[test]
fn circle_binding_preserves_all_three_states_of_each_flag_on_retarget() {
    // 3^4 combinations. "Absent" must never be serialized as an explicit 0 or 1.
    for mut code in 0..81 {
        let mut settings = String::new();
        let expected = FLAGS.map(|(_, key)| {
            let state = code % 3;
            code /= 3;
            if state != 0 {
                settings.push_str(&format!(r#" "{key}" "{}""#, state - 1));
            }
            ["未设", "关", "开"][state]
        });
        let raw = include_str!("../../examples/demo.vdf").replacen(
            r#""binding" "key_press ESCAPE, , " }"#,
            &format!(r#""binding" "key_press Z, , " "binding" "controller_action empty_sub_command, , " }} "settings" {{ {settings} }}"#),
            1,
        );
        let p = Profile::parse(raw.clone()).unwrap();
        let mut m = Timeline::open_input(&p, 0, "右方键", 0).unwrap();
        assert_eq!(flags(&m, 0), expected);
        m.edit_key("T", "key_press T", 0).unwrap();
        let saved = m.compile().unwrap().text;
        assert_eq!(saved, raw.replacen("key_press Z", "key_press T", 1));
        for kind in [
            "controller_xbox360",
            "controller_ps4",
            "controller_switch_pro",
        ] {
            let mirror = crate::catalog::physical_layout(&saved, kind).unwrap();
            let parsed = Profile::parse(mirror).unwrap();
            let again = Timeline::open_input(&parsed, 0, "右方键", 0).unwrap();
            assert_eq!(again.steps[0].label(), "T");
            assert_eq!(flags(&again, 0), expected);
            assert_eq!(again.compile().unwrap().text, parsed.text);
        }
    }
}

#[test]
fn new_long_press_inherits_current_threshold_and_legacy_timing_only() {
    let raw = layout().replace("hold_time", "long_press_time");
    let p = Profile::parse(raw).unwrap();
    let mut m = Timeline::open_input(
        &p,
        0,
        "下方键",
        crate::edit::LABELS
            .iter()
            .position(|s| *s == "长按")
            .unwrap(),
    )
    .unwrap();
    m.add("G".into(), "key_press G".into()).unwrap();
    let text = m.compile().unwrap().text;
    assert_eq!(text.matches("long_press_time").count(), 2);
}

#[test]
fn never_overwrite_a_nested_or_duplicated_delay_with_a_scalar() {
    for extra in [
        "start_delay { vendor 1 }",
        "delay_start { vendor 1 }",
        "Delay_start 21",
    ] {
        let raw = format!("{{ settings {{ delay_start 20 {extra} }} }}");
        assert!(update(&raw, 40, 0).is_err(), "{extra}");
    }
}

#[test]
fn extended_delay_boundaries_and_compiled_terms() {
    use Event::*;
    let raw = include_str!("../../examples/demo.vdf");
    let p = Profile::parse(raw.into()).unwrap();
    let mut d = Timeline::open_input(&p, 0, "下方键", 0).unwrap();
    assert_eq!(d.delay_ms("0").unwrap(), 0);
    assert_eq!(d.delay_ms("1000").unwrap(), 1000);
    assert!(d.delay_ms("1001").is_err());
    d.lanes[0] = vec![Delay(600), Delay(401), Down(0), Up(0)];
    assert!(d.compile().is_err());
    d.extended = true;
    assert!(d.compile().is_ok());
    for ms in [1001, 1500, 3000, 5000, 10_000, 30_000, 60_000] {
        assert_eq!(d.delay_ms(&ms.to_string()).unwrap(), ms);
        d.lanes[0] = vec![Delay(ms), Down(0), Delay(ms), Up(0)];
        let saved = d.compile().unwrap();
        let again = Timeline::open_input(&saved, 0, "下方键", 0).unwrap();
        assert_eq!(again.times().unwrap(), vec![(0, ms, ms)]);
        assert_eq!(
            again.preview_boundaries().unwrap().last(),
            Some(&(ms * 2 + 160))
        );
    }
    for value in ["-1", "60001", "4294967296", "1000.5", ""] {
        assert!(d.delay_ms(value).is_err());
    }
    d.lanes[0] = vec![Delay(60_000), Delay(1), Down(0), Up(0)];
    assert!(d.compile().is_err());
    d.lanes[0] = vec![Down(0), Delay(60_000), Delay(1), Up(0)];
    assert!(d.compile().is_err());
    d.lanes[0] = vec![Down(0), Delay(u32::MAX), Delay(2), Up(0)];
    assert!(d.times().is_err() && d.preview_boundaries().is_err());
}

#[test]
fn long_lanes_restore_independently_and_reject_corrupted_cache() {
    use Event::*;
    let p = Profile::parse(layout()).unwrap();
    let mut d = Timeline::open_input(&p, 0, "下方键", 0).unwrap();
    d.extended = true;
    d.lanes = vec![
        vec![Delay(5000), Down(0), Delay(60_000), Up(0)],
        vec![Down(1), Delay(3000), Up(1)],
    ];
    let (id, raw) = d.encode_lanes().unwrap();
    let saved = d.compile().unwrap();
    let mut again = Timeline::open_input(&saved, 0, "下方键", 0).unwrap();
    let terms = again.times().unwrap();
    again.lanes = vec![vec![]];
    again.decode_lanes(&id, &raw.replace("[0,60000]", "[0,60001]"), &terms);
    assert_eq!(again.lanes.len(), 1);
    again.decode_lanes(&id, &raw, &terms);
    assert_eq!(again.lanes, d.lanes);
    assert_eq!(flags(&again, 1), flags(&d, 1));
    assert!(
        !again.extended(),
        "VDF alone must not grant automatic write permission"
    );
}

#[test]
fn lane_cache_failure_preserves_previous_files_and_is_reported() {
    let root = std::env::temp_dir().join(format!(
        "sisr-lanes-{}-{}",
        std::process::id(),
        crate::version()
    ));
    std::fs::create_dir(&root).unwrap();
    let locked = root.join("Macros");
    std::fs::write(&locked, "keep").unwrap();
    assert!(Timeline::write_lanes(&locked.join("a.json"), "new").is_err());
    assert_eq!(std::fs::read_to_string(&locked).unwrap(), "keep");
    let path = root.join("other/cache.json");
    Timeline::write_lanes(&path, "before").unwrap();
    Timeline::write_lanes(&path, "after").unwrap();
    assert_eq!(std::fs::read_to_string(path).unwrap(), "after");
    assert_eq!(std::fs::read_dir(root.join("other")).unwrap().count(), 1);
    std::fs::remove_dir_all(root).unwrap();
}

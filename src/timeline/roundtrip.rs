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
    FLAGS.map(|(_, key)| m.lane_flag(lane, key))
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

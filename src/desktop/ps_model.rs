use super::{prefs, root, update_setting};
use std::sync::{
    LazyLock,
    atomic::{AtomicI32, Ordering},
};

const KEY: &str = "PSModel";
const NS_KEY: &str = "NsModel";
static CHOICE: LazyLock<AtomicI32> = LazyLock::new(|| AtomicI32::new(decode(&prefs()[KEY])));
static NS_CHOICE: LazyLock<AtomicI32> = LazyLock::new(|| AtomicI32::new(decode_ns(&prefs()[NS_KEY])));

fn decode(value: &serde_json::Value) -> i32 {
    match value.as_i64() {
        Some(n @ 1..=3) => n as i32,
        _ => 1,
    }
}

fn decode_ns(value: &serde_json::Value) -> i32 {
    match value.as_i64() {
        Some(n @ 1..=2) => n as i32,
        _ => 1,
    }
}

pub(super) fn choice() -> i32 {
    CHOICE.load(Ordering::Relaxed)
}

pub(super) fn ns_choice() -> i32 {
    NS_CHOICE.load(Ordering::Relaxed)
}

// --smoke only. Switch the presentation for a single capture without
// modifying preferences or asking the engine to attach any USB controller.
pub(crate) fn with_replay_model<T>(id:u8, capture:impl FnOnce()->T)->T{
    let (ps,ns)=(choice(),ns_choice());
    CHOICE.store(match id {4=>2,5=>3,_=>1},Ordering::Relaxed);
    NS_CHOICE.store(if id==3 {2}else{1},Ordering::Relaxed);
    let result=capture();
    CHOICE.store(ps,Ordering::Relaxed);
    NS_CHOICE.store(ns,Ordering::Relaxed);
    result
}

pub(super) fn ns_name(model: i32) -> &'static str {
    match model {
        2 => "Switch 2 Pro（二代）",
        _ => "Switch Pro（一代 · 通用）",
    }
}

pub(super) fn ns_options(mut add: impl FnMut(&str, &str)) {
    let selected = ns_choice();
    for id in 1..=2 {
        let mark = if selected == id { "✓" } else { "　" };
        add(&format!("{mark}  {}", ns_name(id)), &format!("nsmodel:{id}"));
    }
}

pub(super) fn ns_select(value: &str) -> Result<(), String> {
    let model = match value.parse::<i32>() {
        Ok(n @ 1..=2) => n,
        _ => return Err("请选择有效的 NS 手柄型号".into()),
    };
    if model != ns_choice() {
        update_setting(&root().join("Data"), NS_KEY, model.into())?;
        NS_CHOICE.store(model, Ordering::Relaxed);
    }
    Ok(())
}

pub(super) fn name(model: i32) -> &'static str {
    match model {
        1 => "DualShock 4 (PS4)",
        2 => "DualSense",
        3 => "DualSense Edge",
        _ => "PlayStation",
    }
}

pub(super) fn options(mut add: impl FnMut(&str, &str)) {
    let selected = choice();
    for id in 1..=3 {
        let mark = if selected == id { "✓" } else { "　" };
        let label = name(id);
        add(&format!("{mark}  {label}"), &format!("psmodel:{id}"));
    }
}

pub(super) fn select(value: &str) -> Result<(), String> {
    let model = match value.parse::<i32>() {
        Ok(n @ 1..=3) => n,
        _ => return Err("请选择有效的 PS 手柄型号".into()),
    };
    if model != choice() {
        update_setting(&root().join("Data"), KEY, model.into())?;
        CHOICE.store(model, Ordering::Relaxed);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn legacy_auto_and_invalid_choices_default_to_ds4() {
        for i in 1..=3 {
            assert_eq!(decode(&json!(i)), i);
        }
        for bad in [json!(0),json!(null), json!("2"), json!(false), json!(-1), json!(4)] {
            assert_eq!(decode(&bad), 1);
        }
        assert_eq!(name(3), "DualSense Edge");
    }
}

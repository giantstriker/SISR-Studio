use super::{prefs, root, update_setting};
use std::sync::{
    LazyLock,
    atomic::{AtomicI32, Ordering},
};

const KEY: &str = "PSModel";
static CHOICE: LazyLock<AtomicI32> = LazyLock::new(|| AtomicI32::new(decode(&prefs()[KEY])));

fn decode(value: &serde_json::Value) -> i32 {
    match value.as_i64() {
        Some(n @ 0..=3) => n as i32,
        _ => 0,
    }
}

pub(super) fn choice() -> i32 {
    CHOICE.load(Ordering::Relaxed)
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
    for id in 0..=3 {
        let mark = if selected == id { "✓" } else { "　" };
        let label = if id == 0 { "自动识别" } else { name(id) };
        add(&format!("{mark}  {label}"), &format!("psmodel:{id}"));
    }
}

pub(super) fn select(value: &str) -> Result<(), String> {
    let model = match value.parse::<i32>() {
        Ok(n @ 0..=3) => n,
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
    fn only_known_ps_choices_override_auto() {
        for i in 0..=3 {
            assert_eq!(decode(&json!(i)), i);
        }
        for bad in [json!(null), json!("2"), json!(false), json!(-1), json!(4)] {
            assert_eq!(decode(&bad), 0);
        }
        assert_eq!(name(3), "DualSense Edge");
    }
}

//! Offline game-panel snapshots and a real pointer round-trip on the shared
//! simple-layout view. No registration, foreground activation or Steam writes.
use crate::{Editor, Studio};
use slint::Model;
use std::cell::RefCell;
use std::rc::Rc;

pub(super) fn check(
    w: &Studio,
    data: &Rc<RefCell<Editor>>,
    shot: &impl Fn(&str) -> Result<(), Box<dyn std::error::Error>>,
    click: &impl Fn(f32, f32),
) -> Result<(), Box<dyn std::error::Error>> {
    let (game, id, name, file, status, sync, loaded) = (
        w.get_game_mode(),
        w.get_layout_game_id(),
        w.get_game(),
        w.get_file(),
        w.get_status(),
        w.get_sync_result(),
        w.get_layout_loaded(),
    );
    let original = data.borrow().profile.text.clone();
    let act = |id: &str| w.invoke_operate(id.into(), 0);
    let tap = |id: &str| {
        let t = w
            .get_tiles()
            .iter()
            .find(|t| t.action == id)
            .unwrap_or_else(|| panic!("game panel lacks {id}"));
        click((t.x + t.w / 2) as f32, (t.y + t.h / 2) as f32);
    };
    let has = |id: &str| w.get_tiles().iter().any(|t| t.action == id);
    act("closequick");
    w.set_panel_app(480);
    w.set_panel_name("Spacewar".into());
    w.set_game("Spacewar".into());
    w.set_layout_game_id(480);
    w.set_game_mode(true);
    w.set_layout_loaded(true);
    w.set_file("gamepad.vdf".into());
    w.set_sync_result(3);
    w.set_status("游戏模式跟随前台游戏".into());
    shot("game-panel.png")?;
    assert!(
        !has("more")
            && has("files")
            && has("overview")
            && has("layoutedit:global")
            && has("layoutedit:menus")
            && !has("native")
    );
    assert!(has("panelback") && has("apply") && has("sets") && !has("nav:3") && !has("quit"));
    tap("overview");
    assert!(has("overview:close") && !has("le:done"));
    tap("overview:close");
    tap("pad:15");
    tap("layoutedit:trigger");
    assert!(has("le:nav:gyro") && !has("native"));
    assert!(has("le:tab:1"));
    tap("le:tab:1");
    assert!(has("le:slide:2"));
    tap("le:done");
    act("closequick");
    assert!(!w.get_modal());
    assert_eq!(data.borrow().profile.text, original);
    act("selectgame:42");
    act("nav:3");
    assert_eq!((w.get_layout_game_id(), w.get_page()), (480, 0));
    w.invoke_hot("下方键".into());
    shot("game-panel-quick.png")?;
    assert!(has("macro") && has("qsystem"));
    assert!(!has("shift:key:button_diamond") && !has("shift:mode:button_diamond"));
    tap("shift:toggle:button_diamond");
    assert!(has("shift:button:右肩键") && !has("shift:choose:0") && !w.get_modal());
    tap("shift:button:右肩键");
    assert!(has("shift:button:右肩键") && !has("shift:choose:0"));
    tap("shift:mode:button_diamond");
    assert!(
        has("shift:key:button_diamond") && has("shift:choose:0") && !has("shift:button:右肩键")
    );
    act("escape");
    assert!(!w.get_modal() && !w.get_panel_return() && has("macro"));
    assert!(!has("shift:key:button_diamond") && !has("shift:mode:button_diamond"));
    assert_eq!(data.borrow().profile.text, original);
    tap("macro");
    assert!(w.get_timeline());
    shot("game-panel-macro.png")?;
    act("panelback");
    assert!(w.get_panel_return() && w.get_timeline());
    w.set_panel_return(false);
    act("escape");
    assert!(!w.get_timeline());
    act("closequick");
    w.set_panel_prompt(2);
    shot("game-panel-pending.png")?;
    act("clear");
    act("global");
    assert!(w.get_game_mode() && w.get_panel_prompt() == 2);
    w.set_game_mode(false);
    w.set_panel_prompt(1);
    shot("game-panel-choice.png")?;
    tap("panelglobal");
    assert!(!w.get_game_mode() && w.get_panel_prompt() == 0);
    tap("panelback");
    assert!(w.get_panel_return());
    w.set_panel_return(false);
    act("escape");
    assert!(w.get_panel_return());
    w.set_panel_return(false);
    w.set_panel_app(0);
    w.set_panel_name("".into());
    w.set_game_mode(game);
    w.set_layout_game_id(id);
    w.set_game(name);
    w.set_file(file);
    w.set_status(status);
    w.set_sync_result(sync);
    w.set_layout_loaded(loaded);
    assert_eq!(original, data.borrow().profile.text);
    Ok(())
}

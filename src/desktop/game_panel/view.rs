use super::super::*;
use super::{CHOOSE, ENTER};

pub(in crate::desktop) fn settings(f: &mut Frame, u: &Studio, x: i32, y: i32, width: i32) {
    let right = x + width;
    let recording = u.get_panel_recording();
    f.boxy(x, y, width, 46, SURF);
    f.text(x + 17, y + 12, 125, 22, "允许呼出的范围", 13, WHITE);
    let scope = crate::i18n::tr(super::SCOPES[u.get_panel_scope() as usize]);
    f.btn(x + 140, y + 8, 205, 30, format!("{scope}   ▼"), "panelscope", KEY).verbatim = true;
    f.btn(x + 352, y + 8, 104, 30, "管理游戏", "customgames", KEY);
    let hint = if recording { "Esc 取消" } else if u.get_panel_conflict() {
        "快捷键被占用"
    } else { "浮窗快捷键" };
    if width >= 940 { f.text(x + 461, y + 12, width - 827, 22, hint, 12,
        if u.get_panel_conflict() { 0xf4b556 } else { WHITE }).align = 2; }
    let label = if recording { crate::i18n::tr("等待按键…") } else { super::window::label() };
    f.btn(right - 355, y + 8, 172, 30, label, "panelrecord", if recording { BLUE } else { KEY }).verbatim = true;
    f.btn(right - 175, y + 8, 98, 30, "恢复默认", "paneldefault", KEY);
    f.toggle(right - 57, y + 13, u.get_panel_enabled(), "gamepanel");
}

pub(in crate::desktop) fn header(f: &mut Frame, u: &Studio, d: &Desk) {
    let (w, h) = (f.w, f.h);
    let game = u.get_game_mode();
    f.tile(0, 0, w, 44, BASE);
    f.tile(0, 0, w, 2, BLUE);
    f.tile(0, 44, w, 1, EDGE);
    f.tile(0, 45, 188, h - 74, SIDE);
    f.tile(188, 45, 1, h - 74, EDGE);
    let logo = f.tile(14, 9, 28, 28, 0);
    logo.kind = 1;
    logo.photo = u.get_brand();
    f.text(51, 2, 130, 42, "SISR Studio", 14, WHITE).bold = true;
    f.tile(188, 12, 1, 22, EDGE);
    f.dot(207, 20, CYAN);
    if !game {
        super::super::shell_view::mapping_switch(f, u, w - 734);
    }
    let title = f.text(222, 2, w - if game { 732 } else { 960 }, 42, u.get_panel_name(), 15, WHITE);
    title.verbatim = true;
    title.bold = true;
    let label = if game {
        crate::i18n::tr("Steam 原生输入")
    } else {
        format!("{} · {}",crate::i18n::tr("全局输出"),crate::pads::model_name(selected_output(u)))
    };
    f.text(
        w - 506,
        2,
        178,
        42,
        label,
        12,
        if game { CYAN } else { 0xf4b556 },
    )
    .align = 2;
    f.btn(w - 322, 10, 179, 26, super::window::label(), "panelback", ROW)
        .font = 12;
    f.btn(w - 136, 8, 122, 30, if u.get_panel_app() == -1 { "返回应用" } else { "返回游戏" }, "panelback", BLUE)
        .bold = true;

    f.text(16, 56, 160, 23, "游戏内浮窗", 11, CYAN).bold = true;
    f.tile(0, 84, 188, 38, 0x2a4056);
    f.tile(0, 89, 3, 28, BLUE);
    f.icon(10, 84, 27, 38, "\u{e7fc}", "", WHITE);
    f.text(42, 84, 139, 38, "按键映射", 13, WHITE).bold = true;
    f.text(16, 135, 160, 20, d.document_owner(u), 12, CYAN).verbatim=true;
    let file = f.text(16, 156, 160, 22, u.get_file(), 13, WHITE);
    file.verbatim = true;
    file.bold = true;
    if game {
        f.text(
            16,
            179,
            165,
            19,
            format!("AppID  {}", u.get_panel_app()),
            11,
            DIM,
        )
        .verbatim = true;
    } else {
        f.text(16, 179, 165, 19, "全局模式", 11, 0xf4b556);
    }
    f.text(16, 201, 158, 23, document::file_state(u), 12, if u.get_dirty(){0xf4b556}else{INK});
    f.btn(15, 228, 158, 30, document::steam_state(u), "details", ROW).font=12;
    let tip = if u.get_dirty() && !u.get_syncing() {
        "返回不会保存，修改留在编辑器中。"
    } else if u.get_dirty() && !document::copy_only(u) {
        "实时同步已开启，返回不会暂停同步。"
    } else if u.get_document_kind()=="shared" {
        "与游戏模式共用，保存会改动游戏原布局。"
    } else if d.custom_active(u) {
        "关闭浮窗后，游戏在前台时仍用此布局。"
    } else if u.get_panel_app()==-1 {
        "可从左上角为此游戏关联布局。"
    } else { "在游戏中按一次映射键验证效果。" };
    f.text(16,265,156,57,tip,12,DIM).kind=21;
    if let Some(home)=d.return_label(u) {
        let t=f.text(16,322,156,42,home,11,CYAN);
        t.kind=21;
        t.verbatim=true;
    } else if d.shared_count(u)>1 {
        f.text(16,322,156,42,"此布局关联了多个游戏",11,CYAN).kind=21;
    }
    if !document::copy_only(u) {
        let (label, action)=if d.return_after_apply.is_some() {("等待确认 · 留在此页","stay")} else {("应用并返回","applyreturn")};
        f.btn(15,368,158,32,label,action,KEY).font=12;
    }
    f.tile(15, 412, 158, 1, EDGE);
    for (n, (key, label, action)) in [
        ("Ctrl+S", document::shortcut(u), "apply"),
        ("Ctrl+Z", "撤销", "undo"),
        ("Ctrl+Y", "重做", "redo"),
        ("Esc", "返回", "escape"),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 421 + n as i32 * ((h - 612) / 4).clamp(25,34);
        f.btn(15, y, 49, 23, key, action, ROW).font = 11;
        f.text(70, y, 112, 23, label, 11, INK);
    }
}

pub(in crate::desktop) fn prompt(f: &mut Frame, u: &Studio) {
    let choose = matches!(u.get_panel_prompt(), CHOOSE | ENTER);
    let (width, height) = (662, 246);
    let (x, y) = ((f.w - width) / 2, (f.h - height) / 2);
    f.tile(0, 0, f.w, f.h, 0xc4070e18).action = "block".into();
    f.boxy(x, y, width, height, 0x18212d).action = "block".into();
    f.tile(x + 1, y + 1, width - 2, 3, BLUE);
    f.text(x + 22, y + 15, width - 44, 24, "游戏内浮窗", 12, CYAN);
    let t = f.text(
        x + 22,
        y + 42,
        width - 44,
        36,
        u.get_panel_name(),
        20,
        WHITE,
    );
    t.bold = true;
    t.verbatim = true;
    let (title, detail) = if choose {
        (
            "当前使用全局布局",
            "切换到游戏模式将停止全局输出，并载入此游戏的布局。",
        )
    } else {
        (
            "已保留当前布局",
            "请先完成上一个布局的编辑或等待同步结束，再重试。",
        )
    };
    f.text(x + 23, y + 87, width - 46, 22, title, 14, WHITE)
        .bold = true;
    f.text(x + 23, y + 113, width - 46, 24, detail, 12, INK);
    f.text(x + 23, y + 139, width - 46, 22, u.get_status(), 11, DIM);
    f.tile(x + 22, y + 174, width - 44, 1, EDGE);
    f.btn(x + 22, y + 191, 123, 34, "返回游戏", "panelback", ROW);
    if choose {
        f.btn(
            x + 164,
            y + 191,
            229,
            34,
            "保留全局输出并编辑",
            "panelglobal",
            BLUE,
        );
        f.btn(
            x + 402,
            y + 191,
            238,
            34,
            "停止全局输出，改用游戏模式",
            "panelgame",
            KEY,
        );
    } else {
        f.btn(x + 470, y + 191, 170, 34, "重试", "panelretry", BLUE);
    }
}

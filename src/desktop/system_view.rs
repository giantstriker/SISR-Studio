//! Shared Steam system and camera bindings for the quick and full pickers.
use super::*;

pub(super) fn dialog(f: &mut Frame, u: &Studio, p: &Profile) {
    let (x, y) = f.dialog(852, 482, "系统 / 视角");
    let current = p
        .command_label(u.get_set_index() as usize, u.get_selected() as usize)
        .0;
    let output_name = u
        .get_rows()
        .row_data(u.get_selected() as usize)
        .map(|row| mapping_caption(display_mode(u), &row.output))
        .unwrap_or_else(|| "未绑定".into());
    let name = input_title(u.get_mode(), &u.get_input_name());
    let press = edit::LABELS[u.get_trigger_index().clamp(0, 5) as usize];
    f.text(
        x + 20,
        y + 43,
        400,
        24,
        format!("{name}    ·    {press}"),
        13,
        INK,
    );
    f.text(
        x + 420,
        y + 43,
        412,
        24,
        format!("当前输出    {output_name}"),
        12,
        DIM,
    )
    .align = 2;
    grid(f, x + 20, y + 78, 812, &current);
    f.tile(x + 20, y + 422, 812, 1, EDGE);
    f.text(
        x + 20,
        y + 436,
        690,
        30,
        "选择指令即可绑定到当前按键。按 Esc 取消。",
        12,
        DIM,
    );
    f.btn(x + 742, y + 436, 90, 30, "取消", "dismiss", KEY);
}

pub(super) fn grid(f: &mut Frame, x: i32, y: i32, w: i32, selected: &str) {
    for (label, dy) in [("系统指令", 0), ("视角指令", 243)] {
        f.text(x, y + dy, 80, 25, label, 14, CYAN).bold = true;
        f.tile(x + 72, y + dy + 13, w - 72, 1, EDGE);
    }
    for (i, (label, command)) in picker::system_view().enumerate() {
        let camera = i >= picker::SYSTEM.len();
        let (cols, j, top, height) = if camera {
            (3, (i - picker::SYSTEM.len()) as i32, 278, 50)
        } else {
            (4, i as i32, 35, 42)
        };
        let col_id = j % cols;
        let start = col_id * (w + 8) / cols;
        let end = (col_id + 1) * (w + 8) / cols - 8;
        let active = selected.eq_ignore_ascii_case(command);
        let button = f.btn(
            x + start,
            y + top + (j / cols) * (height + 8),
            end - start,
            height,
            label,
            format!("syscmd:{i}"),
            if active { BLUE } else { 0x303b49 },
        );
        button.font = 13;
        button.bold = active || camera;
        if !active && command == "controller_action quit_application" {
            button.ink = col(0xffb197);
        }
    }
}

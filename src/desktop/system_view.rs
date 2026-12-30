//! The side pane and the timeline share the same list of Steam commands.
use super::*;

pub(super) fn grid(f: &mut Frame, (x, y, w, h): (i32, i32, i32, i32), selected: &str) {
    let columns = if w > 600 { 4usize } else { 2 };
    let rows = picker::SYSTEM.len().div_ceil(columns) as i32;
    let pitch = ((h - 5) / (rows + 1)).clamp(22, 48);
    let y = y + (h - (rows + 1) * pitch - 5).max(0) / 2;
    for (i, (label, command)) in picker::system_view().enumerate() {
        let camera = i >= picker::SYSTEM.len();
        let (cols, j, top) = if camera {
            (3, (i - picker::SYSTEM.len()) as i32, rows * pitch + 5)
        } else {
            (columns as i32, i as i32, 0)
        };
        let height = pitch - 4;
        let col_id = j % cols;
        let start = col_id * (w + 5) / cols;
        let end = (col_id + 1) * (w + 5) / cols - 5;
        let active = selected.eq_ignore_ascii_case(command)
            || (camera && picker::camera_index(selected) == Some(i - picker::SYSTEM.len()))
            || (command == picker::PLAYER_NUMBER && picker::player_number(selected).is_some());
        let label = if active && camera {
            picker::system_view_label(selected).unwrap_or(label)
        } else {
            label
        };
        let button = f.btn(
            x + start,
            y + top + (j / cols) * pitch,
            end - start,
            height,
            label,
            format!("syscmd:{i}"),
            if active { BLUE } else { 0x303b49 },
        );
        button.font = if w > 600 { 13 } else { 12 };
        button.bold = active || camera;
        if !active && command == "controller_action quit_application" {
            button.ink = col(0xffb197);
        }
    }
}

//! Real input devices, independent of the virtual output family.
use super::*;
use crate::i18n::tr;

pub(super) const HEIGHT: i32 = 36;
const CHANGED: &str = "手柄列表已变化，请重新选择";
const BUSY: &str = "请先完成当前编辑和同步，再切换手柄";
type Choice = (String, String, bool);

fn label(index: usize, name: &str) -> String {
    format!("{} · {}", index + 1, tr(name))
}

fn draw(f: &mut Frame, width: i32, devices: &[Choice], revision: u64, page: Option<(u64, usize)>) {
    let y = f.h - 101 - HEIGHT;
    let right = 189 + width - 10;
    f.tile(189, y, width, HEIGHT, SURF);
    f.tile(189, y, width, 1, EDGE);
    f.text(202, y, 90, HEIGHT, "手柄选择", 12, WHITE).bold = true;
    let mut left = 296;
    let mut room = right - left;
    if devices.is_empty() {
        f.text(left, y, room, HEIGHT, "等待连接真实手柄", 12, DIM);
        return;
    }
    let paging = devices.len() > (room / 156).max(1) as usize;
    if paging {
        left += 34;
        room -= 68;
    }
    let per_page = (room / 156).max(1) as usize;
    let active = devices.iter().position(|d| d.2).unwrap_or(0);
    let first = page
        .filter(|(r, _)| *r == revision)
        .map_or(active, |(_, i)| i)
        .min(devices.len() - 1)
        / per_page
        * per_page;
    let end = (first + per_page).min(devices.len());
    if paging {
        let prev = if first == 0 {
            devices.len() - 1
        } else {
            first - 1
        };
        let next = if end == devices.len() { 0 } else { end };
        for (x, text, index) in [(left - 34, "‹", prev), (right - 28, "›", next)] {
            f.btn(
                x,
                y + 5,
                28,
                26,
                text,
                format!("physicalpage:{revision}:{index}"),
                KEY,
            )
            .help_key = "physicalpage".into();
        }
    }
    let span = (room / per_page.min(devices.len()) as i32).min(218);
    for index in first..end {
        let (_, name, selected) = &devices[index];
        let x = left + (index - first) as i32 * span;
        let text = label(index, name);
        let title = if *selected {
            format!("●  {text}")
        } else {
            text
        };
        let t = f.btn(
            x,
            y + 5,
            span - 6,
            26,
            title,
            format!("physicalpick:{revision}:{index}"),
            if *selected { BLUE } else { KEY },
        );
        t.font = 12;
        t.verbatim = true;
        t.help_key = "physicalpick".into();
    }
    let x = left + (end - first) as i32 * span + 6;
    if !paging && right - x >= 180 {
        f.text(x, y, right - x, HEIGHT, "仅激活的手柄参与映射", 11, DIM)
            .align = 2;
    }
}

fn switch_label(devices: &[Choice], index: usize) -> Option<String> {
    let (_, name, false) = devices.get(index)? else {
        return None;
    };
    if devices.len() < 2 {
        return None;
    }
    let next = label(index, name);
    let line = if let Some((n, (_, from, _))) = devices.iter().enumerate().find(|(_, d)| d.2) {
        format!("{}  →  {next}", label(n, from))
    } else {
        next
    };
    Some(line)
}

// A native MessageBox can inherit SW_HIDE when launched through Steam,
// leaving its disabled owner waiting forever. Keep the prompt in our frame.
pub(super) struct Prompt {
    pub(super) key: String,
    line: String,
    version: u64,
    game: bool,
    set: i32,
}

impl Prompt {
    pub(super) fn valid(&self, state: &State, u: &Studio) -> bool {
        self.version == state.borrow().version
            && self.game == u.get_game_mode()
            && self.set == u.get_set_index()
            && !u.get_busy()
    }
    pub(super) fn draw(&self, f: &mut Frame) {
        let w = 552.min(f.w - 48);
        let x = (f.w - w) / 2;
        let y = (f.h + 44 - 212) / 2;
        f.tile(0, 44, f.w, f.h - 44, 0xb0080b11).action = "dismiss".into();
        f.boxy(x, y, w, 212, SURF).action = "block".into();
        f.text(x + 24, y + 16, w - 48, 30, "切换激活手柄？", 19, WHITE)
            .bold = true;
        f.text(x + 24, y + 58, w - 48, 30, self.line.as_str(), 15, CYAN)
            .verbatim = true;
        f.text(
            x + 24,
            y + 96,
            w - 48,
            24,
            "其他手柄将使用原生输入，不应用此映射。",
            13,
            DIM,
        );
        f.tile(x + 24, y + 138, w - 48, 1, EDGE);
        f.btn(x + w - 248, y + 156, 104, 36, "取消", "dismiss", KEY);
        f.btn(
            x + w - 132,
            y + 156,
            108,
            36,
            "确认",
            "physicalconfirm",
            BLUE,
        );
    }
}

impl Desk {
    pub(super) fn physical_row(&self, f: &mut Frame, width: i32) {
        if let Some(inputs) = self.replay_inputs.as_deref() {
            draw(f, width, inputs, 0, None);
            return;
        }
        let revision = crate::physical::revision();
        draw(
            f,
            width,
            &crate::physical::choices(),
            revision,
            self.physical_page,
        );
    }

    pub(super) fn physical_action(
        &mut self,
        u: &Studio,
        state: &State,
        key: &str,
        value: &str,
    ) -> Result<(), String> {
        if self.replay_inputs.is_some()
            || u.get_page() != 0
            || u.get_timeline()
            || (key != "physicalconfirm" && u.get_modal())
            || u.get_panel_prompt() != 0
        {
            return Ok(());
        }
        let (r, i) = value.split_once(':').ok_or(CHANGED)?;
        let revision = r.parse::<u64>().map_err(|_| CHANGED)?;
        let index = i.parse::<usize>().map_err(|_| CHANGED)?;
        let devices = crate::physical::choices();
        let (id, _, selected) = devices.get(index).ok_or(CHANGED)?;
        if revision != crate::physical::revision() {
            return Err(CHANGED.into());
        }
        if key == "physicalpage" {
            self.physical_page = Some((revision, index));
            return Ok(());
        }
        if *selected {
            return Ok(());
        }
        let ready = || {
            let ed = state.borrow();
            let live = self.live.borrow();
            !u.get_dirty()
                && !u.get_document_changed()
                && !ed.sync_blocked
                && ed.base == ed.profile.text
                && !live.pending_write()
                && !live.editing_in_steam()
                && self.edit.is_empty()
                && !self.listen
                && u.get_entry().is_empty()
                && !u.get_stopping()
                && u.get_target_mode() < 0
                && !crate::hid::switcher::transitioning()
        };
        if !ready() {
            return Err(BUSY.into());
        }
        if key != "physicalconfirm" && devices.len() > 1 {
            self.physical_prompt = Some(Prompt {
                key: value.into(),
                line: switch_label(&devices, index).ok_or(CHANGED)?,
                version: state.borrow().version,
                game: u.get_game_mode(),
                set: u.get_set_index(),
            });
            return Ok(());
        }
        crate::physical::choose(id)?;
        self.physical_page = None;
        self.clear_layout(u);
        self.shifts.clear();
        u.set_input_name("".into());
        u.set_selected(-1);
        u.set_paused_input(-1);
        u.set_status("已请求切换手柄".into());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pads(n: usize) -> Vec<Choice> {
        (0..n)
            .map(|i| (format!("id{i}"), "DualSense".into(), i == 0))
            .collect()
    }
    #[test]
    fn switching_requires_confirmation_only_for_a_different_pad_with_peers() {
        let mut devices = pads(2);
        assert!(switch_label(&devices, 0).is_none());
        let line = switch_label(&devices, 1).unwrap();
        assert!(line.contains("1 · DualSense") && line.contains("2 · DualSense"));
        assert!(switch_label(&devices, 2).is_none());
        let mut f = Frame {
            w: 1120,
            h: 720,
            ..Default::default()
        };
        Prompt {
            key: "42:1".into(),
            line,
            version: 1,
            game: false,
            set: 0,
        }
        .draw(&mut f);
        for action in ["dismiss", "physicalconfirm"] {
            assert!(f.v.iter().any(|t| t.action == action && t.w > 0 && t.h > 0));
        }
        devices.remove(0);
        assert!(switch_label(&devices, 0).is_none());
    }
    #[test]
    fn narrow_dock_paginates_without_overlapping_the_signal_rows() {
        let mut f = Frame {
            w: 1120,
            h: 720,
            ..Default::default()
        };
        draw(&mut f, 496, &pads(7), 42, Some((42, 6)));
        assert!(f.v.iter().any(|t| t.action == "physicalpick:42:6"));
        assert!(f.v.iter().any(|t| t.action == "physicalpage:42:0"));
        for tile in f.v {
            assert!(
                tile.x >= 189 && tile.x + tile.w <= 685 && tile.y >= 583 && tile.y + tile.h <= 619
            );
        }
    }
}

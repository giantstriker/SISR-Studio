//! Optional UI-thread diagnostics. Only the first tick checks for the flag.
//! No filenames, device names, mappings, IDs or individual keyboard actions
//! leave the process. Row letters describe categories, not the bound keys.
use crate::ui::{SignalChip, Studio};
use slint::{Model, ModelRc, SharedString};
use std::{
    cell::RefCell,
    fs::{File, OpenOptions},
    io::Write,
    time::{Duration, Instant},
};

thread_local! {
    static LOG: RefCell<Option<Sampler>> = RefCell::new(Sampler::open());
}

#[derive(Default)]
struct Row {
    model: ModelRc<SignalChip>,
    revision: u64,
    summary: String,
}
impl Row {
    fn update(&mut self, model: ModelRc<SignalChip>) {
        if self.model == model {
            return;
        }
        self.model = model;
        self.revision += 1;
        self.summary.clear();
        for chip in self.model.iter().take(32) {
            self.summary.push(if chip.keyboard {
                'K'
            } else if chip.mouse {
                'M'
            } else if chip.preview {
                'P'
            } else {
                'V'
            });
            self.summary.push(if chip.held { '+' } else { '-' });
        }
    }
}

struct Sampler {
    file: File,
    start: Instant,
    last: Instant,
    previous: String,
    layout: Option<(SharedString, i32)>,
    layout_number: u64,
    physical: Row,
    output: Row,
    bytes: u64,
    next_flag_check: Instant,
}
impl Sampler {
    fn open() -> Option<Self> {
        let dir = crate::root().join("Data");
        let flag = dir.join("live-rows.flag");
        if !flag.is_file() || flag.is_symlink() {
            return None;
        }
        let path = dir.join("live-rows.log");
        if path.is_symlink() {
            return None;
        }
        let mut file = OpenOptions::new()
            .append(true)
            .create(true)
            .open(path)
            .ok()?;
        let bytes = file.metadata().ok()?.len();
        if bytes >= 4 * 1024 * 1024 {
            return None;
        }
        writeln!(file, "# start ms=elapsed mode=0:Xbox/1:PS/2:NS btn=pressed-bitmask stick=tenths rows=revision:chips V=virtual-readback P=pad-preview K=keyboard-preview M=mouse-preview +=held -=released").ok()?;
        let start = Instant::now();
        Some(Self {
            file,
            start,
            last: start,
            previous: String::new(),
            layout: None,
            layout_number: 0,
            physical: Row::default(),
            output: Row::default(),
            bytes,
            next_flag_check: start,
        })
    }
    fn sample(&mut self, w: &Studio) -> std::io::Result<()> {
        let now = Instant::now();
        if now >= self.next_flag_check {
            self.next_flag_check = now + Duration::from_secs(1);
            if !crate::root().join("Data/live-rows.flag").is_file() {
                return Err(std::io::ErrorKind::Interrupted.into());
            }
        }
        let layout = (w.get_file(), w.get_layout_game_id());
        if self.layout.as_ref() != Some(&layout) {
            self.layout = Some(layout);
            self.layout_number += 1;
        }
        self.physical.update(w.get_physical_signals());
        self.output.update(w.get_signals());
        let pressed = w
            .get_pressed()
            .iter()
            .take(32)
            .enumerate()
            .fold(0u32, |bits, (i, held)| bits | (u32::from(held) << i));
        let axes = [
            w.get_left_x(),
            w.get_left_y(),
            w.get_right_x(),
            w.get_right_y(),
        ]
        .map(|v| (v.clamp(-1., 1.) * 10.).round() as i8);
        let line = format!(
            "scope={} mode={} layout={} set={} bindings={} dirty={} sync={} monitor={} running={} stopping={} paused={} stage={} active={} seen={} pads={} virtual_model={} readback={} btn={pressed:08X} stick={axes:?} touch={}{}{} mouse_sticks={} physical={}:{} virtual={}:{}",
            if w.get_game_mode() { "game" } else { "global" },
            w.get_mode(),
            self.layout_number,
            w.get_set_index(),
            w.get_rows().row_count(),
            w.get_dirty(),
            w.get_sync_result(),
            w.get_monitor(),
            w.get_running(),
            w.get_stopping(),
            w.get_paused(),
            w.get_output_stage(),
            w.get_output_active(),
            w.get_output_seen(),
            w.get_physical_count(),
            w.get_virtual_model(),
            w.get_virtual_readback(),
            w.get_touch_left() as u8,
            w.get_touch_right() as u8,
            w.get_touch_click() as u8,
            w.get_mouse_sticks(),
            self.physical.revision,
            self.physical.summary,
            self.output.revision,
            self.output.summary,
        );
        let now = Instant::now();
        if line != self.previous || now.duration_since(self.last) >= Duration::from_secs(2) {
            writeln!(
                self.file,
                "ms={} {line}",
                now.duration_since(self.start).as_millis()
            )?;
            self.bytes += line.len() as u64 + 24;
            self.previous = line;
            self.last = now;
        }
        Ok(())
    }
}

pub fn tick(w: &Studio) {
    LOG.with(|cell| {
        let mut recorder = cell.borrow_mut();
        if let Some(log) = recorder.as_mut()
            && (log.sample(w).is_err() || log.bytes >= 4 * 1024 * 1024)
        {
            *recorder = None;
        }
    });
}

//! Keep a small account of simultaneous changes. Never retain either layout's
//! full text here and never use these labels or the copy as a sync target.
use crate::{Editor, profile::Profile};
use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Selection {
    Local,
    Disk,
    Paused,
}

pub(crate) struct Revision {
    pub time: Option<SystemTime>,
    pub bytes: usize,
    pub example: String,
}

pub(crate) struct Conflict {
    pub local: Revision,
    pub disk: Revision,
    pub selection: Selection,
    pub copy: Option<PathBuf>,
}

fn revision(
    time: Option<SystemTime>,
    text: &str,
    doc: Option<&Profile>,
    base: Option<&Profile>,
) -> Revision {
    // Report one real edited binding. Settings-only changes may not have
    // a corresponding row. Don't guess which button was edited in that case.
    let mut example = String::new();
    if let (Some(profile), Some(original)) = (doc, base) {
        'sets: for set in &profile.sets {
            let Some(old) = original.sets.iter().find(|s| s.id == set.id) else {
                continue;
            };
            for (a, b) in set.rows.iter().zip(&old.rows) {
                if a.source == b.source
                    && a.trigger == b.trigger
                    && a.output != b.output
                    && !a.output.is_empty()
                {
                    example = format!("{} → {}", a.source, a.output)
                        .chars()
                        .take(100)
                        .map(|c| if c.is_control() { ' ' } else { c })
                        .collect();
                    break 'sets;
                }
            }
        }
    }
    Revision {
        time,
        bytes: text.len(),
        example,
    }
}

impl Conflict {
    pub(crate) fn new(
        ed: &Editor,
        text: &str,
        parsed: Option<&Profile>,
        remote: Option<SystemTime>,
    ) -> Self {
        let base = Profile::parse(ed.base.clone()).ok();
        Self {
            local: revision(
                ed.edited_at,
                &ed.profile.text,
                Some(&ed.profile),
                base.as_ref(),
            ),
            disk: revision(remote, text, parsed, base.as_ref()),
            selection: Selection::Paused,
            copy: None,
        }
    }
    pub(crate) fn preserve(
        &mut self,
        root: &Path,
        name: &str,
        text: &str,
        draft: bool,
    ) -> Result<(), String> {
        fs::create_dir_all(root).map_err(|e| e.to_string())?;
        let tag = if draft { "draft" } else { "disk" };
        let leaf = Path::new(name)
            .file_name()
            .ok_or("缺少映射文件")?
            .to_string_lossy();
        let copy = root.join(format!(
            "{tag}-{}-{}-{leaf}",
            std::process::id(),
            crate::version()
        ));
        super::write_file(&copy, text)?;
        self.copy = Some(copy);
        Ok(())
    }
}

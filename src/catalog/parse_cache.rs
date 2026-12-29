//! Share the result of read-only inventory parsing with the editor.
//! A path, timestamp, or file size can never prove a hit. Callers still
//! obtain the current bytes, check links, account, destination and MS mode,
//! and create fresh history and delay guards at every selection.
use crate::profile::Profile;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

const MAX_ENTRIES: usize = 32;
const MAX_BYTES: usize = 1024 * 1024;
struct Entry {
    data: Arc<Profile>,
    size: usize,
}

fn footprint(profile: &Profile) -> usize {
    std::mem::size_of::<Profile>()
        + profile.text.capacity()
        + profile.controller.capacity()
        + profile.sets.capacity() * std::mem::size_of::<crate::profile::Set>()
        + profile
            .sets
            .iter()
            .map(|set| {
                set.id.capacity()
                    + set.title.capacity()
                    + set.rows.capacity() * std::mem::size_of::<crate::profile::Binding>()
                    + set
                        .rows
                        .iter()
                        .map(|r| r.source.capacity() + r.trigger.capacity() + r.output.capacity())
                        .sum::<usize>()
            })
            .sum::<usize>()
}

#[derive(Default)]
struct Cache(VecDeque<Entry>);
impl Cache {
    fn get(&mut self, text: &str) -> Option<Arc<Profile>> {
        let index = self.0.iter().position(|e| e.data.text == text)?;
        let hit = self.0.remove(index)?;
        let result = hit.data.clone();
        self.0.push_front(hit);
        Some(result)
    }

    fn insert(&mut self, data: Arc<Profile>, size: usize) {
        if size > MAX_BYTES / 4 || self.get(&data.text).is_some() {
            return;
        }
        let mut bytes = size + self.0.iter().map(|entry| entry.size).sum::<usize>();
        while self.0.len() >= MAX_ENTRIES || bytes > MAX_BYTES {
            let Some(old) = self.0.pop_back() else { break };
            bytes -= old.size;
        }
        self.0.push_front(Entry { data, size });
    }
}

static PARSED: Mutex<Cache> = Mutex::new(Cache(VecDeque::new()));

/// The background scanner only needs to validate the mapping. Avoid
/// copying its parsed rows until an editor actually needs its own copy.
pub(super) fn parsed(text: String) -> Result<Arc<Profile>, String> {
    if text.len() > MAX_BYTES / 4 {
        return Profile::parse(text).map(Arc::new);
    }
    if let Some(hit) = PARSED.try_lock().ok().and_then(|mut c| c.get(&text)) {
        return Ok(hit);
    }
    let data = Arc::new(Profile::parse(text)?);
    let size = footprint(&data);
    if let Ok(mut cache) = PARSED.try_lock() {
        cache.insert(data.clone(), size);
    }
    Ok(data)
}

pub(crate) fn open_profile(text: String) -> Result<Profile, String> {
    parsed(text).map(Arc::unwrap_or_clone)
}

#[test]
fn only_identical_content_is_reused_and_edits_are_independent() {
    let mut cache = Cache::default();
    let raw = include_str!("../../templates/gamepad.vdf");
    let profile = Arc::new(Profile::parse(raw.to_owned()).unwrap());
    let bytes = footprint(&profile);
    cache.insert(profile.clone(), bytes);
    let mut edit = Arc::unwrap_or_clone(cache.get(raw).unwrap());
    edit.sets.clear();
    assert!(!cache.get(raw).unwrap().sets.is_empty());
    let mut other = raw.as_bytes().to_vec();
    other[0] ^= 1;
    assert!(cache.get(std::str::from_utf8(&other).unwrap()).is_none());
    for n in 0..80 {
        let mut variant = (*profile).clone();
        variant.text.push_str(&n.to_string());
        cache.insert(Arc::new(variant), 61000);
    }
    assert!(cache.0.len() <= MAX_ENTRIES);
    assert!(cache.0.iter().map(|e| e.size).sum::<usize>() <= MAX_BYTES);
    assert!(cache.get(raw).is_none());
    cache.insert(profile, MAX_BYTES);
    assert!(cache.get(raw).is_none());
}

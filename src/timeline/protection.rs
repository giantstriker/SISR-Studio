//! Only a macro explicitly saved with extension enabled can authorize a repair.
//! Display names (notably trigger soft pull vs click) and lane caches are not IDs.
use super::{LONG_DELAY, NORMAL_DELAY, Timeline};
use crate::vdf::{Entry, quote, read, read_all};
use serde::{Deserialize, Serialize};
use std::{ops::Range, sync::Arc};

mod storage;
pub use storage::Guard;
#[cfg(test)]
mod tests;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    preset: String,
    parent: String,
    group: String,
    source: String,
    mode: String,
    input: String,
    trigger: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Slot {
    // All binding tokens in native order, plus every non-delay setting.
    shape: String,
    times: [u32; 2],
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    target: Target,
    slots: Vec<Slot>,
}

#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Rules(Arc<Vec<Rule>>);

type Edit = (Range<usize>, u32);
// Steam can shorten two successive presses of the same key to an overlap.
// In that case the received draft cannot be compiled until it is recovered.
pub(super) struct Recovery {
    edits: Vec<Edit>,
    lanes: Vec<Vec<super::Event>>,
    payloads: Vec<String>,
}
impl Recovery {
    pub(super) fn unchanged(&self, t: &Timeline) -> bool {
        self.lanes == t.lanes
            && self.payloads.len() == t.steps.len()
            && self
                .payloads
                .iter()
                .zip(&t.steps)
                .all(|(a, b)| *a == b.payload())
    }
}

struct Snapshot {
    slots: Vec<Slot>,
    spans: Vec<[Option<Range<usize>>; 2]>,
}

fn only<'a>(mut it: impl Iterator<Item = &'a Entry>) -> Option<&'a Entry> {
    let first = it.next()?;
    it.next().is_none().then_some(first)
}

fn document(raw: &str) -> Option<Entry> {
    let mut top = read_all(raw).ok()?;
    if top.len() != 1 {
        return None;
    }
    top.pop()
        .filter(|e| e.name.eq_ignore_ascii_case("controller_mappings") && e.value.is_none())
}

impl Target {
    fn locate(d: &Timeline, preset: &str) -> Option<Self> {
        let root = document(&d.original)?;
        let group = only(root.all("group").filter(|g| g.span.contains(&d.insert)))?;
        let inputs = only(group.all("inputs"))?;
        let key = only(
            inputs
                .children
                .iter()
                .filter(|n| n.span.contains(&d.insert)),
        )?;
        let set = only(root.all("preset").filter(|p| p.text("id") == preset))?;
        let link = only(only(set.all("group_source_bindings"))?.all(group.text("id")))?;
        Some(Self {
            preset: preset.to_owned(),
            parent: set.text("parent_preset").into(),
            group: group.text("id").into(),
            mode: group.text("mode").into(),
            source: link.value.clone()?,
            input: key.name.clone(),
            trigger: d.kind.clone(),
        })
    }

    fn snapshot(&self, root: &Entry) -> Option<Snapshot> {
        if self.preset.is_empty() || self.group.is_empty() {
            return None;
        }
        let set = only(root.all("preset").filter(|p| p.text("id") == self.preset))?;
        let links = only(set.all("group_source_bindings"))?;
        let link = only(links.all(&self.group))?;
        if set.text("parent_preset") != self.parent
            || link.value.as_deref() != Some(self.source.as_str())
            || self.source.split_whitespace().nth(1) != Some("active")
        {
            return None;
        }
        // A newly shared group would change another action set too.
        if root
            .all("preset")
            .flat_map(|p| p.all("group_source_bindings"))
            .flat_map(|l| l.all(&self.group))
            .count()
            != 1
        {
            return None;
        }
        let group = only(root.all("group").filter(|g| g.text("id") == self.group))?;
        if group.text("mode") != self.mode
            || group.all("id").count() != 1
            || set.all("id").count() != 1
        {
            return None;
        }
        let input = only(only(group.all("inputs"))?.all(&self.input))?;
        let acts = only(input.all("activators"))?;
        let mut slots = Vec::new();
        let mut spans = Vec::new();
        for a in acts.all(&self.trigger) {
            let list = only(a.all("bindings"))?;
            if crate::profile::real_bindings(list).next().is_none() {
                return None;
            }
            let mut shape = String::new();
            let mut times = [0; 2];
            let mut fields = [None, None];
            if a.all("settings").count() > 1 {
                return None;
            }
            for child in &a.children {
                if !child.name.eq_ignore_ascii_case("settings") {
                    signature(child, &mut shape);
                    continue;
                }
                if child.value.is_some() {
                    return None;
                }
                shape.push_str("settings{");
                for field in &child.children {
                    let index = match field.name.to_ascii_lowercase().as_str() {
                        "delay_start" | "start_delay" => 0,
                        "delay_end" | "end_delay" => 1,
                        _ => {
                            signature(field, &mut shape);
                            continue;
                        }
                    };
                    if fields[index].is_some() {
                        return None;
                    }
                    let value = field.value.as_ref()?;
                    let ms = value.parse::<u32>().ok()?;
                    if ms > LONG_DELAY || value != &ms.to_string() {
                        return None;
                    }
                    times[index] = ms;
                    fields[index] = Some(field.span.clone());
                }
                shape.push('}');
            }
            slots.push(Slot { shape, times });
            spans.push(fields);
        }
        (!slots.is_empty()).then_some(Snapshot { slots, spans })
    }
}

fn signature(node: &Entry, s: &mut String) {
    s.push_str(&quote(&node.name.to_ascii_lowercase()));
    if let Some(v) = &node.value {
        s.push_str(&quote(v));
    } else {
        s.push('{');
        for c in &node.children {
            signature(c, s);
        }
        s.push('}');
    }
}

impl Rule {
    // None means ambiguous or changed, an empty patch means an exact match.
    fn changes(&self, root: &Entry) -> Option<Vec<Edit>> {
        let now = self.target.snapshot(root)?;
        if self.slots.len() != now.slots.len() {
            return None;
        }
        let mut edits = Vec::new();
        for ((expected, current), spans) in self.slots.iter().zip(now.slots).zip(now.spans) {
            if expected.shape != current.shape {
                return None;
            }
            for ((want, got), span) in expected.times.into_iter().zip(current.times).zip(spans) {
                if want == got {
                    continue;
                }
                if !(NORMAL_DELAY + 1..=LONG_DELAY).contains(&want) || got != NORMAL_DELAY {
                    return None;
                }
                edits.push((span?, want));
            }
        }
        Some(edits)
    }
}

fn patch(text: &str, mut edits: Vec<Edit>) -> Option<String> {
    if edits.is_empty() {
        return None;
    }
    edits.sort_by_key(|(r, _)| r.start);
    let mut out = String::with_capacity(text.len() + edits.len());
    let mut pos = 0;
    for (range, value) in edits {
        out.push_str(text.get(pos..range.start)?);
        pos = range.end;
        match text.get(range)? {
            "\"1000\"" => out.push_str(&quote(&value.to_string())),
            "1000" => out.push_str(&value.to_string()),
            _ => return None,
        }
    }
    out.push_str(&text[pos..]);
    Some(out)
}

impl Rules {
    // An unrelated edit must not discard a manual recovery that was already
    // available. Compare slot contents rather than byte offsets.
    pub(crate) fn retain_after_edit(&mut self, before: &str, raw: &str) {
        if self.0.is_empty() {
            return;
        }
        let root = document(raw);
        let previous = std::cell::OnceCell::new();
        let stable = |rule: &Rule| {
            let Some(new) = root.as_ref() else {
                return false;
            };
            let Some(changes) = rule.changes(new) else {
                return false;
            };
            changes.is_empty()
                || previous
                    .get_or_init(|| document(before))
                    .as_ref()
                    .and_then(|r| rule.target.snapshot(r))
                    .zip(rule.target.snapshot(new))
                    .is_some_and(|(a, b)| a.slots == b.slots)
        };
        if !self.0.iter().all(stable) {
            Arc::make_mut(&mut self.0).retain(stable);
        }
    }

    pub(super) fn revised(&self, d: &Timeline, preset: &str, raw: &str) -> Result<Self, String> {
        // A global editing preference must never make ordinary bindings
        // dependent on a protection file or unique slot identifiers.
        let protect = d.extended
            && d.times()?.iter().any(|&(_, start, duration)| {
                start > super::NORMAL_DELAY || duration > super::NORMAL_DELAY
            });
        if !protect && !d.was_extended {
            return Ok(self.clone());
        }
        let target = Target::locate(d, preset).ok_or("无法唯一定位此宏，请检查操作集和输入组")?;
        let mut next = self.clone();
        let rules = Arc::make_mut(&mut next.0);
        rules.retain(|r| r.target != target);
        if protect {
            let snapshot = document(raw)
                .and_then(|root| target.snapshot(&root))
                .ok_or("此宏的组、触发器或延迟设置存在歧义，未启用保护")?;
            rules.push(Rule {
                target,
                slots: snapshot.slots,
            });
            storage::check_size(rules)?;
        }
        Ok(next)
    }

    pub(super) fn open_for_settings(&self, d: &mut Timeline, preset: &str, allow_long: bool) {
        d.extended = allow_long;
        if allow_long {
            self.open(d, preset);
        }
    }

    fn open(&self, d: &mut Timeline, preset: &str) {
        if self.0.is_empty() {
            return;
        }
        let Some(target) = Target::locate(d, preset) else {
            return;
        };
        let Some(rule) = self.0.iter().find(|r| r.target == target) else {
            return;
        };
        let Some(changes) = read(&d.original).ok().and_then(|root| rule.changes(&root)) else {
            return;
        };
        d.was_extended = true;
        d.extended = true;
        d.recovery = (!changes.is_empty()).then(|| {
            std::rc::Rc::new(Recovery {
                edits: changes,
                lanes: d.lanes.clone(),
                payloads: d.steps.iter().map(|s| s.payload()).collect(),
            })
        });
    }

    // Only a confirmed original followed by a fresh truncation can auto-recover.
    // A sidecar alone can offer manual recovery, never authorize a blind write.
    fn transition(&self, before: &str, after: &str) -> Option<Vec<Edit>> {
        if self.0.is_empty() {
            return None;
        }
        let old = document(before)?;
        let new = document(after)?;
        let mut edits = Vec::new();
        for r in self.0.iter() {
            if r.changes(&old).is_some_and(|v| v.is_empty())
                && let Some(mut patch) = r.changes(&new)
            {
                edits.append(&mut patch);
            }
        }
        (!edits.is_empty()).then_some(edits)
    }
}

impl Timeline {
    pub fn recoverable(&self) -> bool {
        self.recovery.is_some()
    }
    pub(super) fn recover_original(&mut self, p: &crate::profile::Profile) -> Result<(), String> {
        let recovery = self.recovery.as_ref().ok_or("没有可恢复的延迟")?;
        if !recovery.unchanged(self)
            || self.basis.as_deref().unwrap_or(&self.original) != p.text
            || self.layer != p.layer
        {
            return Err("宏已有改动，请取消后重新打开再恢复".into());
        }
        let raw =
            patch(&self.original, recovery.edits.clone()).ok_or("目标字段已变化，请重新检查")?;
        let profile = crate::profile::Profile::parse_selected(raw, self.layer.as_deref())?;
        let pos = self.values.first().ok_or("无可恢复的按键")?.start;
        let root = read(&profile.text)?;
        // The first activator begins before any changed delay, so its start
        // offset is stable even if the new numbers have more digits.
        let acts = root
            .all("group")
            .flat_map(|g| g.all("inputs"))
            .flat_map(|e| &e.children)
            .flat_map(|e| e.all("activators"))
            .flat_map(|a| a.all(&self.kind))
            .find(|a| a.span.start == pos)
            .ok_or("原宏已更改")?;
        let row = profile
            .sets
            .get(self.set)
            .and_then(|s| {
                s.rows
                    .iter()
                    .position(|b| acts.span.contains(&b.span.start))
            })
            .ok_or("找不到对应按键")?;
        let mut draft = Self::load_prepared(&profile, self.set, row)?;
        draft.basis = Some(p.text.as_str().into());
        draft.extended = true;
        draft.was_extended = true;
        draft.default_before_extension = self.default_before_extension.clone();
        *self = draft;
        Ok(())
    }
}

//! Growing text on its way to a thread's copy (E462): the server keeps what each subscriber holds of the texts that
//! still stream in, and a patch carries only what came after, with the length it goes on from.

use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::{Thread, ThreadPatch};
use crate::model::{BackgroundItem, Entry, EntryId, EntryKind, ToolOutput};
use crate::text::Text;
use crate::update::Change;

/// What one copy of a thread holds of the texts that may still grow; none of them by default, so a patch for it
/// carries whole entries.
#[derive(Debug, Clone, Default)]
pub struct Held {
    entries: HashMap<EntryId, Entry>,
    background: Option<Arc<Vec<BackgroundItem>>>,
}

/// What came after the first `from` bytes of an entry's text.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Growth {
    #[serde(rename = "entry")]
    id: EntryId,
    from: usize,
    text: String,
}

/// What came after the first `from` bytes of a background item's output.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Tail {
    #[serde(rename = "task")]
    id: String,
    from: usize,
    text: String,
    total_bytes: Option<u64>,
}

impl Held {
    /// What a copy holds that just took the whole of `thread`.
    pub fn whole(thread: &Thread) -> Held {
        let lanes = std::iter::once(&thread.main).chain(thread.lanes.values());
        Held {
            entries: (lanes.flatten())
                .filter(|entry| growing(&entry.kind).is_some())
                .map(|entry| (entry.id, (**entry).clone()))
                .collect(),
            background: Some(Arc::clone(&thread.background)),
        }
    }

    /// Leaves in `patch` of `thread` only what this copy does not hold, which it holds from then on.
    fn cut(&mut self, patch: &mut ThreadPatch, thread: &Thread) {
        for now in std::mem::take(&mut patch.entries) {
            let before = self.entries.remove(&now.id);
            let grown = before.and_then(|before| growth(before, &now));
            if growing(&now.kind).is_some() {
                self.entries.insert(now.id, now.clone());
            }
            match grown {
                Some(grown) if grown.text.is_empty() => {}
                Some(grown) => patch.grown.push(grown),
                None => patch.entries.push(now),
            }
        }
        self.entries.retain(|id, _| thread.places.contains_key(id));
        let Some(now) = patch.background.clone() else {
            return;
        };
        if let Some(tails) = self.background.as_ref().and_then(|before| tails(before, &now)) {
            patch.background = None;
            patch.tails = tails;
        }
        self.background = Some(now);
    }
}

impl Thread {
    /// As [`Thread::patch`] for a copy that holds `held`, which then is what it holds after the patch or, where there
    /// is none, after the whole thread.
    pub fn patch_onto(&self, held: &mut Held, changes: &[Change]) -> Option<ThreadPatch> {
        let Some(mut patch) = self.patch(changes) else {
            *held = Held::whole(self);
            return None;
        };
        held.cut(&mut patch, self);
        Some(patch)
    }

    /// Whether this copy holds every text `patch` adds to, at the length it goes on from.
    pub(super) fn goes_on_in(&self, patch: &ThreadPatch) -> bool {
        let entries = patch.grown.iter().all(|grown| {
            let text = self.entry(grown.id).and_then(|entry| growing(&entry.kind));
            text.is_some_and(|text| text.len() == grown.from)
        });
        entries
            && patch.tails.iter().all(|tail| {
                let item = self.background.iter().find(|item| item.id == tail.id);
                item.and_then(|item| item.output.text.as_ref())
                    .is_some_and(|text| text.len() == tail.from)
            })
    }

    /// Adds the grown texts to the entries and items that hold their start.
    pub(super) fn grow(&mut self, grown: Vec<Growth>, tails: Vec<Tail>) {
        for grown in grown {
            let entry = self.slot_mut(grown.id).map(Arc::make_mut);
            if let Some(text) = entry.and_then(|entry| growing_mut(&mut entry.kind)) {
                text.push(&grown.text);
            }
        }
        if tails.is_empty() {
            return;
        }
        let background = Arc::make_mut(&mut self.background);
        for tail in tails {
            if let Some(item) = background.iter_mut().find(|item| item.id == tail.id) {
                item.output.text.get_or_insert_with(Text::new).push(&tail.text);
                item.output.total_bytes = tail.total_bytes;
            }
        }
    }
}

/// The text of an entry that still streams in.
fn growing(kind: &EntryKind) -> Option<&Text> {
    match kind {
        EntryKind::AgentMessage(message) if message.streaming => Some(&message.markdown),
        EntryKind::Thought(thought) if thought.streaming => Some(&thought.text),
        EntryKind::ToolCall(call) if !call.has_ended() => match &call.output {
            Some(ToolOutput::Terminal { stdout, .. }) => Some(stdout),
            _ => None,
        },
        _ => None,
    }
}

/// [`growing`] to change.
fn growing_mut(kind: &mut EntryKind) -> Option<&mut Text> {
    match kind {
        EntryKind::AgentMessage(message) if message.streaming => Some(&mut message.markdown),
        EntryKind::Thought(thought) if thought.streaming => Some(&mut thought.text),
        EntryKind::ToolCall(call) if !call.has_ended() => match &mut call.output {
            Some(ToolOutput::Terminal { stdout, .. }) => Some(stdout),
            _ => None,
        },
        _ => None,
    }
}

/// How `before` became `now` where nothing but its text grew.
fn growth(mut before: Entry, now: &Entry) -> Option<Growth> {
    let text = growing(&now.kind)?;
    let held = growing_mut(&mut before.kind)?;
    let grown = Growth {
        id: now.id,
        from: held.len(),
        text: text.after(held)?,
    };
    *held = text.clone();
    (before == *now).then_some(grown)
}

/// How the items `before` became `now` where nothing but outputs grew.
fn tails(before: &[BackgroundItem], now: &[BackgroundItem]) -> Option<Vec<Tail>> {
    if before.len() != now.len() {
        return None;
    }
    let both = before.iter().zip(now);
    both.filter(|(before, now)| before != now)
        .map(|(before, now)| {
            let mut before = before.clone();
            let (held, text) = (before.output.text.as_mut()?, now.output.text.as_ref()?);
            let tail = Tail {
                id: now.id.clone(),
                from: held.len(),
                text: text.after(held)?,
                total_bytes: now.output.total_bytes,
            };
            *held = text.clone();
            before.output.total_bytes = now.output.total_bytes;
            (before == *now).then_some(tail)
        })
        .collect()
}

#[cfg(test)]
mod tests;

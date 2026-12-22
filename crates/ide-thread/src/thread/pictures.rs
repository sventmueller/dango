//! How many bytes of the tools' pictures a thread keeps: they stay with every copy of it, so the oldest go once the
//! newer ones fill the room.

use std::sync::Arc;

use super::Thread;
use crate::model::{Attachment, EntryId, EntryKind, Lane, Picture};
use crate::update::{Change, Update};

/// The bytes of pictures a thread keeps, some seventy screenshots.
pub(super) const THREAD_PICTURES: usize = 16 << 20;

/// Whether `update` may bring pictures into the thread.
pub(super) fn brings(update: &Update) -> bool {
    match update {
        Update::Tool { patch, .. } => patch.pictures.as_ref().is_some_and(|pictures| !pictures.is_empty()),
        Update::Put {
            entry: EntryKind::ToolCall(call),
            ..
        } => !call.pictures.is_empty(),
        _ => false,
    }
}

impl EntryKind {
    /// The pictures a tool call returned; none for any other entry.
    pub fn pictures(&self) -> &[Picture] {
        match self {
            EntryKind::ToolCall(call) => &call.pictures,
            _ => &[],
        }
    }

    /// The media type and bytes of each picture it shows: those a tool call returned or the user attached.
    pub fn images(&self) -> Vec<(&str, &[u8])> {
        match self {
            EntryKind::UserMessage(message) => (message.attachments.iter())
                .filter_map(|attachment| match attachment {
                    Attachment::Image { media_type, data, .. } => Some((media_type.as_str(), &**data)),
                    _ => None,
                })
                .collect(),
            _ => (self.pictures().iter())
                .map(|picture| (picture.media_type(), &**picture.data()))
                .collect(),
        }
    }
}

/// The lane of the subagent that `kind` would have started, which is named after its call.
fn lane_of(kind: &EntryKind) -> Option<Lane> {
    match kind {
        EntryKind::ToolCall(call) => Some(Lane::Subagent(call.call_id.clone())),
        _ => None,
    }
}

impl Thread {
    /// The media type and bytes of picture `index` of the entry numbered `entry`.
    pub fn image(&self, entry: u64, index: usize) -> Option<(&str, &[u8])> {
        self.entry(EntryId(entry))?.kind.images().into_iter().nth(index)
    }

    /// The entries with pictures of the subagent that call `kind` started and of those it started itself, oldest
    /// first.
    pub fn pictured_below(&self, kind: &EntryKind) -> Vec<EntryId> {
        let mut found = Vec::new();
        let mut open = lane_of(kind).into_iter().collect::<Vec<_>>();
        let mut seen = Vec::new();
        while let Some(lane) = open.pop() {
            if seen.contains(&lane) {
                continue;
            }
            for entry in self.entries(&lane) {
                if !entry.kind.pictures().is_empty() {
                    found.push(entry.id);
                }
                open.extend(lane_of(&entry.kind));
            }
            seen.push(lane);
        }
        found.sort_by_key(|id| id.get());
        found
    }

    /// Lets go of the pictures of the oldest calls beyond `most` bytes.
    pub(super) fn bound_pictures(&mut self, most: usize, changes: &mut Vec<Change>) {
        let lanes = std::iter::once(&self.main).chain(self.lanes.values());
        let mut held: Vec<(EntryId, usize)> = lanes
            .flatten()
            .filter_map(|entry| match &entry.kind {
                EntryKind::ToolCall(call) if !call.pictures.is_empty() => {
                    Some((entry.id, call.pictures.iter().map(|picture| picture.data().len()).sum()))
                }
                _ => None,
            })
            .collect();
        held.sort_by_key(|(id, _)| std::cmp::Reverse(id.get()));
        let mut total = 0;
        for (id, bytes) in held {
            total += bytes;
            if total > most {
                self.edit_id(id, changes, |kind| {
                    let EntryKind::ToolCall(call) = kind else { return false };
                    call.pictures = Arc::default();
                    true
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use super::*;
    use crate::model::{Lane, ThreadId, ToolCall, ToolKind};
    use crate::update::ToolPatch;

    fn png(len: usize) -> Picture {
        let mut data = b"\x89PNG".to_vec();
        data.resize(len, 0);
        Picture::of(data).unwrap()
    }

    #[test]
    fn a_call_names_the_pictures_of_its_subagent_and_of_those_below() {
        let mut thread = Thread::new(ThreadId::new(), "claude", "/w");
        let mut put = |lane: Lane, key: &str, pictures: usize| {
            let mut call = ToolCall::new(key, "Read", ToolKind::Read);
            call.pictures = vec![png(8); pictures].into();
            thread.apply(Update::Put {
                lane,
                key: Some(key.into()),
                at: SystemTime::UNIX_EPOCH,
                entry: EntryKind::ToolCall(call),
            });
        };
        put(Lane::Main, "agent", 0);
        put(Lane::Subagent("agent".into()), "nested", 0);
        put(Lane::Subagent("nested".into()), "deep", 1);
        put(Lane::Subagent("agent".into()), "shot", 2);
        put(Lane::Subagent("other".into()), "elsewhere", 1);
        let main = &thread.entries(&Lane::Main)[0].kind;
        let counts: Vec<usize> = (thread.pictured_below(main).into_iter())
            .map(|id| thread.entry(id).unwrap().kind.images().len())
            .collect();
        assert_eq!(counts, [1, 2]);
    }

    #[test]
    fn the_oldest_calls_let_go_of_their_pictures_and_tell_it() {
        let mut thread = Thread::new(ThreadId::new(), "claude", "/w");
        let mut changes = Vec::new();
        for (n, len) in [6 << 20, 6 << 20, 6 << 20].into_iter().enumerate() {
            let key = format!("c{n}");
            thread.apply(Update::Put {
                lane: Lane::Main,
                key: Some(key.clone()),
                at: SystemTime::UNIX_EPOCH,
                entry: EntryKind::ToolCall(ToolCall::new(key.clone(), "Read", ToolKind::Read)),
            });
            let patch = ToolPatch {
                pictures: Some(vec![png(len)]),
                ..ToolPatch::default()
            };
            changes = thread.apply(Update::Tool { key, patch });
        }
        let counts: Vec<usize> = (thread.entries(&Lane::Main).iter())
            .map(|entry| entry.kind.pictures().len())
            .collect();
        assert_eq!(counts, [0, 1, 1]);
        assert_eq!(changes.len(), 2, "the copies hear of both calls: {changes:?}");
    }
}

//! What a thread knows of the requests in it: whether one waits, and what a repeat of the agent's call keeps (E282).

use ide_core::actor::Actor;

use super::replace;
use crate::model::{EntryKind, RequestState};

impl EntryKind {
    /// Whether this is a request that waits for the user's answer: pending, and asked with the agent's own id.
    pub fn waits_for_answer(&self) -> bool {
        request_state(self) == Some(&RequestState::Pending) && request_id(self).is_some_and(|id| !id.is_empty())
    }

    /// Whether this is a question or plan shown before the agent asked it, which nobody can answer yet.
    pub fn is_preview(&self) -> bool {
        is_preview(self)
    }
}

pub(super) fn is_preview(kind: &EntryKind) -> bool {
    request_state(kind) == Some(&RequestState::Pending) && request_id(kind).is_none_or(str::is_empty)
}

/// The agent asks the question or plan with `request_id`; asked again with the same id once the user decided, the
/// decision stands (E282).
pub(super) fn ask(slot: &mut Option<String>, state: &mut RequestState, request_id: String) -> bool {
    if slot.as_deref() == Some(request_id.as_str()) && *state != RequestState::Pending {
        return false;
    }
    replace(slot, Some(request_id)) | replace(state, RequestState::Pending)
}

/// A request put again, as an agent's call arrives a second time, keeps what it asked when the repeat carries nothing,
/// and the user's decision while it is the same request: one without an id of its own or with the old one (E282).
pub(super) fn keep_asked(old: &EntryKind, new: &mut EntryKind) {
    let same = match (request_id(old), request_id(new)) {
        (_, None) => true,
        (Some(old), Some(new)) => old == new,
        (None, Some(_)) => false,
    };
    match (old, new) {
        (EntryKind::Question(old), EntryKind::Question(new)) => {
            if new.items.is_empty() {
                new.items.clone_from(&old.items);
            }
            if same {
                new.request_id = new.request_id.take().or_else(|| old.request_id.clone());
                keep_state(&old.state, &mut new.state);
                new.answered_by = new.answered_by.take().or_else(|| old.answered_by.clone());
            }
        }
        (EntryKind::PlanApproval(old), EntryKind::PlanApproval(new)) => {
            if new.plan.is_empty() {
                new.plan.clone_from(&old.plan);
            }
            if same {
                new.request_id = new.request_id.take().or_else(|| old.request_id.clone());
                keep_state(&old.state, &mut new.state);
                new.answered_by = new.answered_by.take().or_else(|| old.answered_by.clone());
            }
        }
        (EntryKind::PermissionRequest(old), EntryKind::PermissionRequest(new)) if same => {
            if old.state != RequestState::Pending {
                new.input = old.input.clone();
            }
            keep_state(&old.state, &mut new.state);
            new.answered_by = new.answered_by.take().or_else(|| old.answered_by.clone());
        }
        // The agent's own record of a message it repeats does not say who sent it.
        (EntryKind::UserMessage(old), EntryKind::UserMessage(new)) => {
            new.actor = new.actor.take().or_else(|| old.actor.clone());
        }
        _ => {}
    }
}

fn keep_state(old: &RequestState, new: &mut RequestState) {
    if *old != RequestState::Pending {
        *new = old.clone();
    }
}

pub(super) fn answered_by(kind: &mut EntryKind, actor: Actor) -> bool {
    match kind {
        EntryKind::PermissionRequest(r) => replace(&mut r.answered_by, Some(actor)),
        EntryKind::Question(q) => replace(&mut q.answered_by, Some(actor)),
        EntryKind::PlanApproval(p) => replace(&mut p.answered_by, Some(actor)),
        _ => false,
    }
}

pub(super) fn request_id(kind: &EntryKind) -> Option<&str> {
    match kind {
        EntryKind::PermissionRequest(r) => Some(&r.request_id),
        EntryKind::Question(q) => q.request_id.as_deref(),
        EntryKind::PlanApproval(p) => p.request_id.as_deref(),
        _ => None,
    }
}

pub(super) fn request_state(kind: &EntryKind) -> Option<&RequestState> {
    match kind {
        EntryKind::PermissionRequest(r) => Some(&r.state),
        EntryKind::Question(q) => Some(&q.state),
        EntryKind::PlanApproval(p) => Some(&p.state),
        _ => None,
    }
}

//! What of the plans is on view beside the AI tabs: their documents in tabs of their own and the popover that takes a
//! comment. Neither knows the AI tab; what they need of it they are handed.

pub(crate) mod ask;
pub(crate) mod doc;

use std::rc::Rc;

pub(crate) use crate::cards::request::{PLAN_IN_DOC, PLAN_REJECT, PLAN_REVISE};
pub(crate) use ide_ui_agent_cards::plan::{PlanNote, locate, marked, note_list};

/// The plans' documents, comments and questions on view.
#[derive(Default)]
pub(crate) struct PlanState {
    pub(crate) notes: PlanNotes,
    pub(crate) docs: Rc<doc::PlanDocs>,
    pub(crate) ask: ask::PlanAsk,
}

/// The id the last comment on a plan got.
#[derive(Default)]
pub(crate) struct PlanNotes {
    last_note: std::cell::Cell<u64>,
}

/// A new comment's id after the last one `notes` gave, which its controls carry as their tag.
pub(crate) fn next_note(notes: &PlanNotes) -> u64 {
    let last = &notes.last_note;
    last.set(last.get() + 1);
    last.get()
}

/// The tag of a control of plan `entry`'s card or document, with a number for what it does.
pub(crate) fn entry_tag(entry: u64, what: u8) -> isize {
    isize::try_from(entry << 8 | u64::from(what)).unwrap_or(-1)
}

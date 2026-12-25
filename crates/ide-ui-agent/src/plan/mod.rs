//! A plan the agent asks to approve, with the user's comments on passages of it. The plan's card in the AI tab and
//! its document tab both mark the passages and list the comments; "Mit Kommentaren überarbeiten lassen" sends each
//! comment under the passage it quotes. Approving sends none, as the agent takes no message with an approval.

mod spec;

use std::rc::Rc;

use ide_thread::{EntryKind, PlanApproval};
use objc2_app_kit::{NSTextInputClient, NSTextView, NSView};
use objc2_foundation::{NSRange, NSRect};
use splat_i18n::t;

pub use super::cards::request::{PLAN_IN_CARD, PLAN_IN_DOC, PLAN_REJECT, PLAN_REVISE};
use super::tab::AgentTab;
use crate::plan_docs::{ask, doc, entry_tag, next_note};
pub use ide_ui_agent_cards::plan::PlanNote;
pub(crate) use ide_ui_agent_cards::plan::{feedback, locate, sort};
use ide_ui_common::workspace_host::{AsWorkspace, Workspace};

/// Where `range` is in `view`; the visible part of `view` when it is not in a window.
fn rect_of(view: &NSTextView, range: NSRange) -> NSRect {
    let Some(window) = view.window() else {
        return view.visibleRect();
    };
    // SAFETY: The range lies inside the text; no actual range is asked for.
    let screen = unsafe { view.firstRectForCharacterRange_actualRange(range, std::ptr::null_mut()) };
    let rect = view.convertRect_fromView(window.convertRectFromScreen(screen), None);
    if rect.size.width < 1.0 || rect.size.height < 1.0 {
        return view.visibleRect();
    }
    rect
}

pub(crate) fn plan_of(tab: &AgentTab, id: u64) -> Option<PlanApproval> {
    match &tab.entry(id)?.kind {
        EntryKind::PlanApproval(plan) => Some(plan.clone()),
        _ => None,
    }
}

pub(crate) fn plan_notes(tab: &AgentTab, id: u64) -> Vec<PlanNote> {
    tab.conversation()
        .inputs()
        .borrow()
        .plan_notes
        .get(&id)
        .cloned()
        .unwrap_or_default()
}

/// `tab` as the documents of its plans reach it.
fn owner(tab: &AgentTab) -> doc::Owner<'_> {
    doc::Owner {
        mtm: tab.mtm,
        key: tab.key,
        agent: tab.identity.agent(),
        target: tab.views.target(),
    }
}

/// Closes the comment popover on view among those `state` holds, dropping what was typed.
pub(crate) fn close_comment(state: &crate::State) {
    ask::close(&state.plan.ask);
}

/// Opens plan `id` as a document in a tab of its own, or selects the one already open.
pub(crate) fn open_plan(tab: &AgentTab, id: u64) {
    if let Some(state) = tab.agents()
        && let (Some(controller), Some(plan)) = (tab.controller(), plan_of(tab, id))
    {
        let asked = (id, &plan, &plan_notes(tab, id)[..]);
        doc::open(&state.plan.docs, &controller, &owner(tab), asked, &tab.title());
    }
}

/// Asks for a comment on what is marked in plan `id`'s card or document (`place`), or on the whole plan when
/// nothing is.
pub(crate) fn plan_comment(tab: &AgentTab, id: u64, place: u8) {
    if let Some(state) = tab.agents() {
        crate::plan::plan_comment_in(tab, &state, id, place);
    }
}

/// `plan_comment` with the plans' documents and question `state` holds.
pub(crate) fn plan_comment_in(tab: &AgentTab, state: &crate::State, id: u64, place: u8) {
    let text = match place {
        PLAN_IN_DOC => doc::text_in(&state.plan.docs, tab.key, id),
        PLAN_IN_CARD => tab.conversation().inputs().borrow().plan_text.get(&id).cloned(),
        _ => None,
    };
    let Some(text) = text else { return };
    let selected = text.selectedRange();
    let string = text.string();
    if selected.length > 0 && selected.location + selected.length <= string.length() {
        let quote = string.substringWithRange(selected).to_string();
        if !quote.trim().is_empty() {
            let rect = rect_of(&text, selected);
            let asking = asking(tab, id, None, selected.location, quote, "");
            return ask::open(&state.plan.ask, tab.mtm, tab.key, asking, &text, rect);
        }
    }
    let asking = asking(tab, id, None, 0, String::new(), "");
    ask::open(&state.plan.ask, tab.mtm, tab.key, asking, &text, text.visibleRect());
}

/// What the comment popover on plan `id` asks: comment `note` or a new one on `quote` at `location`.
fn asking<'a>(
    tab: &'a AgentTab,
    id: u64,
    note: Option<u64>,
    location: usize,
    quote: String,
    current: &'a str,
) -> ask::Asking<'a> {
    ask::Asking {
        target: tab.views.target(),
        entry: id,
        note,
        location,
        quote,
        current,
        whole: t("Kommentar zum ganzen Plan"),
    }
}

/// The plan comment `note` is on, and the comment.
pub(crate) fn find_note(tab: &AgentTab, note: u64) -> Option<(u64, PlanNote)> {
    let inputs = tab.conversation().inputs().borrow();
    inputs
        .plan_notes
        .iter()
        .find_map(|(id, notes)| notes.iter().find(|n| n.id == note).map(|n| (*id, n.clone())))
}

/// Asks again for the comment `note`, from the control `anchor` that edits it.
pub(crate) fn plan_edit_note(tab: &AgentTab, note: u64, anchor: &NSView) {
    let Some((id, note)) = crate::plan::find_note(tab, note) else {
        return;
    };
    let Some(state) = tab.agents() else { return };
    let asking = asking(tab, id, Some(note.id), note.location, note.quote, &note.comment);
    ask::open(&state.plan.ask, tab.mtm, tab.key, asking, anchor, anchor.bounds());
}

/// Takes what was typed into the comment popover of plan `id`.
pub(crate) fn plan_commit(tab: &AgentTab, id: u64) {
    let Some(state) = tab.agents() else { return };
    let Some(asked) = ask::take(&state.plan.ask, tab.key, id) else {
        return;
    };
    match asked.note {
        Some(note) => crate::plan::edit_plan_note(tab, &state, note, &asked.comment),
        None => crate::plan::add_plan_note(tab, &state, id, asked.location, &asked.quote, &asked.comment),
    }
}

/// Comments `comment` on the passage `quote` at `location` of plan `id`, or on the whole plan when `quote` is
/// empty; `state` holds the plans' documents and gives the comment its id.
pub(crate) fn add_plan_note(
    tab: &AgentTab,
    state: &crate::State,
    id: u64,
    location: usize,
    quote: &str,
    comment: &str,
) {
    if comment.trim().is_empty() || crate::plan::plan_of(tab, id).is_none() {
        return;
    }
    {
        let inputs = tab.conversation().inputs();
        let mut inputs = inputs.borrow_mut();
        let notes = inputs.plan_notes.entry(id).or_default();
        notes.push(PlanNote {
            id: next_note(&state.plan.notes),
            location,
            quote: quote.to_string(),
            comment: comment.trim().to_string(),
        });
        sort(notes);
    }
    crate::plan::plan_changed(tab, state, id);
}

/// Gives the comment `note` the text `comment`; an empty one removes it. `state` holds the plans' documents.
pub(crate) fn edit_plan_note(tab: &AgentTab, state: &crate::State, note: u64, comment: &str) {
    if comment.trim().is_empty() {
        return crate::plan::plan_remove_note_in(tab, state, note);
    }
    let Some((id, _)) = crate::plan::find_note(tab, note) else {
        return;
    };
    if let Some(found) = tab
        .conversation()
        .inputs()
        .borrow_mut()
        .plan_notes
        .get_mut(&id)
        .and_then(|notes| notes.iter_mut().find(|n| n.id == note))
    {
        found.comment = comment.trim().to_string();
    }
    crate::plan::plan_changed(tab, state, id);
}

/// Deletes the comment `note` from its plan.
pub(crate) fn plan_remove_note(tab: &AgentTab, note: u64) {
    if let Some(state) = tab.agents() {
        crate::plan::plan_remove_note_in(tab, &state, note);
    }
}

/// `plan_remove_note` with the plans' documents `state` holds.
pub(crate) fn plan_remove_note_in(tab: &AgentTab, state: &crate::State, note: u64) {
    let Some((id, _)) = crate::plan::find_note(tab, note) else {
        return;
    };
    if let Some(notes) = tab.conversation().inputs().borrow_mut().plan_notes.get_mut(&id) {
        notes.retain(|n| n.id != note);
    }
    crate::plan::plan_changed(tab, state, id);
}

/// Selects and shows the passage of the comment `note` in its plan's document among those `state` holds.
pub(crate) fn plan_show_note(tab: &AgentTab, state: &crate::State, note: u64) {
    if let Some((id, note)) = crate::plan::find_note(tab, note) {
        doc::reveal(&state.plan.docs, tab.key, id, &note);
    }
}

/// What answering plan `id` with "Mit Kommentaren überarbeiten lassen" tells the agent.
pub(crate) fn plan_feedback(tab: &AgentTab, id: u64) -> Option<String> {
    let general = tab.conversation().inputs().borrow().field_text(id, 0);
    feedback(&crate::plan::plan_notes(tab, id), general.as_deref())
}

/// Shows plan `id`'s comments again in its card and its document among those `state` holds.
pub(crate) fn plan_changed(tab: &AgentTab, state: &crate::State, id: u64) {
    tab.conversation().reload_entry(id);
    if let Some(plan) = crate::plan::plan_of(tab, id) {
        doc::show(
            &state.plan.docs,
            &owner(tab),
            id,
            &plan,
            &crate::plan::plan_notes(tab, id),
        );
    }
}

/// Shows the open plan documents of this tab among those `state` holds at the text size the user chose.
pub(crate) fn text_size_changed(tab: &AgentTab, state: &crate::State) {
    doc::text_size_changed(&state.plan.docs, tab.mtm, tab.key);
    refresh_plan_docs(tab, state);
}

/// Brings the open plan documents of this tab among those `state` holds up to date with the thread.
pub(crate) fn refresh_plan_docs(tab: &AgentTab, state: &crate::State) {
    let docs = &state.plan.docs;
    for id in doc::open_entries(docs, tab.key) {
        if let Some(plan) = crate::plan::plan_of(tab, id) {
            doc::show(docs, &owner(tab), id, &plan, &crate::plan::plan_notes(tab, id));
        }
    }
}

/// The plan a comment from the keyboard goes to, and where: the plan whose text has the keyboard focus, in its card
/// or its document, else the latest plan that waits in the AI tab with the focus; among the AI tabs `state` holds.
pub fn keyboard_target(
    state: &crate::State,
    controller: &(impl AsWorkspace + ?Sized),
) -> Option<(Rc<AgentTab>, u64, u8)> {
    keyboard_target_in(state, &controller.as_workspace())
}

/// `keyboard_target` among the AI tabs and plan documents `state` holds.
fn keyboard_target_in(state: &crate::State, controller: &Workspace) -> Option<(Rc<AgentTab>, u64, u8)> {
    let focus = controller.window()?.firstResponder()?.downcast::<NSView>().ok()?;
    let is_focus = |text: &NSTextView| {
        let view: &NSView = text;
        std::ptr::eq(view, &*focus)
    };
    let docs = &state.plan.docs;
    let tabs = state.tabs_of(controller);
    for tab in &tabs {
        if let Some(id) = doc::open_entries(docs, tab.key)
            .into_iter()
            .find(|id| doc::text_in(docs, tab.key, *id).is_some_and(|text| is_focus(&text)))
        {
            return Some((tab.clone(), id, PLAN_IN_DOC));
        }
        let card = tab
            .conversation()
            .inputs()
            .borrow()
            .plan_text
            .iter()
            .find_map(|(id, text)| is_focus(text).then_some(*id));
        if let Some(id) = card {
            return Some((tab.clone(), id, PLAN_IN_CARD));
        }
    }
    let tab = tabs.into_iter().find(|tab| focus.isDescendantOf(&tab.root()))?;
    let waiting = tab
        .conversation()
        .inputs()
        .borrow()
        .plan_text
        .keys()
        .copied()
        .filter(|id| crate::plan::plan_of(&tab, *id).is_some_and(|plan| plan.request_id.is_some()))
        .max()?;
    Some((tab, waiting, PLAN_IN_CARD))
}

/// Asks for a comment on what is marked in the plan the keyboard is at, as the plan's "Kommentieren" does; among the
/// AI tabs `state` holds.
pub fn comment_from_keyboard(state: &crate::State, controller: &(impl AsWorkspace + ?Sized)) {
    if let Some((tab, id, place)) = keyboard_target_in(state, &controller.as_workspace()) {
        crate::plan::plan_comment_in(&tab, state, id, place);
    }
}

pub use spec::{Spec, SpecAnswer, spec_view};
#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

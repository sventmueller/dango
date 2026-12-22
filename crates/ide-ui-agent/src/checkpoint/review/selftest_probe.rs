//! What the self-test reads of the bar after a turn and does with it (E356).

use crate::tab::AgentTab;

/// The text of the bar after the last turn of `tab`, while it shows.
pub fn turn_bar_text(tab: &AgentTab) -> Option<String> {
    let bar = &tab.turn_bar;
    (!bar.view.isHidden()).then(|| bar.label.stringValue().to_string())
}

/// Opens the review of the last turn of `tab`, as „Prüfen“ does.
pub fn open_turn_review(tab: &AgentTab) {
    super::open(tab);
}

/// The window of the open review of `tab`'s last turn.
fn review_window(tab: &AgentTab) -> Option<objc2::rc::Retained<objc2_app_kit::NSWindow>> {
    tab.turn_bar.sheet.borrow().as_ref().map(super::sheet::Sheet::window)
}

/// Whether the review of `tab`'s last turn is open.
pub fn turn_review_open(tab: &AgentTab) -> bool {
    review_window(tab).is_some()
}

/// The window the open review of `tab`'s last turn is a sheet of.
pub fn turn_review_parent(tab: &AgentTab) -> Option<objc2::rc::Retained<objc2_app_kit::NSWindow>> {
    review_window(tab)?.sheetParent()
}

/// Whether the open review of `tab`'s last turn is the sheet `parent` shows.
pub fn turn_review_attached(tab: &AgentTab, parent: &objc2_app_kit::NSWindow) -> bool {
    let review = review_window(tab);
    parent.attachedSheet().as_deref().map(std::ptr::from_ref) == review.as_deref().map(std::ptr::from_ref)
}

/// The parts of the review of `tab`'s last turn: the path of their file, their id and whether they are kept.
pub fn turn_review_parts(tab: &AgentTab) -> Vec<(std::path::PathBuf, String, bool)> {
    let shown = tab.turn_bar.shown.borrow();
    let Some(shown) = shown.as_ref() else { return Vec::new() };
    (shown.review.files().iter().enumerate())
        .flat_map(|(f, diff)| {
            let path = diff.path().to_path_buf();
            (shown.review.entries(f).into_iter()).map(move |entry| (path.clone(), entry.id, entry.accepted))
        })
        .collect()
}

/// Ticks or unticks the part `id` of the review of `tab`'s last turn, as its checkbox does.
pub fn toggle_turn_part(tab: &AgentTab, id: &str, accepted: bool) {
    use ide_ui_git::review::ReviewOwner;
    let owner = super::ThreadReviewer {
        tab: tab.me.borrow().clone(),
    };
    owner.hunk_toggled(id, accepted);
}

/// Takes back the unticked parts of `tab`'s last turn, as „Abgewählte verwerfen“ does.
pub fn reject_turn_parts(tab: &AgentTab) {
    super::reject(tab);
}

/// Brings back what the latest rejection took, as „Verwerfen rückgängig“ does.
pub fn undo_turn_rejection(tab: &AgentTab) {
    super::undo(tab);
}

/// Whether „Verwerfen rückgängig“ of `tab`'s last turn can bring something back.
pub fn turn_rejection_undoable(tab: &AgentTab) -> bool {
    (tab.turn_bar.shown.borrow().as_ref()).is_some_and(|shown| shown.review.can_undo())
}

/// Closes the review of `tab`'s last turn, as „Fertig“ does.
pub fn close_turn_review(tab: &AgentTab) {
    super::done(tab);
}

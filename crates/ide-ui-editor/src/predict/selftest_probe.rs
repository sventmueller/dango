//! What the self-test reads from and does with the parts of `mod.rs`, kept out of its production code.

use super::*;
use ide_predict::Prediction;

/// Turns proposals on or off for the language with id `id`, for the self-test.
pub fn toggle_language(id: &str) {
    toggle_language_in(&crate::host::state(), id);
}

/// The proposal `view` shows, as the range it replaces in bytes and its text, for the self-test.
pub fn shown_proposal(view: &EditorTextView) -> Option<(Range<usize>, String, Kind)> {
    let state = view.ivars().predict.borrow();
    state
        .shown
        .as_ref()
        .map(|(p, _)| (p.range.clone(), p.text.clone(), p.kind.clone()))
}

/// What the box below the line and the status bar show, for the self-test.
pub use super::shown::{boxed_text, marked, status_shown};

/// Takes away what a dropped proposal left on view now, which a keystroke otherwise leaves for the run loop's next
/// turn; for the self-test's keystroke budget.
pub fn settle_now(view: &EditorTextView) {
    if view.ivars().predict.borrow().shown.is_none() {
        shown::clear(view);
    }
}

/// The view's state for a proposal shown at once, as an answer would, for the self-test's keystroke budget.
pub fn show_now(view: &EditorTextView, provider: Arc<dyn Provider>, prediction: Prediction) -> bool {
    let proposal = {
        let document = view.document();
        Proposal::first(document.text(), document.revision(), selection(view), vec![prediction])
    };
    match proposal {
        Some(proposal) => {
            show(view, proposal, provider);
            true
        }
        None => false,
    }
}

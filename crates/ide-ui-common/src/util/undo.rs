use objc2_app_kit::{NSTextView, NSView};
use objc2_foundation::NSUndoManager;

use super::UndoGroupGuard;

/// Runs `edit`, whose changes of `view` become one undoable step of their own, also right after typing in the same
/// turn of the run loop; inside a group a caller opened, they join it.
pub fn undo_step(view: &NSTextView, edit: impl FnOnce()) {
    view.breakUndoCoalescing();
    let undo = view.undoManager();
    if let Some(undo) = &undo
        && undo.groupsByEvent()
        && undo.groupingLevel() == 1
    {
        // AppKit closes the turn's group only at its end and until then refuses registrations without an open group,
        // so a fresh one replaces it, which the end of the turn or the next undo closes.
        undo.endUndoGrouping();
        undo.beginUndoGrouping();
    }
    let group = undo.as_deref().map(UndoGroupGuard::begin);
    edit();
    drop(group);
    view.breakUndoCoalescing();
}

/// Takes the steps of every text view in `view` out of `manager`, for a `view` about to go: AppKit registers what is
/// typed with the text storage as the target, which an undo manager that outlives it calls all the same.
pub fn forget_undo(manager: &NSUndoManager, view: &NSView) {
    if let Some(text) = view.downcast_ref::<NSTextView>() {
        // SAFETY: The manager only compares the targets with the text view and its storage, both alive here.
        unsafe {
            if let Some(storage) = text.textStorage() {
                manager.removeAllActionsWithTarget(&storage);
            }
            manager.removeAllActionsWithTarget(text);
        }
        return;
    }
    for child in &view.subviews() {
        forget_undo(manager, &child);
    }
}

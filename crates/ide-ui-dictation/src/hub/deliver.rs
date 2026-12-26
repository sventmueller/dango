//! The text of a dictation on its way out: into its field, and on from there where the user sent while dictating.

use std::rc::Rc;

use objc2::rc::Retained;
use objc2_app_kit::{NSBeep, NSPasteboard, NSPasteboardTypeString, NSTextInputClient, NSTextView};
use splat_i18n::t;

use super::{State, Target, constant, ns, run, with_hub};

/// The send button of the field `view` while a dictation into it runs: the recording ends, and the field sends once
/// the text is in it. Whether a dictation ran.
pub fn send_in(state: &Rc<State>, view: &NSTextView) -> bool {
    let acts = with_hub(state, |hub| {
        let target = hub.target_of(view)?;
        let acts = hub.desk.send(target)?;
        hub.retries.remove(&target);
        Some(acts)
    })
    .flatten();
    let ran = acts.is_some();
    run(state, acts.unwrap_or_default());
    ran
}

/// Whether a dictation into `view` records or waits for its text.
pub fn is_dictating_in(state: &State, view: &NSTextView) -> bool {
    with_hub(state, |hub| {
        hub.target_of(view).is_some_and(|target| hub.desk.is_busy(target))
    })
    .unwrap_or(false)
}

/// The text view of `target` while its field is open and takes text.
fn open_text(state: &State, target: Target) -> Option<Retained<NSTextView>> {
    let (view, field) = with_hub(state, |hub| {
        (hub.text_of(target), hub.places.get(&target).map(|p| p.field.clone()))
    })?;
    view.filter(|v| v.isEditable() && (v.window().is_some() || field.is_some_and(|field| field.is_open())))
}

/// Has the field of `target` send, unless its text went to the clipboard.
pub(super) fn send(state: &State, target: Target) {
    if open_text(state, target).is_none() {
        return;
    }
    let field = with_hub(state, |hub| hub.places.get(&target).map(|p| p.field.clone())).flatten();
    if let Some(field) = field {
        field.send();
    }
}

/// The text of a dictation goes in at the cursor of its field, as typing would put it; a field that closed meanwhile
/// leaves it on the clipboard.
pub(super) fn insert(state: &State, target: Target, text: &str) {
    if let Some(view) = open_text(state, target) {
        return put(&view, text);
    }
    let field = with_hub(state, |hub| hub.places.get(&target).map(|p| p.field.clone())).flatten();
    let pasteboard = NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    pasteboard.setString_forType(&ns(text), constant!(NSPasteboardTypeString));
    let shown = field.is_some_and(|field| {
        field.notice(t(
            "Das Feld des Diktats ist nicht mehr offen. Der Text liegt in der Zwischenablage.",
        ))
    });
    if !shown {
        NSBeep();
    }
}

/// Replaces the selection of `view` with `text` through its input path, as one undo step.
fn put(view: &NSTextView, text: &str) {
    let range = view.selectedRange();
    let replacement = ns(text);
    ide_ui_common::util::undo_step(view, || {
        // SAFETY: The replacement is a string and the range is the view's own selection, as `insertText` asks.
        unsafe { view.insertText_replacementRange(&replacement, range) };
    });
    view.scrollRangeToVisible(view.selectedRange());
}

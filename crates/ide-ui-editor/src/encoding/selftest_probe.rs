//! The self-test's hooks of `encoding.rs`.

use super::*;

/// Chooses `charset` for the file of `view` as its item in the menu of "Mit Kodierung öffnen …" does, for the
/// self-test; the menu itself waits for a click.
pub fn open_with_encoding(view: &EditorTextView, charset: Charset) {
    let Some(tag) = Charset::ALL.iter().position(|c| *c == charset) else {
        return;
    };
    let mtm = view.mtm();
    // SAFETY: A new item with a title, the editor's action and no key equivalent, as `choose` makes them.
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &ns(charset.label()),
            Some(sel!(ideOpenWithEncoding:)),
            &ns(""),
        )
    };
    item.setTag(isize::try_from(tag).unwrap_or(0));
    // SAFETY: The editor answers the action with a menu item as its sender, as the menu sends it.
    unsafe {
        NSApplication::sharedApplication(mtm).sendAction_to_from(sel!(ideOpenWithEncoding:), Some(view), Some(&item))
    };
}

/// The encoding the document of `view` was read in where the user chose one, by its label, for the self-test.
pub fn encoding_label(view: &EditorTextView) -> Option<&'static str> {
    view.document().charset().map(Charset::label)
}

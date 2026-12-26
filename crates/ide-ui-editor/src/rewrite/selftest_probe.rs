//! What the self-test reads of the panel that rewrites a selection and does in it, through its field, keys and buttons.

use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType, NSTextInputClient, NSTextView};

use super::*;

/// What the panel shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shown {
    /// The proposal as a diff, empty while there is none.
    pub proposal: String,
    /// What it says about the request, empty while it says nothing.
    pub note: String,
    pub model: String,
    pub instruction: String,
    pub placeholder: String,
    /// Whether the buttons to send, stop and take over work now.
    pub offers: (bool, bool, bool),
    /// Whether the keyboard is in it.
    pub focused: bool,
    /// Whether it lies within the text on screen as a whole.
    pub inside: bool,
    /// Whether it covers the first line of the passage.
    pub covers: bool,
}

/// What the panel of `view` shows, if it is open.
pub fn shown(view: &EditorTextView) -> Option<Shown> {
    let panel = panel(view)?;
    let focused = view
        .window()
        .and_then(|window| window.firstResponder())
        .and_then(|responder| responder.downcast::<NSView>().ok())
        .is_some_and(|responder| holds(view, &responder));
    let frame = view.convertRect_fromView(panel.bounds(), Some(&panel));
    let seen = view.enclosingScrollView()?.contentView().documentVisibleRect();
    let bottom = |rect: NSRect| rect.origin.y + rect.size.height;
    let inside = frame.origin.y >= seen.origin.y && bottom(frame) <= bottom(seen);
    let first = with(view, |session| session.extent.start)?;
    let covers = frame.origin.y <= first && first < bottom(frame);
    panel.with(|views| {
        let works = |button: &objc2_app_kit::NSButton| button.isEnabled() && !button.isHidden();
        let text = views
            .proposal
            .documentView()
            .and_then(|v| v.downcast::<NSTextView>().ok());
        Shown {
            proposal: text
                .filter(|_| !views.proposal.isHidden())
                .map(|text| text.string().to_string())
                .unwrap_or_default(),
            note: if views.note.isHidden() {
                String::new()
            } else {
                views.note.stringValue().to_string()
            },
            model: views.model.stringValue().to_string(),
            instruction: views.field.stringValue().to_string(),
            placeholder: views
                .field
                .placeholderString()
                .map(|text| text.to_string())
                .unwrap_or_default(),
            offers: (works(&views.send), works(&views.stop), works(&views.accept)),
            focused,
            inside,
            covers,
        }
    })
}

/// The text view the keyboard types into while the panel's field has it.
fn field_editor(view: &EditorTextView) -> Option<Retained<NSTextView>> {
    let editor = panel(view)?.with(|views| views.field.currentEditor())??;
    editor.downcast::<NSTextView>().ok()
}

/// Types `text` into the panel's field, in place of what is there; whether the keyboard was in it.
pub fn type_instruction(view: &EditorTextView, text: &str) -> bool {
    let Some(editor) = field_editor(view) else { return false };
    let whole = NSRange::new(0, editor.string().length());
    // SAFETY: The inserted object is an NSString, one of the two types this method accepts.
    unsafe { editor.insertText_replacementRange(&ns(text), whole) };
    true
}

/// Has the panel's field run `command`, as its key does; whether the keyboard was in it.
pub fn press_in_field(view: &EditorTextView, command: Sel) -> bool {
    let Some(editor) = field_editor(view) else { return false };
    // SAFETY: A selector of the standard key bindings, which a text view answers, as a key press would send it.
    unsafe { editor.doCommandBySelector(command) };
    true
}

/// Presses ⌘↩ in the window of `view`; whether something took it.
pub fn press_command_return(view: &EditorTextView) -> bool {
    let Some(window) = view.window() else { return false };
    let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        NSEventType::KeyDown,
        NSPoint::new(0.0, 0.0),
        NSEventModifierFlags::Command,
        0.0,
        window.windowNumber(),
        None,
        &ns("\r"),
        &ns("\r"),
        false,
        36,
    );
    event.is_some_and(|event| window.performKeyEquivalent(&event))
}

/// Presses the panel's button that stops the request.
pub fn press_stop(view: &EditorTextView) {
    if let Some(panel) = panel(view) {
        panel.press(|views| &views.stop);
    }
}

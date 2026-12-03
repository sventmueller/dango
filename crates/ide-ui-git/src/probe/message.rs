//! What the self-test reads from and does with the commit message a model writes, through the code its controls run.

use objc2_app_kit::NSTextInputClient;
use objc2_foundation::NSRange;

use crate::panel;
use ide_ui_common::util::ns;
use ide_ui_common::workspace_host::AsWorkspace;

/// What the commit message and its controls show.
#[derive(Debug, Clone, Default)]
pub struct MessageSeen {
    /// The commit message.
    pub text: String,
    /// Whether the user can edit the message.
    pub editable: bool,
    /// Whether "Von AI erstellt, bitte prüfen" shows.
    pub written: bool,
    /// The checked request that went out last.
    pub sent: Option<String>,
    /// Whether the button that writes the message is enabled.
    pub button: bool,
    /// The tooltip of that button.
    pub tip: String,
    /// Whether an agent is writing the message.
    pub running: bool,
    /// What the progress label says.
    pub progress: String,
}

/// What the commit message and its controls of `controller`'s window show.
pub fn message(controller: &(impl AsWorkspace + ?Sized)) -> MessageSeen {
    let controller = &controller.as_workspace();
    let Some(panel) = panel::of(controller) else {
        return MessageSeen::default();
    };
    let ui = panel.built_ui();
    let state = panel.read();
    MessageSeen {
        text: ui.message.text(),
        editable: ui.message.isEditable(),
        written: !ui.ai_box.view.isHidden() && !ui.ai_box.written.isHidden(),
        sent: state.message.sent.as_ref().map(|(text, _)| text.clone()),
        button: ui.ai.isEnabled(),
        tip: ui.ai.toolTip().map(|t| t.to_string()).unwrap_or_default(),
        running: state.message.running.is_some(),
        progress: ui.progress_label.stringValue().to_string(),
    }
}

/// Clicks the button in the commit field.
pub fn generate(controller: &(impl AsWorkspace + ?Sized)) {
    let controller = &controller.as_workspace();
    if let Some(panel) = panel::of(controller) {
        panel.generate_message();
    }
}

/// Sets the message the user is writing, as typing it would leave it, without an AI note.
pub fn set_draft(controller: &(impl AsWorkspace + ?Sized), text: &str) {
    let controller = &controller.as_workspace();
    if let Some(panel) = panel::of(controller) {
        let ui = panel.built_ui();
        ui.message.setString(&ns(text));
        ui.show_placeholder();
    }
}

/// Types `text` at the end of the message, as the keyboard does.
pub fn type_text(controller: &(impl AsWorkspace + ?Sized), text: &str) {
    let controller = &controller.as_workspace();
    let Some(panel) = panel::of(controller) else { return };
    let ui = panel.built_ui();
    let view = &ui.message;
    let end = view.string().length();
    // SAFETY: Inserting a string at the end of the text view's own text, which its range covers.
    unsafe { view.insertText_replacementRange(&ns(text), NSRange::new(end, 0)) };
}

/// "Widerrufen" under a message the model wrote, as ⌘Z in the field does.
pub fn undo(controller: &(impl AsWorkspace + ?Sized)) {
    let controller = &controller.as_workspace();
    if let Some(panel) = panel::of(controller) {
        panel.undo_message();
    }
}

/// "Gesendeten Inhalt zeigen".
pub fn show_sent(controller: &(impl AsWorkspace + ?Sized)) {
    let controller = &controller.as_workspace();
    if let Some(panel) = panel::of(controller) {
        panel.show_sent();
    }
}

/// The progress row's cancel button.
pub fn cancel(controller: &(impl AsWorkspace + ?Sized)) {
    let controller = &controller.as_workspace();
    if let Some(panel) = panel::of(controller) {
        panel.cancel_message();
    }
}

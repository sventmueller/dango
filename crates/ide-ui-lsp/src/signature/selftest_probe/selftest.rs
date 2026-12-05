use crate::editor::Editor;

/// The text the window shows for `view`, and the part set apart as the active parameter; `None` when closed.
pub fn shown(view: &dyn Editor) -> Option<(String, String)> {
    let help = crate::signature::open_for(&crate::host::state().signature_help, view)?;
    let text = help.field.stringValue().to_string();
    Some((text, help.announced.borrow().clone()))
}

/// The window, for a picture.
pub fn panel() -> Option<objc2::rc::Retained<objc2_app_kit::NSPanel>> {
    crate::host::state()
        .signature_help
        .help
        .borrow()
        .as_ref()
        .map(|h| h.panel.clone())
}

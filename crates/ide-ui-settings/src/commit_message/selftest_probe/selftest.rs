use objc2::DefinedClass;
use objc2::rc::Retained;

/// The part on view, once the settings window built it.
fn shown() -> Option<Retained<crate::commit_message::CommitMessageSettings>> {
    crate::host::host()
        .state()
        .commit_message_settings
        .shown
        .borrow()
        .clone()
}

/// The line about consent and whether its button can take permissions back.
pub(crate) fn allowed() -> Option<(String, bool)> {
    let shown = shown()?;
    let views = shown.ivars().views.get()?;
    Some((views.allowed.stringValue().to_string(), views.revoke.isEnabled()))
}

/// How far right the part's controls reach past the left edge of the provider's menu, and the column's width;
/// scrolls the part into view first.
pub(crate) fn reach() -> Option<(f64, f64)> {
    let shown = shown()?;
    let views = shown.ivars().views.get()?;
    views.revoke.scrollRectToVisible(views.revoke.bounds());
    let in_window = |view: &objc2_app_kit::NSView| view.convertRect_toView(view.bounds(), None);
    let left = in_window(&views.endpoint).origin.x;
    let right = |view: &objc2_app_kit::NSView| {
        let frame = in_window(view);
        frame.origin.x + frame.size.width - left
    };
    let reach = [
        right(&views.endpoint),
        right(&views.model),
        right(&views.allowed),
        right(&views.revoke),
    ]
    .into_iter()
    .fold(0.0, f64::max);
    Some((reach, crate::commit_message::form::CONTROLS))
}

/// Takes every permission back, as the button does.
pub(crate) fn revoke() {
    if let Some(shown) = shown() {
        ide_ui_git::message::source::revoke_all();
        shown.fill();
    }
}

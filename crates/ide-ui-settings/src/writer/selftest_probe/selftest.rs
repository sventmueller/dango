use objc2::DefinedClass;
use objc2::rc::Retained;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    CommitMessages,
    Rewriting,
}

/// The part on view, once the settings window built it.
fn shown(part: Part) -> Option<Retained<crate::writer::WriterSettings>> {
    match part {
        Part::CommitMessages => {
            let agent = crate::selftest_probe::agent_tab()?;
            agent.ivars().commit_message.shown.borrow().clone()
        }
        Part::Rewriting => {
            let agents = crate::selftest_probe::agents_tab()?;
            agents.ivars().rewriting.shown.borrow().clone()
        }
    }
}

/// The line about consent and whether its button can take permissions back.
pub(crate) fn allowed(part: Part) -> Option<(String, bool)> {
    let shown = shown(part)?;
    let views = shown.ivars().views.get()?;
    Some((views.allowed.stringValue().to_string(), views.revoke.isEnabled()))
}

/// How far right the part's controls reach past the left edge of the provider's menu, and the column's width;
/// scrolls the part into view first.
pub(crate) fn reach(part: Part) -> Option<(f64, f64)> {
    let shown = shown(part)?;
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
    Some((reach, crate::writer::form::CONTROLS))
}

/// Takes every permission back, as the button does.
pub(crate) fn revoke(part: Part) {
    if let Some(shown) = shown(part) {
        shown.revoke();
    }
}

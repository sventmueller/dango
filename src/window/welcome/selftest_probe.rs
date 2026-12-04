//! What the self-test reads from the welcome page and presses on it.

use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSTextField, NSUserInterfaceItemIdentification, NSView};

use super::super::WindowController;
use super::{find, page};

/// The project's start page as it shows; a page without a folder has neither title nor path.
pub(crate) struct WelcomeSeen {
    pub(crate) title: String,
    pub(crate) path: String,
    /// The status line, empty while it hides.
    pub(crate) status: String,
    /// The titles of the buttons that start work.
    pub(crate) starts: Vec<String>,
    /// The titles of what there is to continue, as `kind:title` with the kinds `session`, `file` and `order`.
    pub(crate) continued: Vec<String>,
}

/// What the welcome page of `controller`'s window shows, while it has one.
pub(crate) fn welcome_seen(controller: &WindowController) -> Option<WelcomeSeen> {
    let page = page(controller)?;
    let text = |id: &str| {
        find(&page, id)
            .and_then(|view| view.downcast::<NSTextField>().ok())
            .filter(|field| !field.isHidden())
            .map(|field| field.stringValue().to_string())
            .unwrap_or_default()
    };
    let titles = |prefix: &str| -> Vec<(String, String)> {
        let mut found = Vec::new();
        buttons(&page, prefix, &mut found);
        found
            .iter()
            .map(|(id, button)| (id.trim_start_matches(prefix).to_string(), button.title().to_string()))
            .collect()
    };
    Some(WelcomeSeen {
        title: text("welcome.title"),
        path: text("welcome.path"),
        status: text("welcome.status"),
        starts: titles("welcome.start.").into_iter().map(|(_, title)| title).collect(),
        continued: titles("welcome.continue.")
            .into_iter()
            .map(|(id, title)| format!("{}:{title}", id.split('.').next().unwrap_or("")))
            .collect(),
    })
}

/// Clicks the button of the welcome page of `controller`'s window titled `title`; whether there was one.
pub(crate) fn press_welcome(controller: &WindowController, title: &str) -> bool {
    let Some(page) = page(controller) else { return false };
    let mut found = Vec::new();
    buttons(&page, "welcome.", &mut found);
    let Some((_, button)) = found
        .into_iter()
        .find(|(_, button)| button.title().to_string() == title)
    else {
        return false;
    };
    // SAFETY: The sender may be nil; the button sends its own action with itself as the sender.
    unsafe { button.performClick(None) };
    true
}

/// The buttons below `view` whose name starts with `prefix`, in the order they stand, with their names.
fn buttons(view: &NSView, prefix: &str, found: &mut Vec<(String, Retained<NSButton>)>) {
    for sub in view.subviews().iter() {
        let id = sub.identifier().map(|id| id.to_string()).unwrap_or_default();
        if id.starts_with(prefix)
            && let Ok(button) = sub.clone().downcast::<NSButton>()
        {
            found.push((id, button));
            continue;
        }
        buttons(&sub, prefix, found);
    }
}

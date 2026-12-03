//! What the self-test reads from and does with the popover, kept out of its production code.

use std::sync::atomic::AtomicUsize;

use super::*;

/// The lines of the open popover, each with its buttons; none while it is closed.
pub fn lines() -> Option<Vec<String>> {
    of().filter(|a| a.is_shown()).map(|activity| activity.listed())
}

/// Opens the popover with what runs in `workspace`, as its toolbar item does: its lines and the item's tooltip.
pub fn inspect(workspace: WorkspaceId) -> (Vec<String>, String) {
    let Some(activity) = of() else {
        return (Vec::new(), String::new());
    };
    activity.show(workspace);
    let tooltip = activity
        .items(workspace)
        .first()
        .and_then(|i| i.toolTip())
        .map(|t| t.to_string())
        .unwrap_or_default();
    (activity.listed(), tooltip)
}

/// Closes the popover, for the self-test's later pictures.
pub fn close() {
    if let Some(activity) = of() {
        activity.close();
    }
}

/// Clicks the first button of the open popover titled `title`; whether there was one.
pub fn press(title: &str) -> bool {
    let Some(activity) = of().filter(|a| a.is_shown()) else {
        return false;
    };
    let button = activity.ivars().shown.borrow().as_ref().and_then(|shown| {
        shown
            .lines
            .iter()
            .flat_map(|line| &line.buttons)
            .find(|(_, shown)| *shown == title)
            .map(|(button, _)| button.clone())
    });
    let Some(button) = button else { return false };
    // SAFETY: A click without a sender, on the main thread, sends the button's action as a real click does.
    unsafe { button.performClick(None) };
    true
}

/// The content of the open popover, for a picture.
pub fn view() -> Option<Retained<NSView>> {
    of().filter(|a| a.is_shown())?;
    content()
}

/// The content the popover has or had when it last showed.
pub fn content() -> Option<Retained<NSView>> {
    let popover = of()?.ivars().popover.borrow().clone()?;
    Some(popover.contentViewController()?.view())
}

/// How often the popover changed the texts of its rows in place.
pub(super) static UPDATED: AtomicUsize = AtomicUsize::new(0);

/// How often the popover changed the texts of its rows in place, for the self-test.
pub fn updated_in_place() -> usize {
    UPDATED.load(Ordering::Relaxed)
}

impl Activity {
    fn listed(&self) -> Vec<String> {
        self.sections()
            .iter()
            .flat_map(Section::lines)
            .map(|l| format!("{} — {} [{}]", l.title(), l.detail(), l.button_titles().join(", ")))
            .collect()
    }
}

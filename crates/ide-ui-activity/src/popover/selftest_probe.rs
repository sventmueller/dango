//! What the self-test reads from and does with the popover, kept out of its production code.

use std::sync::atomic::AtomicUsize;

use super::*;

fn of(state: &State) -> Option<Retained<Activity>> {
    state.activity.borrow().clone()
}

/// The lines of the open popover, each with its buttons; none while it is closed.
pub(crate) fn lines(state: &State) -> Option<Vec<String>> {
    of(state).filter(|a| a.is_shown()).map(|activity| activity.listed())
}

/// Opens the popover with what runs in `workspace`, as its toolbar item does: its lines and the item's tooltip.
pub(crate) fn inspect(state: &State, workspace: WorkspaceId) -> (Vec<String>, String) {
    let Some(activity) = of(state) else {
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
pub(crate) fn close(state: &State) {
    if let Some(activity) = of(state) {
        activity.close();
    }
}

/// Clicks the first button of the open popover titled `title`; whether there was one.
pub(crate) fn press(state: &State, title: &str) -> bool {
    let Some(activity) = of(state).filter(|a| a.is_shown()) else {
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
pub(crate) fn view(state: &State) -> Option<Retained<NSView>> {
    of(state).filter(|a| a.is_shown())?;
    content(state)
}

/// The content the popover has or had when it last showed.
pub(crate) fn content(state: &State) -> Option<Retained<NSView>> {
    let popover = of(state)?.ivars().popover.borrow().clone()?;
    Some(popover.contentViewController()?.view())
}

/// How often the popover changed the texts of its rows in place.
pub(super) static UPDATED: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn updated_in_place() -> usize {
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

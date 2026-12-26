use objc2_app_kit::NSAccessibility;

use crate::LspState;
use crate::editor::{Editor, state_of};

/// The titles of the menu of actions on screen for `view`, in order.
pub fn shown(view: &dyn Editor) -> Option<Vec<String>> {
    let serial = view.lsp().borrow().serial;
    let state = state_of(view);
    let shown = state.code_actions.shown.borrow();
    let shown = shown.as_ref().filter(|s| s.serial == serial)?;
    Some(
        shown
            .menu
            .itemArray()
            .iter()
            .map(|item| item.title().to_string())
            .collect(),
    )
}

/// Closes the menu on screen and chooses its first item whose title starts with `title`, as a click does.
pub fn choose(state: &LspState, title: &str) -> bool {
    let found = state.code_actions.shown.borrow().as_ref().and_then(|shown| {
        shown.menu.cancelTrackingWithoutAnimation();
        shown
            .actions
            .iter()
            .position(|action| crate::actions::title(action).starts_with(title))
    });
    found.is_some_and(|index| {
        crate::actions::choose(state, index);
        true
    })
}

/// Clicks the first item of the menu on screen whose title starts with `title`, which sends its action to the
/// menu's chooser as a click does; whether there was one.
pub fn click(state: &LspState, title: &str) -> bool {
    let menu = state
        .code_actions
        .shown
        .borrow()
        .as_ref()
        .map(|shown| shown.menu.clone());
    let Some(menu) = menu else { return false };
    let index = menu
        .itemArray()
        .iter()
        .position(|item| item.title().to_string().starts_with(title));
    index
        .and_then(|index| isize::try_from(index).ok())
        .is_some_and(|index| {
            menu.performActionForItemAtIndex(index);
            true
        })
}

/// Presses the bulb of `view` as a click does; whether it was on view.
pub fn press_bulb(view: &dyn Editor) -> bool {
    let Some(bulb) = view.lsp().borrow().actions.bulb.clone() else {
        return false;
    };
    let (Some(action), Some(mtm)) = (bulb.action(), objc2::MainThreadMarker::new()) else {
        return false;
    };
    if bulb.isHidden() {
        return false;
    }
    let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
    // SAFETY: The bulb's own action and target, with the bulb as the sender, as AppKit sends them on a click.
    unsafe { app.sendAction_to_from(action, bulb.target().as_deref(), Some(&bulb)) }
}

/// Forgets the menu shown, so the next one is told apart.
pub fn forget(state: &LspState) {
    if let Some(shown) = state.code_actions.shown.borrow_mut().take() {
        shown.menu.cancelTrackingWithoutAnimation();
    }
}

/// What VoiceOver calls the bulb of `view` while it shows, and its frame in the window.
pub fn bulb(view: &dyn Editor) -> Option<(String, objc2_foundation::NSRect)> {
    let bulb = view.lsp().borrow().actions.bulb.clone()?;
    if bulb.isHidden() || bulb.window().is_none() {
        return None;
    }
    let label = bulb.accessibilityLabel().map(|l| l.to_string()).unwrap_or_default();
    Some((label, bulb.convertRect_toView(bulb.bounds(), None)))
}

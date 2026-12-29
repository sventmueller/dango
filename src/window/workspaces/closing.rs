//! Closing workspaces, as `ide_workspaces::closing` decides under Dango's policy: the window's close button and
//! "Fenster schließen" close the whole window with all its workspaces after one question about what those off screen
//! would lose, and quit the app when it is the last window, as Tapa does; removing one from the list closes only it,
//! and the next takes its place. Closing tabs never closes a workspace: without its last one it shows the welcome tab.
//! Workspaces turned off, every window's workspaces come apart into windows of their own.

use std::rc::Rc;

use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::NSWindow;
use objc2_foundation::NSRect;
use splat_i18n::{t, tf};

use ide_ui_common::alert::{Alert, Role, first};
use ide_workspaces::closing::{self as rules, LastTabClosed};

use super::{POLICY, Workspace, members};
use crate::editor::Again;
use crate::window::AppContext;
use crate::window::WindowController;
use crate::window::folder::replace::losses_of;
use crate::window::tabs::TabWindow;
use ide_window_model::closing::Losses;

/// Whether closing `window`, one of `controller`'s tabs, closes the whole group instead, which then asks first: it
/// does for a click on the window's close button while the workspace that shows has others off screen, and the app
/// quits instead when it is the last window (`closes_app_instead`). A close of a
/// tab by its own button closes only the tab, which AppKit tells apart from the window's only by where the click was.
pub(crate) fn closes_group_instead(controller: &WindowController, window: &NSWindow) -> bool {
    if !close_button_clicked(window) {
        return false;
    }
    let state = controller.workspace().state;
    if !state.closing_window.replace(true) {
        controller.later(|controller| controller.workspace().state.closing_window.set(false));
    }
    if !rules::closes_whole_window(
        controller.workspace().is_away(),
        others(controller).len(),
        closes_app_instead(controller),
    ) {
        return false;
    }
    if !state.group_close_asked.replace(true) {
        controller.later(|controller| {
            controller.close_window();
            controller.workspace().state.group_close_asked.set(false);
        });
    }
    true
}

/// Whether closing `controller`'s window quits the app instead, as in Tapa: while workspaces are on, closing the
/// app's last window keeps every workspace, tab and session for the next start, which a quit writes down.
pub(crate) fn closes_app_instead(controller: &WindowController) -> bool {
    let group = controller.context().workspaces().of(controller.id());
    let others_shown = controller
        .context()
        .windows()
        .all()
        .iter()
        .any(|other| !other.is_closed() && !group.contains(other.id().get()));
    rules::window(&POLICY, super::enabled(), false, others_shown) == rules::Window::Quit
}

/// Quits the app as its menu item does, from a run loop timer: a quit that waits for running processes needs the
/// main queue free, which a block of it would hold.
pub(crate) fn quit(controller: &WindowController) {
    let app = objc2_app_kit::NSApplication::sharedApplication(controller.mtm());
    let object: &objc2::runtime::NSObject = &app;
    // SAFETY: `terminate:` takes the sender, here none; the run loop retains the application until the call.
    unsafe {
        objc2_foundation::NSObjectNSDelayedPerforming::performSelector_withObject_afterDelay(
            object,
            objc2::sel!(terminate:),
            None,
            0.0,
        );
    }
}

/// Whether the event AppKit handles now is a click on `window`'s close button.
fn close_button_clicked(window: &NSWindow) -> bool {
    use objc2_app_kit::{NSApplication, NSEventType, NSWindowButton};
    let Some(event) = NSApplication::sharedApplication(window.mtm()).currentEvent() else {
        return false;
    };
    if !matches!(event.r#type(), NSEventType::LeftMouseUp | NSEventType::LeftMouseDown) {
        return false;
    }
    let Some(button) = window.standardWindowButton(NSWindowButton::CloseButton) else {
        return false;
    };
    // In full screen the button sits in the window AppKit shows the toolbar in, not in `window`.
    let Some(home) = button.window() else { return false };
    if !event
        .window(window.mtm())
        .is_some_and(|own| std::ptr::eq(&*own, &*home))
    {
        return false;
    }
    let point = button.convertPoint_fromView(event.locationInWindow(), None);
    objc2_foundation::NSPointInRect(point, button.bounds())
}

/// The workspaces of `controller`'s group but itself.
pub(super) fn others(controller: &WindowController) -> Vec<Retained<WindowController>> {
    members(controller)
        .into_iter()
        .filter(|member| member.id() != controller.id())
        .collect()
}

impl Workspace<'_> {
    /// Closes the workspace that shows with every other of its group: first a question about what the others would
    /// lose, then its own documents' questions; the others close once all agreed. Whether there were others.
    pub(in crate::window) fn close_group(&self) -> bool {
        if self.is_away() {
            return false;
        }
        let others = others(self.controller);
        if others.is_empty() {
            return false;
        }
        let Some(window) = self.controller.window() else {
            return true;
        };
        let projects = members(self.controller)
            .iter()
            .filter(|member| !member.workspace().is_central())
            .count();
        let this = objc2::rc::Weak::from(self.controller);
        let again: Again = Rc::new(move |_| {
            if let Some(this) = this.load()
                && !this.workspace().is_away()
                && this.window().is_some_and(|window| window.attachedSheet().is_none())
            {
                this.close_window();
            }
        });
        if !crate::editor::settled(self.controller.context().editor(), &others, &again) {
            return true;
        }
        let mut losses = Losses::default();
        for other in &others {
            losses.add(losses_of(other));
        }
        if losses.is_empty() {
            self.controller.close_window_with(others);
            return true;
        }
        let this = objc2::rc::Weak::from(self.controller);
        let question = if projects > 1 {
            tf(
                "Alle {} Arbeitsbereiche dieses Fensters schließen?",
                &[&projects.to_string()],
            )
        } else {
            t("Dieses Fenster schließen?").to_owned()
        };
        Alert::new(self.controller.mtm(), &question)
            .warning()
            .informative(&losses.detail())
            .button(t("Alles schließen"), Role::Destructive)
            .button(t("Abbrechen"), Role::CancelOnEscape)
            .sheet(&window, move |response| {
                if first(response)
                    && let Some(this) = this.load()
                {
                    // Closing may wait for a save of this workspace, during which nothing saves what the user gave up.
                    for other in &others {
                        crate::editor::discard_changes(other.context().editor(), &**other);
                    }
                    this.close_window_with(others);
                }
            });
        true
    }

    /// A close was refused: every editor of the group keeps its text after all, those of workspaces that were to close
    /// with this one included.
    pub(in crate::window) fn keep_texts(&self) {
        self.stays();
        for member in members(self.controller) {
            crate::editor::store_copies(member.context().editor(), &*member);
        }
    }

    /// Whether closing the window's last tab leaves the workspace open with the welcome tab instead of closing it: while
    /// workspaces are on, unless the window itself closes, by its close button, "Fenster schließen" or removing it.
    pub(in crate::window) fn keeps(&self) -> bool {
        let closing = self.state.closing_window.get()
            || self.controller.is_closed()
            || self.controller.context().session().is_quitting();
        rules::last_tab(&POLICY, super::enabled(), closing) == LastTabClosed::Welcome
    }

    /// Shows the welcome page in `tab`, a workspace's only one, whose last document closed.
    pub(in crate::window) fn welcome_in(&self, tab: &Rc<TabWindow>) {
        self.controller.tabs().open_into(tab, tab.panes.active(), || {
            crate::window::welcome::add(self.controller);
        });
        self.controller.tabs().retitle(None);
    }

    /// Closes every document of the window's last tab, as its close button asks, which leaves the welcome page.
    pub(in crate::window) fn close_last_tab(&self, tab: &Rc<TabWindow>) {
        let ids = crate::window::documents::ids_of(&tab.documents());
        self.controller.tabs().close_together(&ids, |controller| {
            for id in controller.tabs().ids() {
                controller.tabs().close_now(id);
            }
        });
    }

    /// Puts the welcome tab in the place of `closing`, the window's last tab, which closes with its window, so the
    /// workspace stays.
    pub(in crate::window) fn welcome_in_place_of(&self, closing: &Rc<TabWindow>) {
        let replacement = self.controller.tabs().new_window(|_| {});
        replacement.window().setFrame_display(closing.window().frame(), false);
        let on_screen = closing.window().isVisible() && !self.is_away();
        let collapsed = closing.sidebar_collapsed();
        self.controller.tabs().make_current(&replacement);
        if on_screen {
            replacement.window().makeKeyAndOrderFront(None);
            self.controller.sidebar().fit(&replacement, collapsed);
        }
        self.welcome_in(&replacement);
    }

    /// Closes a workspace off screen without asking, as its group closes: unsaved changes are let go.
    pub(in crate::window) fn close_quietly(&self) {
        crate::editor::discard_changes(self.controller.context().editor(), self.controller);
        let windows: Vec<objc2::rc::Weak<NSWindow>> = self
            .controller
            .tabs()
            .all()
            .iter()
            .map(|tab| objc2::rc::Weak::from(&*tab.window()))
            .collect();
        self.controller.close_windows(&windows);
    }

    /// Removes the workspace: its window closes alone with its own questions, and once it closed, the server takes
    /// it off its list.
    pub(crate) fn remove(&self) {
        *self.state.removing.borrow_mut() = super::listed::listed_as(self.controller);
        self.close_removed();
    }

    /// The window does not close after all, so a later close of it removes nothing from the server's list.
    pub(crate) fn stays(&self) {
        self.state.removing.take();
    }

    /// Closes the workspace, which the server no longer lists: it shows first, so its questions have a window, then
    /// closes alone.
    pub(crate) fn close_removed(&self) {
        if self.is_away() {
            super::show(self.controller);
        }
        self.controller.close_window_alone();
    }

    /// The window closed: it leaves its group, and the next workspace takes its place when it showed.
    pub(in crate::window) fn leave_group(&self) {
        let cx = self.controller.context();
        if let Some((server, id)) = self.state.removing.borrow_mut().take() {
            cx.beyond().workspaces.remove_closed(cx, server, id);
        }
        let shown = !self.is_away();
        let place = self.controller.window().map(|window| window.frame());
        let others: Vec<u64> = others(self.controller).iter().map(|other| other.id().get()).collect();
        let next = cx
            .workspaces()
            .update(self.controller.id(), |group| group.remove(self.controller.id().get()));
        let next = next.map(|next| super::central::rather_a_project(cx, next, &others));
        match (next.filter(|_| shown), place) {
            (Some(next), Some(place)) => {
                crate::window::deliver(ide_ui_common::workspace_host::WindowId::new(next), move |next| {
                    if next.workspace().is_away() {
                        next.workspace().come_back_at(place, None, None);
                    }
                    super::refresh(next);
                    crate::window::record::changed();
                });
            }
            _ => {
                if let Some(other) = others.first().and_then(|id| cx.windows().get(*id)) {
                    super::refresh(&other);
                }
            }
        }
    }
}

/// Every group comes apart: its workspaces off screen show as windows of their own, a step aside from the one that
/// showed.
pub(super) fn come_apart(cx: &AppContext) {
    super::central::withdraw(cx);
    for group in cx.workspaces().clear() {
        let shown = group.selected().and_then(|id| cx.windows().get(id));
        let place = shown
            .as_ref()
            .and_then(|shown| shown.window())
            .map(|window| window.frame());
        let mut offset = 0.0;
        for member in group.ids().into_iter().filter_map(|id| cx.windows().get(id)) {
            if !member.workspace().is_away() {
                continue;
            }
            offset += CASCADE;
            let at = place.map(|place| moved(place, offset));
            if let Some(at) = at.or_else(|| member.window().map(|window| window.frame())) {
                member.workspace().come_back_at(at, None, None);
            }
        }
        if let Some(shown) = shown
            && let Some(window) = shown.window()
        {
            window.makeKeyAndOrderFront(None);
        }
    }
    for window in cx.windows().all() {
        window.folder().update_title();
        window.workspace().refresh_panel();
    }
    crate::window::record::changed();
}

/// How far each window that comes apart moves off the one before.
const CASCADE: f64 = 22.0;

fn moved(frame: NSRect, by: f64) -> NSRect {
    let mut frame = frame;
    frame.origin.x += by;
    frame.origin.y -= by;
    frame
}

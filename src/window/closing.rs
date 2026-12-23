//! AppKit window closes and their persisted server-tab requests.

use std::cell::Cell;
use std::rc::Rc;

use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::NSWindow;

use super::tabs::TabWindow;
use super::{Document, WindowController, WindowId, documents, frame, layout, workspaces};
use crate::util::{FlagGuard, main_soon};

/// How far a window is in closing.
#[derive(Default)]
pub(super) struct State {
    /// Whether the window closed; it stays among the open ones until the main queue gets to it, but has nothing left
    /// to write down.
    closed: Cell<bool>,
    /// Whether several of the window's tabs close at once, whose layout was kept before the first went.
    tabs_close: Cell<bool>,
}

impl State {
    pub(super) fn is_closed(&self) -> bool {
        self.closed.get()
    }

    /// Whether the layout is still the one to keep: not once the first of several tabs went.
    pub(super) fn keeps_layout(&self) -> bool {
        !self.tabs_close.get()
    }

    /// Counts the tabs as closing at once until the guard drops.
    fn tabs_close(&self) -> FlagGuard<'_> {
        FlagGuard::raise(&self.tabs_close)
    }
}

impl WindowController {
    /// The window's last tab closes: its layout is kept, and what runs for its folder ends.
    pub(super) fn window_closes(&self) {
        layout::save(self);
        frame::save(self);
        self.ivars().closing.closed.set(true);
        self.folder().closes();
        // A remote workspace that closes while the app runs on is gone, with its connection and its folders here.
        if let Some(remote) = crate::window::remote_of(self)
            && !self.context().session().is_quitting()
        {
            remote.forget();
        }
        ide_ui_activity::workspace_closed(self.context().activity(), self.handle().id());
        self.workspace().leave_group();
        main_soon_unregister(self.id());
    }

    /// Closes the window, and with it the other workspaces of its group.
    pub(super) fn close_window(&self) {
        if workspaces::closes_app_instead(self) {
            return workspaces::quit(self);
        }
        if !self.workspace().close_group() {
            self.close_window_alone();
        }
    }

    /// Closes the window's tabs, but not the other workspaces of its group.
    pub(super) fn close_window_alone(&self) {
        self.close_window_with(Vec::new());
    }

    /// Closes the tabs of the window in front once each of their documents agrees, asked one after the other; one
    /// that refuses keeps them all, and `others`, workspaces of its group off screen, close quietly once all agreed.
    /// The layout is the one before the first tab closed.
    pub(super) fn close_window_with(&self, others: Vec<Retained<WindowController>>) {
        self.restoring().finish();
        let Some(current) = self.tabs().current() else { return };
        let windows: Vec<Retained<NSWindow>> = current
            .window()
            .tabbedWindows()
            .map(|tabbed| tabbed.iter().collect())
            .unwrap_or_else(|| vec![current.window().clone()]);
        let documents: Vec<Rc<Document>> = windows
            .iter()
            .filter_map(|window| self.tabs().of_window(window))
            .flat_map(|tab| tab.documents())
            .collect();
        let weak: Vec<objc2::rc::Weak<NSWindow>> =
            windows.iter().map(|window| objc2::rc::Weak::from(&**window)).collect();
        let close: documents::Close = Rc::new(move |controller: &WindowController| {
            close_together(controller, &weak, &others);
        });
        if !crate::leitstand::may_close(self.context(), self, self.mtm())
            || !self.tabs().may_close(&documents::ids_of(&documents), Rc::clone(&close))
        {
            return;
        }
        close(self);
    }

    /// Closes `windows`, the tabs of a window whose documents agreed; the layout is the one before the first closed.
    pub(super) fn close_windows(&self, windows: &[objc2::rc::Weak<NSWindow>]) {
        layout::save(self);
        let _closing = self.ivars().closing.tabs_close();
        let _window = self.workspace().whole_window_closes();
        self.workspace().loosen();
        for window in windows.iter().filter_map(objc2::rc::Weak::load) {
            window.close();
        }
    }
}

/// One of several tabs of `controller`'s window closes. The close button closes a tab group's windows one by one in the
/// same pass, so the layout is kept before the first goes; a single tab's close is written down again once the record
/// follows.
pub(super) fn keep_layout_before(controller: &WindowController) {
    let state = &controller.ivars().closing;
    if state.keeps_layout() {
        layout::save(controller);
        state.tabs_close.set(true);
        controller.later(|controller| controller.ivars().closing.tabs_close.set(false));
    }
}

/// Drops the window controller with `id` from the open windows once AppKit is done closing its window.
fn main_soon_unregister(id: WindowId) {
    main_soon(move || {
        crate::context::app().windows().remove(id.get());
        crate::session::changed();
    });
}

pub(super) fn tab_may_close(controller: &WindowController, window: &NSWindow, tab: &TabWindow) -> bool {
    let weak = Weak::from(window);
    let close: documents::Close = Rc::new(move |controller| {
        if let Some(window) = weak.load()
            && let Some(tab) = controller.tabs().of_window(&window)
            && native_tab_close_ready(controller, &window, &tab)
        {
            window.close();
        }
    });
    let may = (!controller.tabs().is_last()
        || crate::leitstand::may_close(controller.context(), controller, controller.mtm()))
        && controller.tabs().may_close(&documents::ids_of(&tab.documents()), close);
    if !may {
        let titles: Vec<String> = tab.documents().iter().map(|document| document.title()).collect();
        crate::diag::report("closing a tab", format!("the close of {titles:?} waits or was refused"));
    }
    may && native_tab_close_ready(controller, window, tab)
}

fn native_tab_close_ready(controller: &WindowController, window: &NSWindow, tab: &TabWindow) -> bool {
    let weak = Weak::from(window);
    let ids = documents::ids_of(&tab.documents());
    crate::server_tabs::keep_before(
        controller,
        ids.into_iter().map(|id| (controller, id)),
        move |controller| {
            if let Some(window) = weak.load()
                && let Some(tab) = controller.tabs().of_window(&window)
                && native_tab_close_ready(controller, &window, &tab)
            {
                window.close();
            }
        },
    )
}

fn close_together(controller: &WindowController, windows: &[Weak<NSWindow>], others: &[Retained<WindowController>]) {
    let here = windows
        .iter()
        .filter_map(Weak::load)
        .filter_map(|window| controller.tabs().of_window(&window))
        .flat_map(|tab| documents::ids_of(&tab.documents()))
        .map(|id| (controller, id));
    let away = others
        .iter()
        .flat_map(|controller| controller.tabs().ids().into_iter().map(|id| (&**controller, id)));
    let (again_windows, again_others) = (windows.to_vec(), others.to_vec());
    let kept = crate::server_tabs::keep_before(controller, here.chain(away), move |controller| {
        close_together(controller, &again_windows, &again_others);
    });
    if kept {
        for other in others {
            other.workspace().close_quietly();
        }
        controller.close_windows(windows);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layout_stays_as_it_was_before_the_first_of_several_tabs_closed() {
        let state = State::default();
        assert!(state.keeps_layout() && !state.is_closed());
        {
            let _outer = state.tabs_close();
            drop(state.tabs_close());
            assert!(!state.keeps_layout());
        }
        assert!(state.keeps_layout());
    }
}

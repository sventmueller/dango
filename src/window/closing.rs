//! AppKit window closes and their persisted server-tab requests.

use std::rc::Rc;

use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::NSWindow;

use super::tabs::TabWindow;
use super::{Document, WindowController, documents, layout, workspaces};
use crate::util::FlagGuard;

impl WindowController {
    /// Closes the window, and with it the other workspaces of its group (E202).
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
        let Some(current) = self.current_tab() else { return };
        let windows: Vec<Retained<NSWindow>> = current
            .window()
            .tabbedWindows()
            .map(|tabbed| tabbed.iter().collect())
            .unwrap_or_else(|| vec![current.window().clone()]);
        let documents: Vec<Rc<Document>> = windows
            .iter()
            .filter_map(|window| self.tab_of_window(window))
            .flat_map(|tab| tab.documents())
            .collect();
        let weak: Vec<objc2::rc::Weak<NSWindow>> =
            windows.iter().map(|window| objc2::rc::Weak::from(&**window)).collect();
        let close: documents::Close = Rc::new(move |controller: &WindowController| {
            close_together(controller, &weak, &others);
        });
        if !crate::leitstand::may_close(self.context(), self, self.mtm())
            || !self.documents_may_close(&documents::ids_of(&documents), Rc::clone(&close))
        {
            return;
        }
        close(self);
    }

    /// Closes `windows`, the tabs of a window whose documents agreed; the layout is the one before the first closed.
    pub(super) fn close_windows(&self, windows: &[objc2::rc::Weak<NSWindow>]) {
        layout::save(self);
        let _closing = FlagGuard::raise(&self.ivars().closing);
        let _window = FlagGuard::raise(&self.ivars().workspace.closing_window);
        workspaces::loosen(self);
        for window in windows.iter().filter_map(objc2::rc::Weak::load) {
            window.close();
        }
    }
}

pub(super) fn tab_may_close(controller: &WindowController, window: &NSWindow, tab: &TabWindow) -> bool {
    let weak = Weak::from(window);
    let close: documents::Close = Rc::new(move |controller| {
        if let Some(window) = weak.load()
            && let Some(tab) = controller.tab_of_window(&window)
            && native_tab_close_ready(controller, &window, &tab)
        {
            window.close();
        }
    });
    let may = (!controller.is_last_tab()
        || crate::leitstand::may_close(controller.context(), controller, controller.mtm()))
        && controller.documents_may_close(&documents::ids_of(&tab.documents()), close);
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
                && let Some(tab) = controller.tab_of_window(&window)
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
        .filter_map(|window| controller.tab_of_window(&window))
        .flat_map(|tab| documents::ids_of(&tab.documents()))
        .map(|id| (controller, id));
    let away = others
        .iter()
        .flat_map(|controller| controller.tab_ids().into_iter().map(|id| (&**controller, id)));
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

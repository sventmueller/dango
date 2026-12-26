//! AppKit window closes and their persisted server-tab requests.

use std::rc::Rc;

use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::NSWindow;

use super::tabs::TabWindow;
use super::{Document, WindowController, WindowId, documents, frame, layout, workspaces};
use crate::util::main_soon;

impl WindowController {
    /// The window's last tab closes: its layout is kept, and what runs for its folder ends.
    pub(super) fn window_closes(&self) {
        layout::save(self);
        frame::save(self);
        self.ivars().closing.close();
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
        if !self.context().beyond().orders.may_close(self, self.mtm()) {
            return self.workspace().keep_texts();
        }
        if self.tabs().may_close(&documents::ids_of(&documents), Rc::clone(&close)) {
            close(self);
        }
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
        state.set_tabs_close(true);
        controller.later(|controller| controller.ivars().closing.set_tabs_close(false));
    }
}

/// Drops the window controller with `id` from the open windows once AppKit is done closing its window.
fn main_soon_unregister(id: WindowId) {
    main_soon(move || {
        crate::window::app().windows().remove(id.get());
        crate::window::record::changed();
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
        || controller
            .context()
            .beyond()
            .orders
            .may_close(controller, controller.mtm()))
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
    let documents: Vec<_> = ids.iter().map(|&id| (controller, id)).collect();
    let ready = controller.context().beyond().server_tabs.may_go(
        controller,
        &documents,
        Box::new(move |controller| {
            if let Some(window) = weak.load()
                && let Some(tab) = controller.tabs().of_window(&window)
                && native_tab_close_ready(controller, &window, &tab)
            {
                window.close();
            }
        }),
    );
    if ready {
        // A closing window has left its tab group, and with it its place, by the time AppKit tells its delegate.
        controller.tabs().keep_closed(&ids);
    }
    ready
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
    let documents: Vec<_> = here.chain(away).collect();
    let kept = controller.context().beyond().server_tabs.may_go(
        controller,
        &documents,
        Box::new(move |controller| close_together(controller, &again_windows, &again_others)),
    );
    if kept {
        // Tabs in other windows keep the workspace open.
        if controller.tabs().all().len() > windows.len() {
            let here = documents.iter().filter(|(owner, _)| std::ptr::eq(*owner, controller));
            controller
                .tabs()
                .keep_closed(&here.map(|(_, id)| *id).collect::<Vec<_>>());
        }
        for other in others {
            other.workspace().close_quietly();
        }
        controller.close_windows(windows);
    }
}

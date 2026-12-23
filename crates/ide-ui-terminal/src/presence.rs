//! Where a terminal view stands in its window: whether it has the keyboard focus, and what follows once it gets or
//! loses it, moves into another window or shows again.

mod model;

use std::cell::RefCell;

use objc2::DefinedClass;
use objc2::rc::Weak;
use objc2::runtime::AnyObject;
use objc2_app_kit::NSView;

use self::model::Focus;
use crate::view::TerminalView;
use ide_ui_common::util::{Observation, main_soon, observe_window_visibility};

/// The focus of a terminal view and what watches its window.
#[derive(Default)]
pub(crate) struct Presence {
    focus: Focus,
    observers: RefCell<Vec<Observation>>,
}

impl Presence {
    /// Whether keys typed now reach the view: it is the first responder of the key window.
    pub(crate) fn focused(&self) -> bool {
        self.focus.focused()
    }

    /// Stops watching the window, as the view goes.
    pub(crate) fn stop(&self) {
        self.observers.borrow_mut().clear();
    }

    pub(crate) fn became_first_responder(&self, view: &TerminalView) {
        self.focus.responds(true);
        self.follow_focus(view);
        crate::host::events_host().changed(view.id(), crate::Change::Focused);
        view.ivars().field.pass_keys(view);
    }

    pub(crate) fn resigned_first_responder(&self, view: &TerminalView) {
        self.focus.responds(false);
        view.ivars().keys.discard_marked(view);
        self.follow_focus(view);
    }

    pub(crate) fn moved_to_window(&self, view: &TerminalView) {
        let ivars = view.ivars();
        self.observers.borrow_mut().clear();
        let Some(window) = view.window() else {
            ivars.screen.left_window();
            ivars.metal.update_surface_visibility(view);
            return;
        };
        let weak = Weak::from(view);
        let recheck = move || {
            if let Some(view) = weak.load() {
                view.ivars().presence.look_again(&view);
            }
        };
        *self.observers.borrow_mut() = observe_window_visibility(&window, recheck);
        ivars.appearance.update_theme(view);
        ivars.grid.layout(view);
        self.look_again(view);
        // A view that moves into a window already in front, as a workspace switch in full screen does, hears of no
        // change of the window's visibility, and the window may become its tab group's selected one only after the move.
        let id = view.id();
        main_soon(move || {
            if let Some(view) = crate::find(id) {
                view.ivars().presence.look_again(&view);
            }
        });
    }

    fn look_again(&self, view: &TerminalView) {
        self.follow_focus(view);
        view.ivars().screen.occlusion_changed(view);
    }

    pub(crate) fn unhidden(&self, view: &TerminalView) {
        let ivars = view.ivars();
        ivars.metal.update_surface_visibility(view);
        ivars.screen.unhidden(view);
        let Some(window) = view.window() else { return };
        let idle = window.firstResponder().is_none_or(|responder| {
            let window_itself: &AnyObject = &window;
            let responder: &AnyObject = &responder;
            std::ptr::eq(responder, window_itself)
                || responder
                    .downcast_ref::<NSView>()
                    .is_some_and(NSView::isHiddenOrHasHiddenAncestor)
        });
        if idle {
            window.makeFirstResponder(Some(view));
        }
    }

    /// Tells the program, the cursor and secure keyboard entry once the focus came or went.
    fn follow_focus(&self, view: &TerminalView) {
        let ivars = view.ivars();
        ivars.grid.take_waiting(view);
        let key = view.window().is_some_and(|window| window.isKeyWindow());
        let Some(focused) = self.focus.settle(key) else {
            return;
        };
        ivars.screen.show_cursor();
        view.with_session(|session| session.focus(focused));
        ivars.screen.refresh(view, false);
        crate::secure::refresh();
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;

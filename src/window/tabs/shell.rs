//! The window a tab shows in, which a switch in full screen exchanges (E202): the windows in a full-screen Space stay,
//! and the tabs of the workspace that comes take them over with their live views, toolbar and undo.

use objc2::MainThreadOnly;
use objc2::rc::{Retained, Weak};
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{
    NSBackingStoreType, NSSplitViewController, NSTitlebarSeparatorStyle, NSToolbar, NSToolbarDisplayMode, NSView,
    NSWindow, NSWindowStyleMask, NSWindowToolbarStyle,
};
use objc2_foundation::{NSObjectProtocol, NSRect};

use super::{MIN_WINDOW_SIZE, TabWindow};
use crate::util::ns;
use crate::window::WindowController;

/// An empty window for a tab of `controller` at `rect`, keeping its tabs together by `identifier`.
pub(in crate::window) fn window(controller: &WindowController, identifier: &str, rect: NSRect) -> Retained<NSWindow> {
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable
        | NSWindowStyleMask::FullSizeContentView;
    // SAFETY: releasedWhenClosed is switched off right below, so Rust's reference stays the owner. A key view loop
    // made only when the keyboard moves would miss accessibility and a text view's ⌃Tab, which read it directly.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(controller.mtm()),
            rect,
            style,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: Switching it off keeps AppKit from releasing the window behind Rust's back.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setMinSize(MIN_WINDOW_SIZE);
    // Unset, AppKit works both sizes out from the window's constraints after every layout pass that changed them, about
    // a tenth of a key's main thread time (docs/snappy.md).
    window.setMinFullScreenContentSize(MIN_WINDOW_SIZE);
    window.setMaxFullScreenContentSize(objc2_foundation::NSSize::new(f64::from(u16::MAX), f64::from(u16::MAX)));
    // Documents and their views come and go after the window shows, past the key view loop AppKit makes once.
    window.setAutorecalculatesKeyViewLoop(true);
    window.setToolbarStyle(NSWindowToolbarStyle::Unified);
    window.setTitlebarSeparatorStyle(NSTitlebarSeparatorStyle::None);
    ide_ui_common::ground::prepare(&window);
    window.setTabbingIdentifier(&ns(identifier));
    window.setDelegate(Some(ProtocolObject::from_ref(controller)));
    window
}

pub(super) fn toolbar(controller: &WindowController) -> Retained<NSToolbar> {
    let toolbar = NSToolbar::initWithIdentifier(NSToolbar::alloc(controller.mtm()), &ns("IDEProjectToolbar"));
    toolbar.setDelegate(Some(ProtocolObject::from_ref(controller)));
    toolbar.setDisplayMode(NSToolbarDisplayMode::IconOnly);
    toolbar
}

/// The watches a tab keeps on `window`: the toolbar clear above the sidebar `slot` in full screen, and the documents'
/// column moving with the toolbar's window.
pub(super) fn watches(
    controller: &WindowController,
    window: &NSWindow,
    slot: &NSView,
    split: &NSSplitViewController,
) -> Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>> {
    let controller = Weak::from(controller);
    vec![
        crate::window::full_screen::follow_sidebar(window, slot, &split.splitView()),
        crate::window::full_screen::follow_toolbar_window(window, move || {
            if let Some(controller) = controller.load() {
                controller.sidebar().follow_toolbar();
            }
        }),
    ]
}

impl TabWindow {
    pub(in crate::window) fn undo_manager(&self) -> Retained<objc2_foundation::NSUndoManager> {
        self.undo.clone()
    }

    /// Takes the tab's views and toolbar out of its window, which is left empty and without a delegate.
    fn leave_window(&self) {
        let window = self.window();
        window.makeFirstResponder(None);
        window.setToolbar(None);
        window.setContentViewController(None);
        window.tab().setAccessoryView(None);
        window.setDelegate(None);
        let center = objc2_foundation::NSNotificationCenter::defaultCenter();
        for token in self.window_watch.borrow_mut().drain(..) {
            // SAFETY: The token came from this center's block-based `addObserverForName`.
            unsafe { center.removeObserver(token.as_ref()) };
        }
    }

    /// Puts the tab's views and `toolbar` into `window`, which shows the tab from now on.
    fn enter_window(&self, window: &NSWindow) {
        let Some(controller) = self.controller.load() else {
            return;
        };
        let size = window.contentRectForFrameRect(window.frame()).size;
        self.split.view().setFrameSize(size);
        window.setContentViewController(Some(&self.split));
        // A toolbar ties its sidebar separator to the split view of the window it joins and keeps it when moved.
        window.setToolbar(Some(&toolbar(&controller)));
        window.setDelegate(Some(ProtocolObject::from_ref(&*controller)));
        window.setTabbingIdentifier(&ns(&controller.tabbing_identifier()));
        *self.shell.borrow_mut() = objc2::Message::retain(window);
        *self.window_watch.borrow_mut() = watches(&controller, window, &self.slot, &self.split);
        self.shown_title.borrow_mut().clear();
        self.refresh();
    }

    /// Moves the tab with its live views out of its window into the empty `window`, leaving its own empty.
    pub(in crate::window) fn move_to(&self, window: &NSWindow) {
        self.leave_window();
        self.enter_window(window);
    }
}

/// `a` and `b` trade windows, each taking its live views and toolbar along.
pub(in crate::window) fn trade(a: &TabWindow, b: &TabWindow) {
    let (window_a, window_b) = (a.window(), b.window());
    a.leave_window();
    b.leave_window();
    a.enter_window(&window_b);
    b.enter_window(&window_a);
}

/// Closes `window`, emptied by a tab that moved out, without telling a controller.
pub(in crate::window) fn discard(window: &NSWindow) {
    window.setDelegate(None);
    let full_screen_group = window.tabbedWindows().filter(|tabbed| {
        tabbed.len() > 1
            && tabbed
                .iter()
                .any(|member| member.styleMask().contains(NSWindowStyleMask::FullScreen))
    });
    let Some(tabbed) = full_screen_group else {
        ide_ui_workspaces::swap::hide(window);
        window.close();
        return;
    };
    // Taken out of a full-screen tab group, a window gets a full-screen Space of its own from macOS, whose tile stays in
    // front of the Space as a still picture; closed as a tab other than the selected one, it just leaves the tab bar.
    if let Some(group) = window.tabGroup()
        && group
            .selectedWindow()
            .is_some_and(|selected| std::ptr::eq(&*selected, window))
        && let Some(other) = tabbed.iter().find(|member| !std::ptr::eq(&**member, window))
    {
        group.setSelectedWindow(Some(&other));
    }
    window.close();
}

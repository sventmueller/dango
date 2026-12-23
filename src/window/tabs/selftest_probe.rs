//! What the self-test reads from and does with the parts of `tabs.rs`, kept out of its production code.

use super::*;

impl Document {
    pub(crate) fn is_dirty(&self) -> bool {
        self.dirty.get()
    }
}

impl TabWindow {
    /// The progress ring beside the tab's title, while it shows in place of the dot.
    pub(crate) fn shown_ring(&self) -> Option<Ring> {
        let current = self.window().tab().accessoryView(self.window().mtm())?;
        let ring: &NSView = &self.ring;
        std::ptr::eq(&*current, ring)
            .then(|| objc2::DefinedClass::ivars(&*self.ring).shown.get())
            .flatten()
    }

    pub(crate) fn format_bar(&self) -> &crate::window::markdown::FormatBar {
        &self.format_bar
    }

    /// The frame of the format bar that shows in window coordinates: the tab's own over all panes, else the first
    /// pane's.
    pub(crate) fn format_bar_frame(&self) -> Option<NSRect> {
        let view = &self.format_bar.view;
        (!view.isHidden() && view.window().is_some())
            .then(|| view.convertRect_toView(view.bounds(), None))
            .or_else(|| self.panes.format_bar_frames().into_iter().next())
    }

    /// The share of the first of two parts side by side.
    pub(crate) fn share(&self) -> Option<f64> {
        self.panes.first_share()
    }

    /// Gives the first of two parts side by side `share` of the width, which it keeps as the tab changes size.
    pub(crate) fn set_share(&self, share: f64) {
        self.panes.set_first_share(share);
    }

    /// What the documents' badges say, left to right: the name and the close button's label of those that show.
    pub(crate) fn badges(&self) -> Vec<Option<(String, String)>> {
        use objc2_app_kit::NSAccessibility;
        self.documents()
            .iter()
            .map(|doc| {
                (!doc.badge.isHidden()).then(|| {
                    let label = doc
                        .close
                        .accessibilityLabel()
                        .map(|l| l.to_string())
                        .unwrap_or_default();
                    (doc.badge_title.stringValue().to_string(), label)
                })
            })
            .collect()
    }

    /// Drags the divider to `share` with the mouse: the drag and the release wait in the event queue, which the split
    /// view's tracking of the press reads.
    pub(crate) fn drag_share(&self, share: f64) {
        use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType};

        let Some(area) = self.panes.root_area() else { return };
        let Some(left) = area.subviews().iter().next().map(|first| first.frame().size.width) else {
            return;
        };
        let bounds = area.bounds();
        let target = bounds.size.width * share;
        let y = bounds.size.height / 2.0;
        let event = |kind: NSEventType, x: f64| {
            NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind,
                area.convertPoint_toView(NSPoint::new(x, y), None),
                NSEventModifierFlags::empty(),
                0.0,
                self.window().windowNumber(),
                None,
                0,
                1,
                1.0,
            )
        };
        let app = NSApplication::sharedApplication(self.window().mtm());
        for (kind, x) in [
            (NSEventType::LeftMouseDragged, (left + target) / 2.0),
            (NSEventType::LeftMouseDragged, target),
            (NSEventType::LeftMouseUp, target),
        ] {
            if let Some(event) = event(kind, x) {
                app.postEvent_atStart(&event, false);
            }
        }
        if let Some(down) = event(NSEventType::LeftMouseDown, left + 0.5) {
            // SAFETY: The split view takes the press, which lives for the call.
            let () = unsafe { objc2::msg_send![&*area, mouseDown: &*down] };
        }
    }

    /// The narrowest and widest the user may drag the sidebar to now.
    pub(crate) fn sidebar_range(&self) -> (f64, f64) {
        (self.sidebar.minimumThickness(), self.sidebar.maximumThickness())
    }

    /// Moves the sidebar's edge to `width`, as a drag of it does, at least to its narrowest, and gives the width the
    /// sidebar took.
    pub(crate) fn drag_sidebar(&self, width: f64) -> f64 {
        let split = self.split.splitView();
        split.setPosition_ofDividerAtIndex(width.max(self.sidebar.minimumThickness()), 0);
        split.layoutSubtreeIfNeeded();
        self.sidebar_width()
    }

    /// Folds the sidebar away or back, as the menu's command does.
    pub(crate) fn toggle_sidebar(&self) {
        // SAFETY: The action takes no sender.
        unsafe { self.split.toggleSidebar(None) };
    }

    /// Whether the tab shows the picture of the sidebar.
    pub(crate) fn shows_picture(&self) -> bool {
        !self.picture.isHidden()
    }
}

/// Has the first two tabs of `controller` trade windows and back, then moves the first into a spare window and back,
/// as a switch in full screen does; whether each step took the tab where it was sent and each ended in its own window.
pub(crate) fn trade_and_return(controller: &WindowController) -> Option<bool> {
    let tabs = controller.tabs().all();
    let (a, b) = (tabs.first()?, tabs.get(1)?);
    let (window_a, window_b) = (a.window(), b.window());
    shell::trade(a, b);
    let traded = std::ptr::eq(&*a.window(), &*window_b) && std::ptr::eq(&*b.window(), &*window_a);
    shell::trade(a, b);
    let spare = shell::window(controller, &controller.tabbing_identifier(), window_a.frame());
    a.move_to(&spare);
    let moved = std::ptr::eq(&*a.window(), &*spare);
    a.move_to(&window_a);
    shell::discard(&spare);
    let back = std::ptr::eq(&*a.window(), &*window_a) && std::ptr::eq(&*b.window(), &*window_b);
    Some(traded && moved && back)
}

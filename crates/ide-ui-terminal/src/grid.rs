//! How a terminal view's grid fits the view, and the grid's size in its middle while its window is resized (F218).

use std::cell::{Cell, OnceCell};

use ide_terminal::Size;
use ide_ui_terminal_render::constant;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::{NSColor, NSTextField};

use crate::TerminalView;
use crate::model;
use ide_ui_common::{
    util::live,
    util::{main_after, ns},
};

/// The label that shows the grid's size, and which showing of it is the last.
#[derive(Default)]
pub(crate) struct Grid {
    label: OnceCell<Retained<NSTextField>>,
    shown: Cell<u64>,
}

impl Grid {
    /// The grid that fits `view`; after the program ended, one line less, for the line that says so.
    pub(crate) fn fit(view: &TerminalView) -> Option<Size> {
        let bounds = view.bounds().size;
        if bounds.width < 1.0 || bounds.height < 1.0 {
            return None;
        }
        let m = view.metrics();
        let (columns, lines) = m.fit(bounds.width, bounds.height);
        let lines = view.ivars().state.grid_lines(lines);
        Some(Size {
            columns,
            lines,
            cell_width: m.pixels(m.cell_width),
            cell_height: m.pixels(m.cell_height),
        })
    }

    /// Fits the grid to the view and tells the program of a new size; while a size is dragged, at most every 100 ms,
    /// as each fit reflows the scrollback, and the frames between draw the grid as it is.
    pub(crate) fn layout(&self, view: &TerminalView) {
        let Some(size) = Self::fit(view) else { return };
        let state = &view.ivars().state;
        if state.size.get() == Some(size) {
            state.size_waits.set(false);
            return;
        }
        // A window out of sight changes size as it leaves or joins a tab group, as on every switch of workspaces; its
        // program hears only of the size it shows at.
        if state.size.get().is_some()
            && view
                .window()
                .is_some_and(|window| !ide_ui_common::util::window_in_front(&window))
        {
            state.size_waits.set(true);
            return;
        }
        state.size_waits.set(false);
        match state.resize(std::time::Instant::now(), live::dragging(view)) {
            model::Frame::Now => {}
            model::Frame::After(wait) => {
                let id = view.id();
                main_after(wait, move || {
                    if let Some(view) = crate::find(id) {
                        view.ivars().state.resizes.pending.set(false);
                        view.ivars().grid.layout(&view);
                    }
                });
                return;
            }
            model::Frame::Pending | model::Frame::Stale => return,
        }
        let had = state.size.replace(Some(size));
        if !view
            .with_session(|session| session.request_resize(size))
            .unwrap_or(false)
        {
            view.with_session(|session| session.resize(size));
            view.ivars().screen.refresh(view, true);
        }
        if had.is_some() && live::dragging(view) {
            self.show_size(view, size);
        }
    }

    /// Shows the grid's columns and rows in the middle of the view for a moment, as the window is resized (F218).
    fn show_size(&self, view: &TerminalView, size: Size) {
        let label = match self.label.get() {
            Some(label) => label.clone(),
            None => {
                let label = size_label(view);
                view.addSubview(&label);
                let _ = self.label.set(label.clone());
                label
            }
        };
        label.setStringValue(&ns(&format!(" {} × {} ", size.columns, size.lines)));
        label.sizeToFit();
        let bounds = view.bounds();
        let fitted = label.frame().size;
        label.setFrameOrigin(objc2_foundation::NSPoint::new(
            ((bounds.size.width - fitted.width) / 2.0).round(),
            ((bounds.size.height - fitted.height) / 2.0).round(),
        ));
        label.setHidden(false);
        let shown = self.shown.get() + 1;
        self.shown.set(shown);
        let id = view.id();
        main_after(std::time::Duration::from_millis(900), move || {
            let Some(view) = crate::find(id) else { return };
            let grid = &view.ivars().grid;
            if grid.shown.get() == shown
                && let Some(label) = grid.label.get()
            {
                label.setHidden(true);
            }
        });
    }
}

fn size_label(view: &TerminalView) -> Retained<NSTextField> {
    let label = ide_ui_common::util::label(view.mtm(), "");
    label.setFont(Some(&objc2_app_kit::NSFont::monospacedDigitSystemFontOfSize_weight(
        ide_ui_common::style::PAGE_HEADING,
        constant!(objc2_app_kit::NSFontWeightMedium),
    )));
    label.setDrawsBackground(true);
    label.setBackgroundColor(Some(&NSColor::windowBackgroundColor().colorWithAlphaComponent(0.85)));
    label.setBezeled(false);
    label.setAlignment(objc2_app_kit::NSTextAlignment::Center);
    ide_ui_common::util::hide_from_voiceover(&label);
    label
}

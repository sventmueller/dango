//! How a terminal view's grid fits the view, and the grid's size in its middle while its window is resized (F218).

mod model;

use std::cell::OnceCell;
use std::time::Instant;

use ide_terminal::Size;
use ide_ui_terminal_render::constant;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::{NSColor, NSTextField};

use self::model::{Fit, GridSize};
use crate::TerminalView;
use crate::pace::Latest;
use ide_ui_common::{
    util::live,
    util::{main_after, ns},
};

/// The grid's size and the label that shows it.
#[derive(Default)]
pub(crate) struct Grid {
    size: GridSize,
    label: OnceCell<Retained<NSTextField>>,
    /// Counts the times the label showed, so that only the last one hides it.
    shown: Latest,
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
        let lines = model::lines(lines, view.ivars().process.exited());
        Some(Size {
            columns,
            lines,
            cell_width: m.pixels(m.cell_width),
            cell_height: m.pixels(m.cell_height),
        })
    }

    /// The size the program was told last.
    pub(crate) fn size(&self) -> Option<Size> {
        self.size.get()
    }

    /// Takes the size that fits `view` for a program that starts in it.
    pub(crate) fn start(&self, view: &TerminalView) {
        if let Some(size) = Self::fit(view) {
            self.size.start(size);
        }
    }

    /// Fits the grid to the view and tells the program of a new size; while a size is dragged, only every so often,
    /// as each fit reflows the scrollback, and the frames between draw the grid as it is.
    pub(crate) fn layout(&self, view: &TerminalView) {
        let Some(size) = Self::fit(view) else { return };
        let out_of_sight = || {
            view.window()
                .is_some_and(|window| !ide_ui_common::util::window_in_front(&window))
        };
        let first = match self
            .size
            .fit(size, Instant::now(), out_of_sight, || live::dragging(view))
        {
            Fit::Keep => return,
            Fit::Later(wait) => {
                let id = view.id();
                main_after(wait, move || {
                    if let Some(view) = crate::find(id) {
                        let grid = &view.ivars().grid;
                        grid.size.waited();
                        grid.layout(&view);
                    }
                });
                return;
            }
            Fit::Take { first } => first,
        };
        if !view
            .with_session(|session| session.request_resize(size))
            .unwrap_or(false)
        {
            view.with_session(|session| session.resize(size));
            view.ivars().screen.refresh(view, true);
        }
        if !first && live::dragging(view) {
            self.show_size(view, size);
        }
    }

    /// Fits the grid to a size it could not take while the window was out of sight.
    pub(crate) fn take_waiting(&self, view: &TerminalView) {
        if self.size.waits() {
            self.layout(view);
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
        let shown = self.shown.next();
        let id = view.id();
        main_after(std::time::Duration::from_millis(900), move || {
            let Some(view) = crate::find(id) else { return };
            let grid = &view.ivars().grid;
            if grid.shown.is(shown)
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

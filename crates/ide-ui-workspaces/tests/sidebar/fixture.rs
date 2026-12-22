//! A sidebar in a window of its own that writes down what it tells the app, and the workspaces it shows.
#![expect(
    clippy::expect_used,
    clippy::panic,
    reason = "test support: a failure is the test's report"
)]

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use ide_ui_workspaces::{Entry, Kind, Panel, RowAction, Sidebar, Status, Workspace};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{DowncastTarget, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{
    NSBackingStoreType, NSButton, NSColor, NSScrollView, NSTableView, NSTextField, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize};

/// What the sidebar told the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Heard {
    Picked(u64),
    Acted(u64, RowAction),
    Toggled(u64, Panel),
    Renamed(u64, String),
    Moved(u64, usize),
    Settings,
}

pub(crate) struct Fixture {
    pub(crate) sidebar: Retained<Sidebar>,
    pub(crate) window: Retained<NSWindow>,
    pub(crate) container: Retained<NSView>,
    pub(crate) table: Retained<NSTableView>,
    pub(crate) heard: Rc<RefCell<Vec<Heard>>>,
}

impl Fixture {
    /// A sidebar that only reports picks, in a window that never shows.
    pub(crate) fn new(mtm: MainThreadMarker) -> Fixture {
        let heard = Rc::new(RefCell::new(Vec::new()));
        let picks = heard.clone();
        let (sidebar, container) = Sidebar::new(mtm, move |id| picks.borrow_mut().push(Heard::Picked(id)));
        // SAFETY: NSWindow's designated initializer on a newly allocated window.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(320.0, 480.0)),
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: Switching it off keeps AppKit from releasing the window behind Rust's back.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setContentView(Some(&container));
        let scroll = find::<NSScrollView>(&container).expect("the list scrolls");
        let table = scroll
            .documentView()
            .and_then(|view| view.downcast::<NSTableView>().ok())
            .expect("the list is a table");
        let fixture = Fixture {
            sidebar,
            window,
            container,
            table,
            heard,
        };
        fixture.lay_out();
        fixture
    }

    /// Has the sidebar report every other choice of the user too.
    pub(crate) fn listen(&self) {
        let heard = self.heard.clone();
        self.sidebar
            .on_action(move |id, action| heard.borrow_mut().push(Heard::Acted(id, action)));
        let heard = self.heard.clone();
        self.sidebar
            .on_rename(move |id, name| heard.borrow_mut().push(Heard::Renamed(id, name)));
        let heard = self.heard.clone();
        self.sidebar
            .on_move(move |id, to| heard.borrow_mut().push(Heard::Moved(id, to)));
        let heard = self.heard.clone();
        self.sidebar
            .on_panel_toggle(move |id, panel| heard.borrow_mut().push(Heard::Toggled(id, panel)));
        let heard = self.heard.clone();
        self.sidebar
            .on_settings(move || heard.borrow_mut().push(Heard::Settings));
    }

    /// Shows `rows` with `selected` picked and lays the window out.
    pub(crate) fn show(&self, rows: &[Workspace], selected: Option<u64>) {
        self.sidebar.show(Rc::from(rows), selected);
        self.lay_out();
    }

    pub(crate) fn lay_out(&self) {
        if let Some(view) = self.window.contentView() {
            view.layoutSubtreeIfNeeded();
        }
        self.table.sizeLastColumnToFit();
    }

    /// What the sidebar told the app since the last time.
    pub(crate) fn take(&self) -> Vec<Heard> {
        std::mem::take(&mut *self.heard.borrow_mut())
    }

    /// The cell of row `row`, made if the table has none yet.
    /// The data source and delegate that shows the sidebar's rows in its table.
    pub(crate) fn source(&self) -> Retained<AnyObject> {
        // SAFETY: Reading the table's data source on the main thread, where the table lives.
        unsafe { self.table.dataSource() }
            .expect("the sidebar gives its table a source")
            .into()
    }

    pub(crate) fn cell(&self, row: usize) -> Retained<NSView> {
        let row = isize::try_from(row).expect("a small row");
        self.table
            .viewAtColumn_row_makeIfNecessary(0, row, true)
            .unwrap_or_else(|| panic!("row {row} has a cell"))
    }

    /// The field that shows the name of row `row`.
    pub(crate) fn name_field(&self, row: usize) -> Retained<NSTextField> {
        find::<NSTextField>(&self.cell(row)).unwrap_or_else(|| panic!("row {row} shows a name"))
    }

    /// Whether `field` is being edited in its window.
    pub(crate) fn editing(&self, field: &NSTextField) -> bool {
        field.currentEditor().is_some()
    }

    /// Ends the editing of a name as a click elsewhere does.
    pub(crate) fn end_editing(&self) {
        self.window.makeFirstResponder(Some(&self.table));
    }
}

/// A workspace with no tabs, folder `folder` under the home folder.
pub(crate) fn workspace(id: u64, name: &str, folder: &str, branch: Option<&str>) -> Workspace {
    Workspace {
        id,
        name: name.to_string(),
        base: if folder.is_empty() { home() } else { home().join(folder) },
        branch: branch.map(str::to_string),
        tabs: Vec::new(),
        trusted: false,
        fixed: false,
        panels: Vec::new(),
        changes: 0,
        remote: None,
    }
}

/// The window's Terminal, in the home folder.
pub(crate) fn terminal(id: u64) -> Workspace {
    Workspace {
        fixed: true,
        trusted: true,
        ..workspace(id, "Terminal", "", None)
    }
}

/// An agent's tab in `status`.
pub(crate) fn agent(status: Status) -> Entry {
    Entry {
        id: 1,
        kind: Kind::Agent,
        icon: ide_ui_icons::SHELL,
        others: Vec::new(),
        title: None,
        folder: home(),
        place: None,
        branch: None,
        last_command: None,
        status,
        progress: None,
        notice: None,
        reports: false,
    }
}

pub(crate) fn home() -> PathBuf {
    ide_core::home()
}

/// The first view of kind `T` in `view`'s tree, `view` included.
pub(crate) fn find<T: DowncastTarget>(view: &NSView) -> Option<Retained<T>> {
    all::<T>(view).into_iter().next()
}

/// Every view of kind `T` in `view`'s tree, `view` included, parents before their children.
pub(crate) fn all<T: DowncastTarget>(view: &NSView) -> Vec<Retained<T>> {
    let mut found = Vec::new();
    gather(view, &mut found);
    found
}

fn gather<T: DowncastTarget>(view: &NSView, found: &mut Vec<Retained<T>>) {
    if let Ok(hit) = view.retain().downcast::<T>() {
        found.push(hit);
    }
    for child in view.subviews().iter() {
        gather(&child, found);
    }
}

/// The button in `view`'s tree that sends `action`.
pub(crate) fn button(view: &NSView, action: Sel) -> Retained<NSButton> {
    all::<NSButton>(view)
        .into_iter()
        .find(|button| button.action() == Some(action))
        .unwrap_or_else(|| panic!("a button sends {action:?}"))
}

pub(crate) fn same_color(shown: Option<Retained<NSColor>>, expected: &NSColor) -> bool {
    let expected: &AnyObject = expected;
    shown.is_some_and(|shown| shown.isEqual(Some(expected)))
}

/// Clicks `button` as the mouse does.
pub(crate) fn click(button: &NSButton) {
    // SAFETY: A click without a sender, which sends the button's action to its target as the mouse would.
    unsafe { button.performClick(None) };
}

/// Whether `view` shows: it and its parents are not hidden.
pub(crate) fn shows(view: &NSView) -> bool {
    !view.isHiddenOrHasHiddenAncestor()
}

/// The texts in `view`'s tree that show.
pub(crate) fn texts(view: &NSView) -> Vec<String> {
    all::<NSTextField>(view)
        .into_iter()
        .filter(|field| shows(field))
        .map(|field| field.stringValue().to_string())
        .collect()
}

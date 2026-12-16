//! The sheet that picks a server's folder: what it shows of the folders the server sends, going into a folder and up
//! again, and what choosing or cancelling tells the app.
#![expect(clippy::expect_used, reason = "test support: a failure is the test's report")]

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use ide_ui_workspaces::browse::{Browse, FolderBrowser, Folders, browse};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSApplication, NSBackingStoreType, NSTableView, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSIndexSet, NSPoint, NSRect, NSSize};

use crate::fixture::{button, click, find, texts};

/// What the sheet asked of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Asked {
    Load(Option<PathBuf>),
    Chosen(PathBuf, bool),
    Closed,
}

/// A server that answers with the folders it knows, `None` for the others, and writes down what it was asked.
#[derive(Default)]
struct Server {
    folders: HashMap<PathBuf, Folders>,
    asked: RefCell<Vec<Asked>>,
}

impl Browse for Server {
    fn load(&self, folder: Option<PathBuf>, then: Box<dyn FnOnce(Option<Folders>)>) {
        self.asked.borrow_mut().push(Asked::Load(folder.clone()));
        then(folder.and_then(|folder| self.folders.get(&folder).cloned()));
    }

    fn chosen(&self, folder: PathBuf, new: bool) {
        self.asked.borrow_mut().push(Asked::Chosen(folder, new));
    }

    fn closed(&self) {
        self.asked.borrow_mut().push(Asked::Closed);
    }
}

impl Server {
    fn take(&self) -> Vec<Asked> {
        std::mem::take(&mut *self.asked.borrow_mut())
    }
}

fn folders(folder: &str, parent: Option<&str>, inside: &[&str]) -> Folders {
    Folders {
        folder: folder.into(),
        shown: format!("~{folder}"),
        parent: parent.map(PathBuf::from),
        folders: inside.iter().map(|name| (*name).to_string()).collect(),
    }
}

/// The sheet on a window of its own, with the parts the user works with.
struct Sheet {
    browser: Retained<FolderBrowser>,
    content: Retained<NSView>,
    table: Retained<NSTableView>,
}

impl Sheet {
    fn open(mtm: MainThreadMarker, server: &Rc<Server>, first: Folders) -> Sheet {
        let window = window(mtm);
        let host: Rc<dyn Browse> = server.clone();
        let browser = browse(&window, "Ordner wählen", first, host);
        let (content, table) = parts(mtm, &window, &browser);
        content.layoutSubtreeIfNeeded();
        Sheet {
            browser,
            content,
            table,
        }
    }

    fn send(&self, action: Sel) {
        let none: Option<&AnyObject> = None;
        // SAFETY: An action of the browser's own, which takes a sender and answers nothing, sent without one.
        let _: *mut AnyObject = unsafe { msg_send![&*self.browser, performSelector: action, withObject: none] };
    }

    fn select(&self, row: usize) {
        self.table
            .selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(row), false);
    }

    /// The names its rows show.
    fn rows(&self) -> Vec<String> {
        (0..self.table.numberOfRows())
            .filter_map(|row| self.table.viewAtColumn_row_makeIfNecessary(0, row, true))
            .map(|cell| cell.accessibilityLabel().map(|l| l.to_string()).unwrap_or_default())
            .collect()
    }
}

pub(crate) fn run(mtm: MainThreadMarker) {
    let mut server = Server::default();
    let srv = folders("/srv", Some("/"), &["app", "data"]);
    server.folders.insert("/".into(), folders("/", None, &["srv"]));
    server
        .folders
        .insert("/srv/app".into(), folders("/srv/app", Some("/srv"), &[]));
    let server = Rc::new(server);

    let sheet = Sheet::open(mtm, &server, srv.clone());
    assert_eq!(sheet.browser.folders(), srv, "the sheet shows the folder it opens at");
    assert_eq!(sheet.rows(), ["app", "data"], "a row for each folder inside");
    assert!(
        texts(&sheet.content).contains(&"~/srv".to_string()),
        "it says where it is"
    );
    let up = button(&sheet.content, sel!(ideBrowseUp:));
    assert!(up.isEnabled(), "a folder with one above can go up");
    assert!(server.take().is_empty(), "the first folder needs no loading");

    sheet.send(sel!(ideBrowseInto:));
    assert!(
        server.take().is_empty(),
        "without a selection there is nowhere to go into"
    );
    sheet.select(0);
    sheet.send(sel!(ideBrowseInto:));
    assert_eq!(server.take(), [Asked::Load(Some("/srv/app".into()))]);
    assert_eq!(
        sheet.browser.folders().folder,
        PathBuf::from("/srv/app"),
        "it goes into the folder"
    );
    assert!(sheet.rows().is_empty(), "an empty folder has no rows");

    click(&up);
    assert_eq!(server.take(), [Asked::Load(Some("/srv".into()))]);
    assert_eq!(
        sheet.browser.folders().folder,
        PathBuf::from("/srv/app"),
        "a folder the server cannot read leaves the sheet where it was"
    );

    let top = Sheet::open(mtm, &server, folders("/", None, &["srv"]));
    assert!(
        !button(&top.content, sel!(ideBrowseUp:)).isEnabled(),
        "the top folder has none above"
    );
    top.send(sel!(ideBrowseUp:));
    assert!(server.take().is_empty(), "and going up from it asks nothing");
    click(&button(&top.content, sel!(ideBrowseCancel:)));
    assert_eq!(server.take(), [Asked::Closed], "cancelling only closes");

    choosing(mtm, &server, &srv);
}

/// What "Anlegen" takes: the selected folder, else the one shown.
fn choosing(mtm: MainThreadMarker, server: &Rc<Server>, srv: &Folders) {
    let sheet = Sheet::open(mtm, server, srv.clone());
    sheet.select(1);
    click(&button(&sheet.content, sel!(ideBrowseChoose:)));
    assert_eq!(
        server.take(),
        [Asked::Closed, Asked::Chosen("/srv/data".into(), false)],
        "the selected folder is chosen as it is"
    );

    let sheet = Sheet::open(mtm, server, srv.clone());
    sheet.send(sel!(ideBrowseChoose:));
    assert_eq!(
        server.take(),
        [Asked::Closed, Asked::Chosen("/srv".into(), false)],
        "without a selection the folder shown is chosen"
    );
}

/// The content and table of `browser`'s sheet: the one attached to `parent`, else the app's window whose table it fills,
/// for a parent that is not on screen.
fn parts(
    mtm: MainThreadMarker,
    parent: &NSWindow,
    browser: &FolderBrowser,
) -> (Retained<NSView>, Retained<NSTableView>) {
    let windows = NSApplication::sharedApplication(mtm).windows();
    parent
        .attachedSheet()
        .into_iter()
        .chain(windows.iter())
        .filter_map(|window| window.contentView())
        .find_map(|content| {
            let table = find::<NSTableView>(&content)?;
            // SAFETY: Reading the table's data source on the main thread, where the table lives.
            let source = unsafe { table.dataSource() }?;
            std::ptr::eq(Retained::as_ptr(&source).cast::<FolderBrowser>(), browser).then_some((content, table))
        })
        .expect("the browser shows its folders in a sheet")
}

fn window(mtm: MainThreadMarker) -> Retained<NSWindow> {
    // SAFETY: NSWindow's designated initializer on a newly allocated window.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(640.0, 480.0)),
            NSWindowStyleMask::Titled,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: Switching it off keeps AppKit from releasing the window behind Rust's back.
    unsafe { window.setReleasedWhenClosed(false) };
    window
}

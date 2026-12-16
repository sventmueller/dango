//! The sheet that picks the folder of a new workspace on a server of another machine (docs/phase-25.md, E385): the
//! folder it shows with the way up, the folders inside it, "Neuer Ordner …" for one made there, and "Anlegen" for the
//! selected folder, else the one shown. The folders come from the server; the sheet only shows them.

use std::cell::{OnceCell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_ui_common::alert::{Alert, Role, first};
use ide_ui_common::util::{guarded, label, ns, set_double_action, set_table_source, symbol};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSBezelStyle, NSButton, NSControlTextEditingDelegate, NSFont, NSImageView,
    NSLayoutAttribute, NSLineBreakMode, NSStackView, NSStackViewGravity, NSTableColumn, NSTableView,
    NSTableViewDataSource, NSTableViewDelegate, NSTextField, NSUserInterfaceLayoutOrientation, NSView, NSWindow,
    NSWindowStyleMask,
};
use objc2_foundation::{NSEdgeInsets, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};
use splat_i18n::t;

/// The sheet's size.
const SIZE: NSSize = NSSize::new(480.0, 380.0);
/// How wide the field of a new folder's name is.
const NAME_FIELD: NSSize = NSSize::new(260.0, 24.0);

/// The folders inside one folder of the server's machine.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Folders {
    pub folder: PathBuf,
    /// The folder as the user reads it.
    pub shown: String,
    /// The folder above, while there is one to go to.
    pub parent: Option<PathBuf>,
    pub folders: Vec<String>,
}

/// What the sheet asks of the app.
pub trait Browse {
    /// Reads the folders inside `folder`, the home folder there without one, and hands them on, or `None` on failure.
    fn load(&self, folder: Option<PathBuf>, then: Box<dyn FnOnce(Option<Folders>)>);
    /// The user chose `folder`, which `new` says is to be made.
    fn chosen(&self, folder: PathBuf, new: bool);
    /// The sheet closed, chosen or not.
    fn closed(&self);
}

pub struct Ivars {
    host: Rc<dyn Browse>,
    current: RefCell<Folders>,
    ui: OnceCell<Ui>,
}

struct Ui {
    parent: Retained<NSWindow>,
    panel: Retained<NSWindow>,
    table: Retained<NSTableView>,
    path: Retained<NSTextField>,
    up: Retained<NSButton>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `FolderBrowser` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEFolderBrowser"]
    #[ivars = Ivars]
    /// The sheet that picks a server folder, the data source and target of its parts.
    pub struct FolderBrowser;

    unsafe impl NSObjectProtocol for FolderBrowser {}

    unsafe impl NSControlTextEditingDelegate for FolderBrowser {}

    unsafe impl NSTableViewDataSource for FolderBrowser {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn row_count(&self, _table: &NSTableView) -> isize {
            guarded(0, || isize::try_from(self.ivars().current.borrow().folders.len()).unwrap_or(0))
        }
    }

    unsafe impl NSTableViewDelegate for FolderBrowser {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for(&self, _table: &NSTableView, _column: Option<&NSTableColumn>, row: isize) -> Option<Retained<NSView>> {
            guarded(None, || {
                let current = self.ivars().current.borrow();
                let name = current.folders.get(usize::try_from(row).ok()?)?;
                Some(cell(self.mtm(), name))
            })
        }
    }

    impl FolderBrowser {
        #[unsafe(method(ideBrowseInto:))]
        fn into_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(folder) = self.selected() {
                    self.go(Some(folder));
                }
            });
        }

        #[unsafe(method(ideBrowseUp:))]
        fn up_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let parent = self.ivars().current.borrow().parent.clone();
                if parent.is_some() {
                    self.go(parent);
                }
            });
        }

        #[unsafe(method(ideBrowseNew:))]
        fn new_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.ask_new());
        }

        #[unsafe(method(ideBrowseCancel:))]
        fn cancel_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.close());
        }

        #[unsafe(method(ideBrowseChoose:))]
        fn choose_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let folder = self.selected().unwrap_or_else(|| self.ivars().current.borrow().folder.clone());
                self.finish(folder, false);
            });
        }
    }
);

/// Shows the sheet on `parent`, at `first`, titled `title`; the caller keeps what it returns until `closed`.
pub fn browse(parent: &NSWindow, title: &str, first: Folders, host: Rc<dyn Browse>) -> Retained<FolderBrowser> {
    let mtm = parent.mtm();
    let ivars = Ivars {
        host,
        current: RefCell::new(Folders::default()),
        ui: OnceCell::new(),
    };
    // SAFETY: NSObject's initializer, called once on the newly allocated object.
    let browser: Retained<FolderBrowser> =
        unsafe { msg_send![super(FolderBrowser::alloc(mtm).set_ivars(ivars)), init] };
    let ui = browser.build(mtm, parent, title);
    parent.beginSheet_completionHandler(&ui.panel, None);
    let _ = browser.ivars().ui.set(ui);
    browser.show(first);
    browser
}

impl FolderBrowser {
    fn build(&self, mtm: MainThreadMarker, parent: &NSWindow, title: &str) -> Ui {
        let heading = label(mtm, title);
        heading.setFont(Some(&NSFont::boldSystemFontOfSize(ide_ui_common::style::HEADING)));
        let up = self.button(mtm, "", sel!(ideBrowseUp:));
        up.setImage(symbol("chevron.up", t("Übergeordneter Ordner")).as_deref());
        up.setToolTip(Some(&ns(t("Übergeordneter Ordner"))));
        let path = label(mtm, "");
        path.setLineBreakMode(NSLineBreakMode::ByTruncatingHead);
        let place = row(mtm, &[&up, &path], &[]);
        let table = NSTableView::initWithFrame(NSTableView::alloc(mtm), ide_ui_common::panel::LIST_FRAME);
        let scroll = ide_ui_common::panel::source_list_table(mtm, &table, "folders", t("Ordner"));
        scroll.setBorderType(objc2_app_kit::NSBorderType::BezelBorder);
        set_table_source(&table, self);
        set_double_action(&table, self, sel!(ideBrowseInto:));
        let new = self.button(mtm, t("Neuer Ordner …"), sel!(ideBrowseNew:));
        let cancel = self.button(mtm, t("Abbrechen"), sel!(ideBrowseCancel:));
        cancel.setKeyEquivalent(&ns("\u{1b}"));
        let choose = self.button(mtm, t("Anlegen"), sel!(ideBrowseChoose:));
        choose.setKeyEquivalent(&ns("\r"));
        let buttons = row(mtm, &[&new], &[&cancel, &choose]);
        let stack = NSStackView::new(mtm);
        stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        stack.setAlignment(NSLayoutAttribute::Leading);
        stack.setSpacing(ide_ui_common::style::space::M);
        stack.setEdgeInsets(NSEdgeInsets {
            top: 20.0,
            left: 20.0,
            bottom: 20.0,
            right: 20.0,
        });
        for view in [&*heading as &NSView, &place, &scroll, &buttons] {
            stack.addArrangedSubview(view);
        }
        for view in [&*place as &NSView, &scroll, &buttons] {
            view.widthAnchor()
                .constraintEqualToConstant(SIZE.width - 40.0)
                .setActive(true);
        }
        scroll.heightAnchor().constraintEqualToConstant(220.0).setActive(true);
        let panel = panel(mtm);
        panel.setContentView(Some(&stack));
        Ui {
            parent: objc2::Message::retain(parent),
            panel,
            table,
            path,
            up,
        }
    }

    fn button(&self, mtm: MainThreadMarker, title: &str, action: objc2::runtime::Sel) -> Retained<NSButton> {
        let me: &AnyObject = self.as_ref();
        // SAFETY: The browser answers the action and lives as long as its sheet.
        let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(title), Some(me), Some(action), mtm) };
        button.setBezelStyle(NSBezelStyle::Push);
        button
    }

    #[expect(
        clippy::expect_used,
        reason = "the browser builds its views when it is made, before anything calls this"
    )]
    fn ui(&self) -> &Ui {
        self.ivars().ui.get().expect("the browser builds its views in `browse`")
    }

    /// Shows the folders of `folders`.
    fn show(&self, folders: Folders) {
        let ui = self.ui();
        ui.path.setStringValue(&ns(&folders.shown));
        ui.up.setEnabled(folders.parent.is_some());
        *self.ivars().current.borrow_mut() = folders;
        ui.table.reloadData();
    }

    /// Reads `folder` from the server and shows it.
    fn go(&self, folder: Option<PathBuf>) {
        let me = objc2::rc::Weak::from(self);
        self.ivars().host.load(
            folder,
            Box::new(move |folders| {
                if let (Some(me), Some(folders)) = (me.load(), folders) {
                    me.show(folders);
                }
            }),
        );
    }

    /// The folder of the selected row.
    fn selected(&self) -> Option<PathBuf> {
        let row = usize::try_from(self.ui().table.selectedRow()).ok()?;
        let current = self.ivars().current.borrow();
        current.folders.get(row).map(|name| current.folder.join(name))
    }

    /// Asks for the name of a new folder inside the one shown and takes it.
    fn ask_new(&self) {
        let mtm = self.mtm();
        let field = NSTextField::textFieldWithString(&ns(""), mtm);
        field.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NAME_FIELD));
        let response = Alert::new(mtm, t("Neuer Ordner"))
            .informative(t("Der Ordner entsteht im angezeigten Ordner auf dem Server."))
            .button(t("Anlegen"), Role::Plain)
            .button(t("Abbrechen"), Role::CancelOnEscape)
            .accessory(&field)
            .focus(&field)
            .run_modal();
        let folder = new_folder(&self.ivars().current.borrow().folder, &field.stringValue().to_string());
        if let Some(folder) = folder.filter(|_| first(response)) {
            self.finish(folder, true);
        }
    }

    fn finish(&self, folder: PathBuf, new: bool) {
        self.close();
        self.ivars().host.chosen(folder, new);
    }

    fn close(&self) {
        let ui = self.ui();
        ui.parent.endSheet(&ui.panel);
        ui.panel.orderOut(None);
        self.ivars().host.closed();
    }

    /// The folders it shows, for the self-test.
    pub fn folders(&self) -> Folders {
        self.ivars().current.borrow().clone()
    }
}

/// The new folder `name` inside `inside`, none for a name that is empty or not a single folder's.
fn new_folder(inside: &Path, name: &str) -> Option<PathBuf> {
    let name = name.trim();
    (!name.is_empty() && !name.contains('/')).then(|| inside.join(name))
}

/// A row of `leading` views at the start and `trailing` ones at the end.
fn row(mtm: MainThreadMarker, leading: &[&NSView], trailing: &[&NSView]) -> Retained<NSStackView> {
    let row = NSStackView::new(mtm);
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    row.setSpacing(ide_ui_common::style::space::S);
    for view in leading {
        row.addView_inGravity(view, NSStackViewGravity::Leading);
    }
    for view in trailing {
        row.addView_inGravity(view, NSStackViewGravity::Trailing);
    }
    row
}

/// A folder's row: its symbol and name.
fn cell(mtm: MainThreadMarker, name: &str) -> Retained<NSView> {
    let icon = NSImageView::new(mtm);
    icon.setImage(symbol("folder", "").as_deref());
    let text = label(mtm, name);
    text.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
    let cell = row(mtm, &[&icon, &text], &[]);
    cell.setAccessibilityLabel(Some(&NSString::from_str(name)));
    Retained::into_super(cell)
}

fn panel(mtm: MainThreadMarker) -> Retained<NSWindow> {
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), SIZE);
    // SAFETY: NSWindow's designated initializer on a newly allocated window.
    let panel = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            frame,
            NSWindowStyleMask::Titled,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: Switching it off keeps AppKit from releasing the window behind Rust's back.
    unsafe { panel.setReleasedWhenClosed(false) };
    panel
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_folder_takes_its_trimmed_name_inside_the_folder_shown() {
        let inside = Path::new("/srv/repos");
        assert_eq!(new_folder(inside, "  app \n"), Some(PathBuf::from("/srv/repos/app")));
        assert_eq!(new_folder(inside, "   "), None, "a blank name makes nothing");
        assert_eq!(new_folder(inside, "a/b"), None, "a path is no folder's name");
    }
}

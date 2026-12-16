//! The local history of an editor's file (E347): versions are handed to the history after each save and before a
//! change from outside replaces clean text, and "Lokaler Verlauf …" shows a sheet with the versions, the differences
//! of the chosen one to the editor's text and "Wiederherstellen", which makes it the text in one undo step. Listing
//! and reading run on the read lane, writing on the history's own; the main thread never waits for the disk.

use std::cell::{OnceCell, RefCell};
use std::io;
use std::path::PathBuf;

use dispatch2::MainThreadBound;
use ide_core::explain::Explain;
use ide_core::lane::READS;
use ide_document::history::{Entry, History, Kept, Reason, Version};
use ide_document::merge;
use ide_ui_common::alert::warn;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBackingStoreType, NSButton, NSMenuItem, NSPopUpButton, NSStackView, NSStackViewGravity, NSTextView,
    NSUserInterfaceLayoutOrientation, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{
    NSArray, NSDate, NSDateFormatter, NSDateFormatterStyle, NSEdgeInsets, NSObjectProtocol, NSPoint, NSRect, NSSize,
};
use splat_i18n::{t, tf};

use super::{EditorTextView, display_name, update_dirty};
use crate::util::{guarded, label, main_soon, ns};

/// Unchanged lines shown around each change.
const CONTEXT: usize = 3;

/// The history of the session, made once so that every save shares its order of writes.
#[derive(Default)]
pub(crate) struct Shared {
    history: OnceCell<History>,
}

impl Shared {
    /// The history, which `make` gives the first time.
    pub(crate) fn get(&self, make: impl FnOnce() -> History) -> History {
        self.history.get_or_init(make).clone()
    }
}

/// Hands `version` to the history, which keeps it unless its file has none.
pub(crate) fn record(version: Version) {
    if let Some(history) = crate::host::local_history() {
        history.record(version);
    }
}

pub(crate) struct SheetIvars {
    editor: Weak<EditorTextView>,
    path: PathBuf,
    entries: Vec<Entry>,
    /// The text of the version the differences are shown of, with its place in `entries`.
    shown: RefCell<Option<(usize, String)>>,
    popup: OnceCell<Retained<NSPopUpButton>>,
    diff: OnceCell<Retained<NSTextView>>,
    restore: OnceCell<Retained<NSButton>>,
    panel: OnceCell<Retained<NSWindow>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `HistorySheet` does not implement Drop.
    /// The sheet of an editor's local history, which answers its controls.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEEditorLocalHistorySheet"]
    #[ivars = SheetIvars]
    pub(crate) struct HistorySheet;

    unsafe impl NSObjectProtocol for HistorySheet {}

    impl HistorySheet {
        #[unsafe(method(ideHistoryPick:))]
        fn pick(&self, _sender: Option<&AnyObject>) {
            guarded((), || pick(self));
        }

        #[unsafe(method(ideHistoryRestore:))]
        fn restore(&self, _sender: Option<&AnyObject>) {
            guarded((), || restore(self));
        }

        #[unsafe(method(ideHistoryCancel:))]
        fn cancel(&self, _sender: Option<&AnyObject>) {
            guarded((), || close(self));
        }
    }
);

/// Whether the menu item `item` applies to `view`; `None` for other items.
pub(crate) fn validate(view: &EditorTextView, item: &NSMenuItem) -> Option<bool> {
    (item.action()? == sel!(ideLocalHistory:)).then(|| offered(view))
}

fn offered(view: &EditorTextView) -> bool {
    let document = view.document();
    document.path().is_some() && !document.is_copy() && crate::host::local_history().is_some()
}

/// "Lokaler Verlauf …" for the context menu of `view`.
pub(crate) fn context_items(view: &EditorTextView) -> Vec<Retained<NSMenuItem>> {
    if !offered(view) {
        return Vec::new();
    }
    // SAFETY: A new item with a title, an action the editor answers and no key equivalent.
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(view.mtm()),
            &ns(t("Lokaler Verlauf …")),
            Some(sel!(ideLocalHistory:)),
            &ns(""),
        )
    };
    vec![item]
}

/// Lists the versions of the file of `view` on the read lane and shows them in a sheet on its window.
pub(crate) fn show(view: &EditorTextView) {
    let (Some(path), Some(history)) = (view.document().path().map(PathBuf::from), crate::host::local_history()) else {
        return;
    };
    if view.document().is_copy() {
        return;
    }
    let target = MainThreadBound::new(Weak::from(view), view.mtm());
    let listed = path.clone();
    let queued = READS.ask(
        move || history.versions(&listed),
        move |entries| {
            main_soon(move || {
                if let Some(view) = MainThreadMarker::new().and_then(|mtm| target.get(mtm).load()) {
                    listed_now(&view, path, entries);
                }
            });
        },
    );
    if queued.is_err() {
        busy(view.mtm());
    }
}

fn busy(mtm: MainThreadMarker) {
    warn(
        mtm,
        t("Der lokale Verlauf lässt sich gerade nicht lesen."),
        t("Zu viele Dateizugriffe warten gerade. Versuche es gleich noch einmal."),
    );
}

fn listed_now(view: &EditorTextView, path: PathBuf, entries: Option<io::Result<Vec<Entry>>>) {
    let name = display_name(&path);
    let entries = match entries {
        Some(Ok(entries)) => entries,
        Some(Err(error)) => {
            let message = tf("Der lokale Verlauf von „{}“ lässt sich nicht lesen.", &[&name]);
            warn(view.mtm(), &message, &error.explain());
            return;
        }
        None => return,
    };
    if entries.is_empty() {
        warn(
            view.mtm(),
            &tf("„{}“ hat noch keine Fassungen.", &[&name]),
            t("Eine Fassung entsteht bei jedem Sichern und bevor ein anderes Programm die Datei ändert."),
        );
        return;
    }
    let Some(window) = view.window() else { return };
    let old = view.ivars().around.history.borrow_mut().take();
    if let Some(old) = old {
        end(&old);
    }
    let sheet = build(view, path, entries);
    if let Some(panel) = sheet.ivars().panel.get() {
        window.beginSheet_completionHandler(panel, None);
    }
    *view.ivars().around.history.borrow_mut() = Some(sheet.clone());
    load(&sheet, 0);
}

/// The title of `entry` in the list: when it was kept and why.
fn entry_title(formatter: &NSDateFormatter, entry: &Entry) -> String {
    let seconds = entry
        .kept
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64());
    let date = formatter.stringFromDate(&NSDate::dateWithTimeIntervalSince1970(seconds));
    let why = match entry.reason {
        Reason::Saved => t("gesichert"),
        Reason::Replaced => t("vor einer Änderung von außen"),
    };
    format!("{date} – {why}")
}

/// The sheet with the versions `entries` of `path` for the editor `view`, not yet shown.
fn build(view: &EditorTextView, path: PathBuf, entries: Vec<Entry>) -> Retained<HistorySheet> {
    let mtm = view.mtm();
    let heading = label(mtm, &tf("Fassungen von „{}“:", &[&display_name(&path)]));
    let sheet = HistorySheet::alloc(mtm).set_ivars(SheetIvars {
        editor: Weak::from(view),
        path,
        entries,
        shown: RefCell::new(None),
        popup: OnceCell::new(),
        diff: OnceCell::new(),
        restore: OnceCell::new(),
        panel: OnceCell::new(),
    });
    // SAFETY: NSObject's initializer, called once on the newly allocated object.
    let sheet: Retained<HistorySheet> = unsafe { msg_send![super(sheet), init] };
    let popup = versions_popup(&sheet, mtm);
    let parts: [&NSView; 2] = [&heading, &popup];
    let top = row(mtm, &parts);
    let scroll = NSTextView::scrollableTextView(mtm);
    let diff = scroll
        .documentView()
        .and_then(|view| view.downcast::<NSTextView>().ok());
    if let Some(diff) = &diff {
        diff.setEditable(false);
        diff.setSelectable(true);
        diff.setTextContainerInset(NSSize::new(8.0, 8.0));
    }
    scroll
        .widthAnchor()
        .constraintGreaterThanOrEqualToConstant(620.0)
        .setActive(true);
    scroll
        .heightAnchor()
        .constraintGreaterThanOrEqualToConstant(360.0)
        .setActive(true);
    let (cancel, restore) = buttons(&sheet, mtm);
    let bottom = NSStackView::new(mtm);
    bottom.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    bottom.setSpacing(ide_ui_common::style::space::S);
    bottom.addView_inGravity(&cancel, NSStackViewGravity::Trailing);
    bottom.addView_inGravity(&restore, NSStackViewGravity::Trailing);
    let views: [&NSView; 3] = [&top, &scroll, &bottom];
    let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(&views), mtm);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    stack.setSpacing(ide_ui_common::style::space::M);
    stack.setEdgeInsets(NSEdgeInsets {
        top: 20.0,
        left: 20.0,
        bottom: 20.0,
        right: 20.0,
    });
    for part in [&*top, &*bottom] {
        part.widthAnchor()
            .constraintEqualToAnchor(&scroll.widthAnchor())
            .setActive(true);
    }
    let panel = panel(mtm);
    panel.setContentView(Some(&stack));
    let ivars = sheet.ivars();
    let _ = ivars.popup.set(popup);
    if let Some(diff) = diff {
        let _ = ivars.diff.set(diff);
    }
    let _ = ivars.restore.set(restore);
    let _ = ivars.panel.set(panel);
    sheet
}

/// The list of versions, newest first, each item tagged with its place in the sheet's entries.
fn versions_popup(sheet: &HistorySheet, mtm: MainThreadMarker) -> Retained<NSPopUpButton> {
    let popup = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
    let formatter = NSDateFormatter::new();
    formatter.setDateStyle(NSDateFormatterStyle::MediumStyle);
    formatter.setTimeStyle(NSDateFormatterStyle::MediumStyle);
    if let Some(menu) = popup.menu() {
        for (tag, entry) in (0..).zip(&sheet.ivars().entries) {
            // SAFETY: A new item with a title, no action of its own and no key equivalent.
            let item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    &ns(&entry_title(&formatter, entry)),
                    None,
                    &ns(""),
                )
            };
            item.setTag(tag);
            menu.addItem(&item);
        }
    }
    popup.selectItemAtIndex(0);
    // SAFETY: The sheet answers the action and outlives the popup, which the editors' state keeps while it shows.
    unsafe {
        popup.setTarget(Some(sheet));
        popup.setAction(Some(sel!(ideHistoryPick:)));
    }
    popup
}

/// "Abbrechen", which Escape presses, and "Wiederherstellen", the default button, off until a version is read.
fn buttons(sheet: &HistorySheet, mtm: MainThreadMarker) -> (Retained<NSButton>, Retained<NSButton>) {
    // SAFETY: The sheet answers both actions and outlives the buttons, which the editors' state keeps while it shows.
    let (cancel, restore) = unsafe {
        (
            NSButton::buttonWithTitle_target_action(
                &ns(t("Abbrechen")),
                Some(sheet),
                Some(sel!(ideHistoryCancel:)),
                mtm,
            ),
            NSButton::buttonWithTitle_target_action(
                &ns(t("Wiederherstellen")),
                Some(sheet),
                Some(sel!(ideHistoryRestore:)),
                mtm,
            ),
        )
    };
    cancel.setKeyEquivalent(&ns("\u{1b}"));
    restore.setKeyEquivalent(&ns("\r"));
    restore.setEnabled(false);
    (cancel, restore)
}

fn row(mtm: MainThreadMarker, views: &[&NSView]) -> Retained<NSStackView> {
    let row = NSStackView::stackViewWithViews(&NSArray::from_slice(views), mtm);
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    row.setSpacing(ide_ui_common::style::space::S);
    row
}

fn panel(mtm: MainThreadMarker) -> Retained<NSWindow> {
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(660.0, 460.0));
    // SAFETY: NSWindow's designated initializer on a newly allocated window.
    let panel = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            frame,
            NSWindowStyleMask::Titled | NSWindowStyleMask::Resizable,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: Switching it off keeps AppKit from releasing the window behind Rust's back.
    unsafe { panel.setReleasedWhenClosed(false) };
    panel
}

fn pick(sheet: &HistorySheet) {
    let index = sheet
        .ivars()
        .popup
        .get()
        .and_then(|popup| popup.selectedItem())
        .and_then(|item| usize::try_from(item.tag()).ok());
    if let Some(index) = index {
        load(sheet, index);
    }
}

/// A version read, with its differences to the editor's text.
type Read = (Kept, Vec<Vec<merge::ComparedLine>>);

/// Reads the version at `index` of the sheet and compares it with the editor's text on the read lane; its differences
/// show once they are found.
fn load(sheet: &HistorySheet, index: usize) {
    let ivars = sheet.ivars();
    let (Some(entry), Some(history)) = (ivars.entries.get(index), crate::host::local_history()) else {
        return;
    };
    let Some(current) = ivars.editor.load().map(|view| view.document().text().clone()) else {
        return close(sheet);
    };
    if let Some(restore) = ivars.restore.get() {
        restore.setEnabled(false);
    }
    let (path, id) = (ivars.path.clone(), entry.id.clone());
    let target = MainThreadBound::new(Weak::from(sheet), sheet.mtm());
    let queued = READS.ask(
        move || {
            let kept = history.read(&path, &id)?;
            let hunks = merge::compare(&kept.text, &current.to_string(), CONTEXT);
            Ok((kept, hunks))
        },
        move |kept| {
            main_soon(move || {
                if let Some(sheet) = MainThreadMarker::new().and_then(|mtm| target.get(mtm).load()) {
                    loaded(&sheet, index, kept);
                }
            });
        },
    );
    if queued.is_err() {
        busy(sheet.mtm());
    }
}

/// Shows the differences of `kept`, the version at `index`, to its editor's text, if `sheet` still shows that version.
fn loaded(sheet: &HistorySheet, index: usize, read: Option<io::Result<Read>>) {
    let ivars = sheet.ivars();
    let selected = ivars.popup.get().map(|popup| popup.indexOfSelectedItem());
    if selected != isize::try_from(index).ok() {
        return;
    }
    let Some(view) = ivars.editor.load() else {
        return close(sheet);
    };
    let (kept, hunks) = match read {
        Some(Ok(read)) => read,
        Some(Err(error)) => {
            warn(view.mtm(), t("Die Fassung lässt sich nicht lesen."), &error.explain());
            return;
        }
        None => return,
    };
    let (styled, placed) = super::compare::styled_between(&hunks, t("in dieser Fassung"), t("in diesem Editor"));
    if let Some(diff) = ivars.diff.get() {
        // SAFETY: The text view made by `scrollableTextView` owns its text system; asking for the storage keeps TextKit 2.
        if let Some(storage) = unsafe { diff.textStorage() } {
            storage.setAttributedString(&styled);
            super::compare::mark(diff, &storage, hunks, placed);
        }
    }
    *ivars.shown.borrow_mut() = Some((index, kept.text));
    if let Some(restore) = ivars.restore.get() {
        restore.setEnabled(true);
    }
}

/// Makes the shown version the editor's text, as one undo step, and closes the sheet.
fn restore(sheet: &HistorySheet) {
    let text = sheet.ivars().shown.borrow().as_ref().map(|(_, text)| text.clone());
    let view = sheet.ivars().editor.load();
    close(sheet);
    let (Some(text), Some(view)) = (text, view) else {
        return;
    };
    let replaced = view.document_mut().replace_all(&text);
    match replaced {
        Ok(changes) => {
            view.apply_model_changes(&changes);
            update_dirty(&view);
        }
        Err(error) => warn(view.mtm(), t("Wiederherstellen fehlgeschlagen"), &error.explain()),
    }
}

fn close(sheet: &HistorySheet) {
    if let Some(view) = sheet.ivars().editor.load() {
        let mut shown = view.ivars().around.history.borrow_mut();
        let taken = shown.take_if(|open| std::ptr::eq(&**open, sheet));
        drop(shown);
        end(sheet);
        drop(taken);
    } else {
        end(sheet);
    }
}

fn end(sheet: &HistorySheet) {
    let Some(panel) = sheet.ivars().panel.get() else { return };
    if let Some(parent) = panel.sheetParent() {
        parent.endSheet(panel);
    }
    panel.orderOut(None);
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;

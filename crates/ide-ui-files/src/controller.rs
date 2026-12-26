//! The controller of the files panel: hands the view's events to the model and carries out the effects it returns, on
//! the file system, the pasteboard, in the Finder and in the window.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use ide_core::explain::Explain;
use ide_project::Entry;
use ide_project::files_panel::{
    Changes, Command, Effect, Kind, Live, MenuEntry, Model, Naming, changes, is_inside, valid_name,
};
use ide_ui_common::alert::{Alert, Role, first, warn};
use ide_ui_common::constant;
use ide_ui_common::util::{FlagGuard, main_after, main_soon, ns};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSOutlineView, NSPasteboard, NSPasteboardTypeString, NSTableViewAnimationOptions, NSTextField, NSWorkspace,
};
use objc2_foundation::{NSArray, NSFileManager, NSMutableIndexSet, NSPoint, NSRect, NSSize, NSURL};
use splat_i18n::{t, tf};

use crate::host::Side;
use crate::view::{FileTreeSource, Pending, path_of};

/// How long a folder's entries may take to read before the folder shows a spinner.
const SPINNER_AFTER: Duration = Duration::from_millis(100);

/// How often the list looks whether its folder, which went away, is back.
const ROOT_RECHECK: Duration = Duration::from_secs(2);

impl FileTreeSource {
    pub(crate) fn row_clicked(&self, view: &NSOutlineView, row: isize) {
        let Some(item) = (row >= 0).then(|| view.itemAtRow(row)).flatten() else {
            return;
        };
        let Some(path) = path_of(&item) else { return };
        let kind = self.kind_of(&path).unwrap_or(Kind::File);
        match Model::click(&path, kind) {
            // SAFETY: The item came from this outline view, which knows it.
            Effect::Toggle => unsafe {
                if view.isItemExpanded(Some(&item)) {
                    view.collapseItem(Some(&item));
                } else {
                    view.expandItem(Some(&item));
                }
            },
            effect => self.run(effect),
        }
    }

    pub(crate) fn row_double_clicked(&self, view: &NSOutlineView, row: isize) {
        let Some(path) = (row >= 0)
            .then(|| view.itemAtRow(row))
            .flatten()
            .and_then(|item| path_of(&item))
        else {
            return;
        };
        let kind = self.kind_of(&path).unwrap_or(Kind::File);
        if let Some(effect) = Model::double_click(&path, kind) {
            self.run(effect);
        }
    }

    /// What the context menu offers for `path`, the row it opens on, with the `selected` rows.
    pub(crate) fn menu_opens(&self, path: Option<&Path>, selected: &[PathBuf]) -> Vec<MenuEntry> {
        let kind = path.and_then(|path| self.kind_of(path));
        self.ivars().model.borrow_mut().open_menu(path, kind, selected)
    }

    pub(crate) fn command(&self, command: Command) {
        let effect = {
            let model = self.ivars().model.borrow();
            let kind = model.clicked().and_then(|path| model.kind(path));
            model.command(command, kind)
        };
        if let Some(effect) = effect {
            self.run(effect);
        }
    }

    pub(crate) fn create_from_header(&self, new: Kind) {
        let selected = self
            .outline()
            .and_then(|view| view.itemAtRow(view.selectedRow()))
            .and_then(|item| path_of(&item));
        let kind = selected.as_deref().and_then(|path| self.kind_of(path));
        let effect = self
            .ivars()
            .model
            .borrow()
            .create_from_header(selected.as_deref(), kind, new);
        self.run(effect);
    }

    /// The folder `path` opens: its entries are read on the disk lane, with a spinner in the folder once that takes
    /// `SPINNER_AFTER`; `deep` opens the folders inside as well once they are known.
    pub(crate) fn folder_opens(&self, path: &Path, deep: bool) {
        let ivars = self.ivars();
        if ivars.shown.borrow().contains_key(path) {
            return;
        }
        let known = ivars
            .pending
            .borrow_mut()
            .insert(path.to_path_buf(), Pending { spinner: None, deep })
            .is_some();
        if known {
            return;
        }
        ivars.folder.expand(path);
        self.spin_later(path.to_path_buf());
    }

    /// Waits `SPINNER_AFTER`, then shows a spinner in `dir` if its entries are still being read.
    pub(crate) fn spin_later(&self, dir: PathBuf) {
        let id = self.ivars().id;
        main_after(SPINNER_AFTER, move || {
            crate::panel::with(id, |source| {
                if let Some(view) = source.outline() {
                    source.spin(&view, &dir);
                }
            });
        });
    }

    pub(crate) fn folder_closed(&self, path: &Path) {
        let ivars = self.ivars();
        ivars.shown.borrow_mut().retain(|dir, _| !dir.starts_with(path));
        ivars.pending.borrow_mut().retain(|dir, _| !dir.starts_with(path));
        ivars.folder.collapse(path);
        let first = {
            let mut closing = ivars.closing.borrow_mut();
            closing.push(path.to_path_buf());
            closing.len() == 1
        };
        // Reloading inside the collapse notification could change rows the outline view is still collapsing.
        if first {
            let id = ivars.id;
            main_soon(move || {
                crate::panel::with(id, |source| {
                    if let Some(view) = source.outline() {
                        source.settle(&view);
                    }
                });
            });
        }
    }

    /// Has the outline view read the folders that closed and are still closed anew, which leaves them without rows
    /// inside, then lets go of the rows it no longer holds.
    pub(crate) fn settle(&self, view: &NSOutlineView) {
        let closing = std::mem::take(&mut *self.ivars().closing.borrow_mut());
        for dir in &closing {
            let Some(item) = self.item_of(dir) else { continue };
            // SAFETY: The item is kept alive in `items`; the view answers -1 and false for one it does not know.
            let (row, open) = unsafe { (view.rowForItem(Some(&item)), view.isItemExpanded(Some(&item))) };
            if row >= 0 && !open {
                // SAFETY: The item is one the data source handed this view, which shows its row.
                unsafe { view.reloadItem_reloadChildren(Some(&item), true) };
            }
        }
        self.ivars().stale.borrow_mut().extend(closing);
        self.forget_rows();
    }

    /// Lets go of the items and rows of paths the outline view no longer holds, once rows left it; only inside the
    /// folders whose rows changed, as a big tree holds many thousand.
    pub(crate) fn forget_rows(&self) {
        let ivars = self.ivars();
        let stale = outermost(std::mem::take(&mut *ivars.stale.borrow_mut()));
        if stale.is_empty() {
            return;
        }
        let (shown, pending, closing) = (ivars.shown.borrow(), ivars.pending.borrow(), ivars.closing.borrow());
        for dir in &stale {
            let unsettled = pending.keys().chain(closing.iter()).map(PathBuf::as_path);
            let folders = shown.iter().map(|(folder, entries)| (folder.as_path(), &entries[..]));
            let live = Live::within(dir, folders, unsettled);
            ivars.items.keep(|path| live.contains(path));
            ivars.model.borrow_mut().keep_rows(&live);
        }
    }

    /// Shows a spinner in `dir` while its entries are still being read.
    pub(crate) fn spin(&self, view: &NSOutlineView, dir: &Path) {
        {
            let mut pending = self.ivars().pending.borrow_mut();
            let Some(waiting) = pending.get_mut(dir).filter(|p| p.spinner.is_none()) else {
                return;
            };
            waiting.spinner = Some(NSObject::new());
        }
        self.reload_folder(view, dir);
    }

    /// Shows what the tree read of `dir`: all its rows where it just opened, else only the rows that came, went or
    /// look different, which leaves the folders inside as they are.
    pub(crate) fn listed(&self, view: &NSOutlineView, dir: &Path, entries: Option<&Arc<[Entry]>>) {
        let ivars = self.ivars();
        let waiting = ivars.pending.borrow_mut().remove(dir);
        let old = ivars.shown.borrow().get(dir).cloned();
        let new = entries.cloned().unwrap_or_else(|| Arc::from([]));
        match (old, &waiting) {
            (Some(old), None) => {
                let changes = changes(&old, &new);
                ivars.shown.borrow_mut().insert(dir.to_path_buf(), new.clone());
                match changes {
                    Some(changes) => self.move_rows(view, dir, &new, &changes),
                    None => self.reload_folder(view, dir),
                }
            }
            (_, Some(waiting)) => {
                ivars.shown.borrow_mut().insert(dir.to_path_buf(), new.clone());
                self.reload_folder(view, dir);
                if waiting.deep {
                    self.open_inside(view, &new);
                }
            }
            // The folder itself came back after it was gone.
            (None, None) if dir == ivars.folder.root() => {
                ivars.shown.borrow_mut().insert(dir.to_path_buf(), new.clone());
                self.reload_folder(view, dir);
            }
            (None, None) => return,
        }
        if dir == ivars.folder.root() {
            crate::gone::show(self.mtm(), &ivars.page, dir, entries.is_none());
            if entries.is_none() {
                let id = ivars.id;
                main_after(ROOT_RECHECK, move || {
                    crate::panel::with(id, |source| source.ivars().folder.recheck_root());
                });
            }
        }
        if entries.is_none() {
            ivars.shown.borrow_mut().remove(dir);
            if let Some(kind) = ivars.folder.take_refusal(dir) {
                self.refused(view, dir, kind, waiting.is_some_and(|waiting| !waiting.deep));
            }
        }
    }

    /// Closes the folder `dir` again, which could not be read, and says why where the user opened it, as the Finder
    /// does: an empty folder would look like one without entries.
    fn refused(&self, view: &NSOutlineView, dir: &Path, kind: io::ErrorKind, tell: bool) {
        if let Some(item) = self.item_of(dir) {
            // SAFETY: The item is one the data source handed this view.
            unsafe { view.collapseItem(Some(&item)) };
        }
        if tell {
            let name = dir.file_name().map(|name| name.to_string_lossy()).unwrap_or_default();
            let message = tf("„{}“ lässt sich nicht öffnen.", &[&name]);
            warn(self.mtm(), &message, &io::Error::from(kind).explain());
        }
    }

    fn move_rows(&self, view: &NSOutlineView, dir: &Path, entries: &[Entry], changes: &Changes) {
        let parent = self.item_of(dir);
        if parent.is_none() && dir != self.ivars().folder.root() {
            return;
        }
        let parent: Option<&AnyObject> = parent.as_deref().map(|p| p.as_ref());
        let set = |indexes: &[usize]| {
            let set = NSMutableIndexSet::new();
            for index in indexes {
                set.addIndex(*index);
            }
            set
        };
        let none = NSTableViewAnimationOptions::empty();
        view.beginUpdates();
        // SAFETY: The parent is nil for the root or an item the data source handed this view, and the indexes are
        // those of the rows it showed before and shows now.
        unsafe {
            if !changes.removed.is_empty() {
                view.removeItemsAtIndexes_inParent_withAnimation(&set(&changes.removed), parent, none);
            }
            if !changes.inserted.is_empty() {
                view.insertItemsAtIndexes_inParent_withAnimation(&set(&changes.inserted), parent, none);
            }
        }
        view.endUpdates();
        if !changes.removed.is_empty() {
            self.ivars().stale.borrow_mut().push(dir.to_path_buf());
        }
        for entry in changes.redrawn.iter().filter_map(|i| entries.get(*i)) {
            let item = self.item_for(entry);
            // SAFETY: The item is one the data source handed this view.
            unsafe { view.reloadItem(Some(&item)) };
        }
    }

    /// Opens the folders among `entries`, and the folders inside them as they are read.
    fn open_inside(&self, view: &NSOutlineView, entries: &[Entry]) {
        let _cascade = FlagGuard::raise(&self.ivars().cascade);
        for entry in entries.iter().filter(|e| e.can_expand()) {
            let item = self.item_for(entry);
            // SAFETY: The item is one the data source handed this view for a row of the folder just shown.
            unsafe { view.expandItem_expandChildren(Some(&item), true) };
        }
    }

    /// Asks the view for the rows of `dir` again, and of the folders inside.
    fn reload_folder(&self, view: &NSOutlineView, dir: &Path) {
        self.ivars().stale.borrow_mut().push(dir.to_path_buf());
        if dir == self.ivars().folder.root() {
            // SAFETY: Nil stands for the root, whose children the data source answers for.
            unsafe { view.reloadItem_reloadChildren(None, true) };
        } else if let Some(item) = self.item_of(dir) {
            // SAFETY: The item is one the data source handed to this view, kept alive by the source.
            unsafe { view.reloadItem_reloadChildren(Some(&item), true) };
        }
    }

    pub(crate) fn run(&self, effect: Effect) {
        let workspace = self.ivars().workspace;
        let host = crate::host::open_host();
        match effect {
            Effect::Toggle => {}
            Effect::Preview(path) => host.open_file(workspace, &path, true),
            Effect::Open(path) => host.open_file(workspace, &path, false),
            Effect::OpenBeside(path) => host.open_beside(workspace, &path, Side::Right),
            Effect::OpenBelow(path) => host.open_beside(workspace, &path, Side::Below),
            Effect::OpenAsPreview(path) => host.open_as_preview(workspace, &path),
            Effect::OpenInBrowserTab(path) => host.open_in_browser_tab(workspace, &path),
            Effect::RevealInFinder(paths) => {
                let urls: Vec<_> = paths.iter().map(|path| file_url(path)).collect();
                NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&urls));
            }
            Effect::Copy(text) => copy_text(&text),
            Effect::ShowHistory(path) => host.show_file_history(workspace, &path),
            Effect::MoveToTrash(paths) => {
                let mut failed = Vec::new();
                for path in paths {
                    let moved =
                        NSFileManager::defaultManager().trashItemAtURL_resultingItemURL_error(&file_url(&path), None);
                    if let Err(error) = moved {
                        ide_core::diag::report("moving to the Trash", error.localizedDescription());
                        failed.push((path, error.localizedDescription().to_string()));
                    }
                }
                if let Some((message, detail)) = trash_warning(&failed) {
                    warn(self.mtm(), &message, &detail);
                }
            }
            Effect::Delete(paths) => self.delete_entries(paths),
            Effect::AskName { naming, title, current } => self.ask_name(&naming, title, &current),
            Effect::Create { path, kind } => self.create_entry(path, kind),
            Effect::Rename { from, to } => self.rename_entry(from, to),
            Effect::Fail { message, detail } => warn(self.mtm(), &message, &detail),
        }
    }

    fn ask_name(&self, naming: &Naming, title: &str, current: &str) {
        let Some(name) = ask_name(self.mtm(), title, current) else {
            return;
        };
        let target = match naming {
            Naming::Rename { path } => Some(path.with_file_name(&name)),
            Naming::Create { .. } => None,
        };
        let (id, naming) = (self.ivars().id, naming.clone());
        ide_ui_common::disk::asked(
            &ide_core::lane::READS,
            "looking whether a name is taken",
            move || target.is_some_and(|target| target.exists()),
            move |taken| {
                crate::panel::with(id, |source| {
                    if let Some(effect) = Model::named(&naming, &name, |_| taken) {
                        source.run(effect);
                    }
                });
            },
        );
    }

    /// What the row `path` is on disk, as the tree last read it.
    pub(crate) fn kind_of(&self, path: &Path) -> Option<Kind> {
        self.ivars().model.borrow().kind(path)
    }
}

/// `dirs` without those inside another of them, once each.
fn outermost(mut dirs: Vec<PathBuf>) -> Vec<PathBuf> {
    dirs.sort();
    dirs.dedup();
    let mut out: Vec<PathBuf> = Vec::new();
    for dir in dirs {
        // Sorted by component, a folder comes right before what lies inside it.
        if out.last().is_none_or(|last| !is_inside(&dir, last)) {
            out.push(dir);
        }
    }
    out
}

pub(crate) fn create(path: &Path, kind: Kind) -> std::io::Result<()> {
    match kind {
        Kind::Folder => std::fs::create_dir(path),
        Kind::File => std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map(|_| ()),
    }
}

/// The most files a warning about the Trash names.
const MOST_NAMED: usize = 6;

/// What to warn of when the files in `failed` did not go to the Trash, each with the reason: the first as the message,
/// the others below it; nothing when all went.
fn trash_warning(failed: &[(PathBuf, String)]) -> Option<(String, String)> {
    let mut lines = failed.iter().take(MOST_NAMED).map(|(path, reason)| {
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
        tf(
            "„{}“ ließ sich nicht in den Papierkorb legen: {}",
            &[&*name, reason.as_str()],
        )
    });
    let message = lines.next()?;
    let mut others: Vec<String> = lines.collect();
    if failed.len() > MOST_NAMED {
        others.push("…".into());
    }
    Some((message, others.join("\n")))
}

fn file_url(path: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&ns(&path.to_string_lossy()))
}

fn copy_text(text: &str) {
    let pasteboard = NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    pasteboard.setString_forType(&ns(text), constant!(NSPasteboardTypeString));
}

/// Asks for a file name; `None` if the user cancels or leaves it empty, or it holds a slash.
fn ask_name(mtm: MainThreadMarker, title: &str, current: &str) -> Option<String> {
    let field = NSTextField::textFieldWithString(&ns(current), mtm);
    ide_ui_common::scale::follow(&field);
    field.setFrame(NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(
            ide_ui_common::ui_size::scaled(260.0),
            ide_ui_common::ui_size::scaled(24.0),
        ),
    ));
    let response = Alert::new(mtm, title)
        .button(t("OK"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain)
        .accessory(&field)
        .focus(&field)
        .run_modal();
    if !first(response) {
        return None;
    }
    valid_name(&field.stringValue().to_string())
}

#[cfg(test)]
mod tests {
    use ide_core::testing::Scratch;

    use super::*;

    fn kind_of(path: &Path) -> Option<Kind> {
        let meta = std::fs::metadata(path).ok()?;
        Some(if meta.is_dir() { Kind::Folder } else { Kind::File })
    }

    #[test]
    fn files_that_did_not_go_to_the_trash_are_named_once_together() {
        let failed: Vec<(PathBuf, String)> = (0..9)
            .map(|n| (format!("/p/{n}.rs").into(), format!("reason {n}")))
            .collect();
        assert_eq!(trash_warning(&[]), None);
        let (message, detail) = trash_warning(&failed[..1]).unwrap();
        assert!(message.contains("0.rs") && message.contains("reason 0"), "{message}");
        assert_eq!(detail, "");
        let (_, detail) = trash_warning(&failed[..MOST_NAMED]).unwrap();
        assert_eq!(detail.lines().count(), MOST_NAMED - 1);
        let (_, detail) = trash_warning(&failed).unwrap();
        assert_eq!(detail.lines().last(), Some("…"));
        assert_eq!(detail.lines().count(), MOST_NAMED);
    }

    #[test]
    fn a_new_file_or_folder_is_made_and_then_known_as_such() {
        let scratch = Scratch::new("files-create");
        let file = scratch.path().join("a.txt");
        let folder = scratch.path().join("sub");
        assert_eq!(kind_of(&file), None);
        create(&file, Kind::File).unwrap();
        create(&folder, Kind::Folder).unwrap();
        assert_eq!(kind_of(&file), Some(Kind::File));
        assert_eq!(kind_of(&folder), Some(Kind::Folder));
    }

    #[test]
    fn of_folders_inside_one_another_only_the_outer_one_stays() {
        let dirs = ["/p/a/b", "/p/c", "/p/a", "/p/ab", "/p/a"].map(PathBuf::from).to_vec();
        assert_eq!(outermost(dirs), ["/p/a", "/p/ab", "/p/c"].map(PathBuf::from).to_vec());
    }

    #[test]
    fn the_root_holds_every_folder_and_nothing_stays_of_nothing() {
        assert!(outermost(Vec::new()).is_empty());
        let dirs = ["/p/x", "/", "/q"].map(PathBuf::from).to_vec();
        assert_eq!(outermost(dirs), [PathBuf::from("/")]);
    }

    #[test]
    fn a_folder_whose_name_continues_another_is_not_inside_it() {
        let dirs = ["/p/a-b/c", "/p/a", "/p/a.d", "/p/a-b"].map(PathBuf::from).to_vec();
        assert_eq!(
            outermost(dirs),
            ["/p/a", "/p/a-b", "/p/a.d"].map(PathBuf::from).to_vec()
        );
    }

    #[test]
    fn deep_folders_under_one_open_folder_go_with_it_whatever_their_order() {
        let dirs = ["/p/a/b/c/d", "/p/a/b", "/p/z/y", "/p/a/b/c", "/p/z/y/x"]
            .map(PathBuf::from)
            .to_vec();
        assert_eq!(outermost(dirs), ["/p/a/b", "/p/z/y"].map(PathBuf::from).to_vec());
    }

    #[test]
    fn nothing_is_made_inside_a_folder_that_is_not_there() {
        let scratch = Scratch::new("files-no-parent");
        let missing = scratch.path().join("missing");
        assert!(create(&missing.join("a.txt"), Kind::File).is_err());
        assert!(create(&missing.join("sub"), Kind::Folder).is_err());
        assert_eq!(kind_of(&missing), None);
    }

    #[test]
    fn creating_never_overwrites_what_is_there() {
        let scratch = Scratch::new("files-exists");
        let file = scratch.path().join("a.txt");
        std::fs::write(&file, "kept").unwrap();
        assert!(create(&file, Kind::File).is_err());
        assert!(create(scratch.path(), Kind::Folder).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "kept");
    }
}

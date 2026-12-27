//! The menus of the workspaces panel: "+" with the recent folders, a folder to choose and a remote workspace; a row's
//! context menu, with the connection's items for a remote workspace; and what their items do.

use std::path::{Path, PathBuf};

use ide_ui_common::alert::{Alert, Role, first};
use ide_ui_common::util::{item, ns, separator, set_target};
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSMenu, NSMenuItem, NSModalResponseOK, NSOpenPanel, NSPasteboard, NSPasteboardTypeString, NSTextField, NSWorkspace,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString, NSURL};
use splat_i18n::{t, tf};

use super::{Row, WorkspacesPanel};

const NAME_FIELD: NSSize = NSSize::new(260.0, 24.0);

/// The menu of "+": the recent folders, choosing a folder, and a remote workspace.
pub(super) fn new_workspace_menu(panel: &WorkspacesPanel) -> Retained<NSMenu> {
    let mtm = panel.mtm();
    let menu = NSMenu::new(mtm);
    let recent = panel.open_host().recent_folders();
    ide_ui_common::recent::add_folders(mtm, &menu, recent, sel!(ideWorkspaceOpenRecent:), panel);
    let choose = item(mtm, t("Ordner wählen …"), Some(sel!(ideWorkspaceChooseFolder:)), "");
    set_target(&choose, panel);
    menu.addItem(&choose);
    menu.addItem(&separator(mtm));
    let remote = item(mtm, t("Entfernter Rechner …"), Some(sel!(ideWorkspaceRemote:)), "");
    set_target(&remote, panel);
    menu.addItem(&remote);
    let server = item(mtm, t("Server hinzufügen …"), Some(sel!(ideWorkspaceAddServer:)), "");
    set_target(&server, panel);
    menu.addItem(&server);
    menu
}

impl WorkspacesPanel {
    /// Fills a row's context menu for the row `row`, the one clicked; on no row it stays empty.
    pub(super) fn fill_context_menu(&self, menu: &NSMenu, row: isize) {
        menu.removeAllItems();
        if let Some(Some(server)) = self.heading_at(row) {
            let create = (t("Neuer Arbeitsbereich …"), sel!(ideWorkspaceCreateOn:));
            let remove = (t("Server entfernen"), sel!(ideWorkspaceRemoveServer:));
            let create = self.takes_new(row).then_some(create);
            let kept = (t("Automationen und Abos …"), sel!(ideWorkspaceShowKept:));
            let kept = self.servers_host().keeps(&server).then_some(kept);
            for (title, action) in create.into_iter().chain(kept).chain([remove]) {
                menu.addItem(&about(self, title, action, &server));
            }
            return;
        }
        let Some(target) = self.member_at(row) else { return };
        let id = target.id.get().to_string();
        let mtm = self.mtm();
        let has_folder = target.folder.is_some();
        if target.remote.is_some() {
            for (title, action) in [
                (t("Neu verbinden"), sel!(ideWorkspaceReconnect:)),
                (t("Trennen"), sel!(ideWorkspaceDisconnect:)),
                (t("Verbindung bearbeiten …"), sel!(ideWorkspaceEditConnection:)),
                (
                    &*tf("{} Server …", &[&ide_core::identity().name]),
                    sel!(ideWorkspaceServer:),
                ),
            ] {
                menu.addItem(&about(self, title, action, &id));
            }
            menu.addItem(&separator(mtm));
        }
        let entries = [
            (t("Arbeitsbereich umbenennen …"), sel!(ideWorkspaceRename:), true),
            (t("Im Finder zeigen"), sel!(ideWorkspaceReveal:), has_folder),
            (t("Pfad kopieren"), sel!(ideWorkspaceCopyPath:), has_folder),
        ];
        for (title, action, shown) in entries {
            if shown {
                menu.addItem(&about(self, title, action, &id));
            }
        }
        if target.trusted_on_phone {
            let title = t("Vertrauen vom iPhone entziehen");
            menu.addItem(&about(self, title, sel!(ideWorkspaceRevokeTrust:), &id));
        }
        menu.addItem(&separator(mtm));
        let title = t("Arbeitsbereich entfernen");
        menu.addItem(&about(self, title, sel!(ideWorkspaceRemove:), &id));
    }
}

/// An item titled `title` for `action` of `panel` about `subject`, a workspace's id or a server's key, which it names
/// as its row may be another's once the user chooses.
fn about(panel: &WorkspacesPanel, title: &str, action: Sel, subject: &str) -> Retained<NSMenuItem> {
    let entry = item(panel.mtm(), title, Some(action), "");
    set_target(&entry, panel);
    // SAFETY: Any object may be represented; the action reads it back as the string it is.
    unsafe { entry.setRepresentedObject(Some(&ns(subject))) };
    entry
}

/// What the item made by [`about`] is about.
pub(super) fn subject(item: &NSMenuItem) -> Option<String> {
    let subject = item.representedObject()?.downcast::<NSString>().ok()?;
    Some(subject.to_string())
}

/// Asks for a new name of `target`'s workspace; an empty one goes back to the folder's.
pub(super) fn rename(panel: &WorkspacesPanel, target: &Row) {
    let mtm = panel.mtm();
    let current = panel.workspaces_host().name(target.id).unwrap_or_default();
    let field = NSTextField::textFieldWithString(&ns(&current), mtm);
    ide_ui_common::scale::follow(&field);
    field.setFrame(NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(
            ide_ui_common::ui_size::scaled(NAME_FIELD.width),
            ide_ui_common::ui_size::scaled(NAME_FIELD.height),
        ),
    ));
    if let Some(folder) = target.folder.as_deref().and_then(Path::file_name) {
        field.setPlaceholderString(Some(&ns(&folder.to_string_lossy())));
    }
    let response = Alert::new(mtm, t("Arbeitsbereich umbenennen"))
        .informative(t("Leer bleibt der Name des Ordners."))
        .button(t("Umbenennen"), Role::Plain)
        .button(t("Abbrechen"), Role::CancelOnEscape)
        .accessory(&field)
        .focus(&field)
        .run_modal();
    if first(response) {
        panel
            .workspaces_host()
            .rename(target.id, &field.stringValue().to_string());
    }
}

/// Shows `folder` selected in a Finder window.
pub(super) fn reveal(folder: &Path) {
    let url = NSURL::fileURLWithPath(&ns(&folder.to_string_lossy()));
    NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
}

pub(super) fn copy_text(text: &str) {
    let pasteboard = NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    pasteboard.setString_forType(&ns(text), ide_ui_common::constant!(NSPasteboardTypeString));
}

pub fn choose_folder(mtm: MainThreadMarker) -> Option<PathBuf> {
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseDirectories(true);
    panel.setCanChooseFiles(false);
    panel.setAllowsMultipleSelection(false);
    panel.setPrompt(Some(&ns(t("Öffnen"))));
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    panel
        .URL()
        .and_then(|url| url.path())
        .map(|path| PathBuf::from(path.to_string()))
}

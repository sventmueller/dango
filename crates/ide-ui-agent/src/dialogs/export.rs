//! `/export`: the conversation as text, to copy or to save under the name the agent suggests.

use std::path::Path;

use objc2::rc::Retained;
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString, NSSavePanel, NSView};
use splat_i18n::t;

use super::manage::Manage;
use super::model::Exported;
use super::{Open, answer, rows};
use crate::tab::AgentTab;
use ide_ui_common::constant;
use ide_ui_common::util::ns;

/// How much of the conversation the overlay shows before the rest.
const PREVIEW: usize = 4000;

pub(super) fn fill(tab: &AgentTab, open: &Open, backend: &dyn Manage) {
    if !super::needs_session(tab, open, backend) {
        return;
    }
    open.frame.set_waiting();
    backend.export(Box::new(answer(
        tab.mtm,
        open,
        |tab, open, result: Result<Exported, ide_core::explain::Explained>| match result {
            Ok(exported) => show(tab, open, exported),
            Err(why) => rows::failed(tab, open, &why.0),
        },
    )));
}

fn show(tab: &AgentTab, open: &Open, exported: Exported) {
    let mtm = tab.mtm;
    let preview: String = exported.text.chars().take(PREVIEW).collect();
    let shortened = preview.len() < exported.text.len();
    let mut views: Vec<Retained<NSView>> = vec![rows::text(
        mtm,
        if preview.is_empty() {
            t("Die Unterhaltung ist noch leer.")
        } else {
            &preview
        },
    )];
    if shortened {
        views.push(rows::text(mtm, t("… gekürzt; Kopieren und Sichern nehmen alles.")));
    }
    open.frame.set_rows(&views);
    if exported.text.is_empty() {
        return open.frame.set_buttons(&[]);
    }
    let text = exported.text.clone();
    let copy = rows::button(mtm, open, t("Kopieren"), move |_| {
        let pasteboard = NSPasteboard::generalPasteboard();
        pasteboard.clearContents();
        pasteboard.setString_forType(&ns(&text), constant!(NSPasteboardTypeString));
    });
    let save = rows::button(mtm, open, t("Sichern …"), move |tab| save_as(tab, &exported));
    open.frame
        .set_buttons(&[crate::ui::view(&copy), crate::ui::view(&save)]);
}

/// Asks where to save the conversation, then writes it there on the disk lane.
fn save_as(tab: &AgentTab, exported: &Exported) {
    let Some(path) = save_path(tab, &exported.file_name) else {
        return;
    };
    let text = exported.text.clone();
    let controller = tab.controller();
    let _ = ide_core::lane::DISK.ask(
        move || write_whole(&path, text.as_bytes()),
        move |written| {
            if !matches!(written, Some(Ok(()))) {
                ide_ui_common::util::main_soon(move || {
                    if let Some(controller) = controller {
                        ide_ui_common::workspace_host::Notices::show_notice(
                            &controller,
                            t("Die Unterhaltung ließ sich nicht sichern."),
                        );
                    }
                });
            }
        },
    );
}

/// Writes `bytes` as the file at `path`, which may exist.
fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    ide_core::main_guard::blocking("saving a conversation");
    ide_core::atomic_write::write_chosen(path, bytes)
}

/// Where the user saves the conversation, offered under `file_name`; none when the save panel is cancelled.
fn save_path(tab: &AgentTab, file_name: &str) -> Option<std::path::PathBuf> {
    #[cfg(feature = "selftest")]
    if std::env::var_os("IDE_SELFTEST").is_some() {
        return Some(selftest_probe::save_path(file_name));
    }
    let panel = NSSavePanel::savePanel(tab.mtm);
    panel.setNameFieldStringValue(&ns(file_name));
    if panel.runModal() != objc2_app_kit::NSModalResponseOK {
        return None;
    }
    panel
        .URL()
        .and_then(|url| url.path())
        .map(|p| std::path::PathBuf::from(p.to_string()))
}

#[cfg(feature = "selftest")]
mod selftest_probe;

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    use super::write_whole;

    #[test]
    fn a_saved_conversation_replaces_a_file_whole_and_keeps_its_permissions_and_link() {
        let folder = ide_core::testing::Scratch::new("export");
        let (file, link) = (folder.path().join("talk.md"), folder.path().join("link.md"));
        std::fs::write(&file, "old").expect("the file");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o640)).expect("its permissions");
        std::os::unix::fs::symlink("talk.md", &link).expect("the link");
        let before = std::fs::metadata(&file).expect("the file").ino();
        write_whole(&link, b"new").expect("saving");
        let after = std::fs::metadata(&file).expect("the file");
        assert_ne!(after.ino(), before, "the old file was not written over in place");
        assert_eq!(after.permissions().mode() & 0o777, 0o640);
        assert!(link.is_symlink());
        assert_eq!(std::fs::read(&file).expect("the file"), b"new");
    }

    #[test]
    fn a_link_that_leads_nowhere_is_not_replaced_by_the_conversation() {
        let folder = ide_core::testing::Scratch::new("export-new");
        let link = folder.path().join("link.md");
        std::os::unix::fs::symlink("talk.md", &link).expect("the link");
        assert!(write_whole(&link, b"new").is_err());
        assert!(link.is_symlink());
        assert!(!folder.path().join("talk.md").exists());
    }
}

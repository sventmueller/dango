//! Opens a file the user attached to a message in the app that shows its kind, from a copy only the user can read.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use dispatch2::MainThreadBound;
use ide_central::drafts::name_of;
use ide_central::model::talk::Conversation;
use ide_central::wire::{AttachedFile, Call};
use ide_core::explain::{Explain, Explained};
use ide_ui_common::util::{main_soon, ns, spawn};
use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::NSWorkspace;
use objc2_foundation::NSURL;
use splat_i18n::{t, tf};

use super::HubView;
use crate::host::ask;

/// The folder in the user's temporary one.
const FOLDER: &str = "hub-attachments";

/// Deletes in the background the copies of files whose messages `held` shows to be gone from the conversation.
pub fn sweep(held: &Conversation) {
    let ids: BTreeSet<u64> = held.entries.iter().map(|entry| entry.id).collect();
    // Of what came before the entries read so far nothing is known.
    let unread = if held.earlier {
        ids.first().copied().unwrap_or(u64::MAX)
    } else {
        0
    };
    let started = spawn("central-said-sweep", move || {
        let folder = std::env::temp_dir().join(FOLDER);
        if let Err(error) = delete(&folder, |entry| entry < unread || ids.contains(&entry)) {
            ide_core::diag::report("deleting the opened copies of attachments", error);
        }
    });
    if let Err(Explained(why)) = started {
        ide_core::diag::report("deleting the opened copies of attachments", why);
    }
}

/// Deletes the copies in `folder` but those of the entries `is_kept` names.
fn delete(folder: &Path, is_kept: impl Fn(u64) -> bool) -> io::Result<()> {
    ide_core::main_guard::blocking("deleting the opened copies of attachments");
    for copy in ide_core::atomic_write::entries(folder)? {
        let name = copy.file_name().map(|name| name.to_string_lossy().into_owned());
        let entry = name.as_deref().and_then(|name| name.split_once('-')?.0.parse().ok());
        if !entry.is_some_and(&is_kept) {
            std::fs::remove_dir_all(&copy)?;
        }
    }
    Ok(())
}

/// Has the server send the file `id` of the entry `entry` and opens it.
pub(super) fn open(view: &HubView, entry: u64, id: String) {
    let (mtm, me) = (view.mtm(), Weak::from(view));
    let folder = std::env::temp_dir().join(FOLDER).join(format!("{entry}-{id}"));
    ask::<AttachedFile>(Call::ReadSaidFile { entry, file: id }, move |file| match file {
        Ok(file) => copy(mtm, me, file, folder),
        Err(Explained(why)) => fail(&me, why),
    });
}

fn fail(view: &Weak<HubView>, why: String) {
    if let Some(view) = view.load()
        && let Some(ui) = view.ivars().ui.get()
    {
        ui.message.failed(why);
    }
}

fn copy(mtm: MainThreadMarker, view: Weak<HubView>, file: AttachedFile, folder: PathBuf) {
    let slot = Rc::new(RefCell::new(Some(view)));
    let back = MainThreadBound::new(Rc::clone(&slot), mtm);
    let started = spawn("central-said-file", move || {
        let written = written(&file, folder);
        main_soon(move || {
            let Some(mtm) = MainThreadMarker::new() else { return };
            let Some(view) = back.into_inner(mtm).take() else {
                return;
            };
            match written {
                Ok(path) => {
                    let url = NSURL::fileURLWithPath(&ns(&path.to_string_lossy()));
                    if !NSWorkspace::sharedWorkspace().openURL(&url) {
                        fail(&view, t("Kein Programm öffnet diese Datei.").to_owned());
                    }
                }
                Err(Explained(why)) => fail(&view, why),
            }
        });
    });
    if let (Err(Explained(why)), Some(view)) = (started, slot.take()) {
        fail(&view, why);
    }
}

/// Where in `folder` the copy of `file` lies; one that is there already may be open and stays as it is.
fn written(file: &AttachedFile, folder: PathBuf) -> Result<PathBuf, Explained> {
    ide_core::main_guard::blocking("writing an attachment to open it");
    let unwritten = |why: &str| Explained(tf("Der Anhang ließ sich nicht öffnen: {}", &[why]));
    let path = folder.join(name_of(file.name.as_ref())?);
    if path.exists() {
        return Ok(path);
    }
    let content = STANDARD.decode(&file.content);
    let content = content.map_err(|why| unwritten(&why.to_string()))?;
    std::fs::create_dir_all(&folder).map_err(|why| unwritten(&why.explain()))?;
    ide_core::atomic_write::write_private(&path, &content).map_err(|why| unwritten(&why.explain()))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn a_copy_lies_in_its_folder_for_the_user_alone_and_is_not_written_over() {
        let folder = ide_core::testing::scratch("central-said-file").join("1-a");
        let file = |name: &str, content: &str| AttachedFile {
            name: name.into(),
            content: content.into(),
        };
        let path = written(&file("../../a.txt", "SGFsbG8="), folder.clone()).expect("the copy");
        assert_eq!(path, folder.join("a.txt"));
        assert_eq!(std::fs::read(&path).expect("the copy"), b"Hallo");
        let mode = std::fs::metadata(&path).expect("the copy").permissions().mode();
        assert_eq!(mode & 0o177, 0, "neither others read it nor does it run");
        written(&file("a.txt", "SGk="), folder.clone()).expect("the copy");
        assert_eq!(std::fs::read(&path).expect("the copy"), b"Hallo");
        assert!(written(&file("b.txt", "%%"), folder).is_err());
    }
    #[test]
    fn a_copy_goes_with_its_message() {
        let folder = ide_core::testing::scratch("central-said-sweep").join("copies");
        delete(&folder, |_| false).expect("no copy was made yet");
        for name in ["1-a", "2-b", "12-c", "other"] {
            std::fs::create_dir_all(folder.join(name)).expect("a folder");
            std::fs::write(folder.join(name).join("a.txt"), "x").expect("a copy");
        }
        delete(&folder, |entry| entry == 12).expect("deleted");
        let left = ide_core::atomic_write::entries(&folder).expect("the copies");
        assert_eq!(left, [folder.join("12-c")]);
        delete(&folder, |_| false).expect("deleted");
        assert!(ide_core::atomic_write::entries(&folder).expect("the copies").is_empty());
    }
}

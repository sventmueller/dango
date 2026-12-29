//! Writes everything the central workspace remembers into a folder the user picks.

use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use dispatch2::MainThreadBound;
use ide_central::wire::{Call, Export, ExportedFile};
use ide_core::atomic_write;
use ide_core::explain::{Explain, Explained};
use ide_ui_common::util::{main_soon, ns, spawn};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSModalResponseOK, NSOpenPanel};
use splat_i18n::{t, tf};

use crate::host::ask;

type Then = Box<dyn FnOnce(Result<PathBuf, Explained>)>;

/// The folder to export into; none where the user picks none.
pub(super) fn pick(mtm: MainThreadMarker) -> Option<PathBuf> {
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseDirectories(true);
    panel.setCanChooseFiles(false);
    panel.setCanCreateDirectories(true);
    panel.setPrompt(Some(&ns(t("Exportieren"))));
    panel.setMessage(Some(&ns(t(
        "Anweisungen, Notizen und der Verlauf werden dort als Markdown-Dateien in einen neuen Ordner geschrieben.",
    ))));
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    let path = panel.URL()?.path()?;
    Some(PathBuf::from(path.to_string()))
}

/// Reads all of it from the server and writes it into a new folder in `parent`, which `then` hears of.
pub(super) fn run(mtm: MainThreadMarker, parent: PathBuf, then: impl FnOnce(Result<PathBuf, Explained>) + 'static) {
    more(mtm, None, Rc::default(), parent, Box::new(then));
}

fn more(mtm: MainThreadMarker, next: Option<u64>, files: Rc<RefCell<Vec<ExportedFile>>>, parent: PathBuf, then: Then) {
    ask(
        Call::Export { next },
        move |answer: Result<Export, Explained>| match answer {
            Err(why) => then(Err(why)),
            Ok(answer) => {
                files.borrow_mut().extend(answer.files);
                // A server that names no later part ends it, so it never asks for the same one forever.
                match answer.next.filter(|after| next.is_none_or(|next| *after > next)) {
                    Some(next) => more(mtm, Some(next), files, parent, then),
                    None => write(mtm, files.take(), parent, then),
                }
            }
        },
    );
}

fn write(mtm: MainThreadMarker, files: Vec<ExportedFile>, parent: PathBuf, then: Then) {
    let slot = Rc::new(RefCell::new(Some(then)));
    let done = MainThreadBound::new(Rc::clone(&slot), mtm);
    let started = spawn("central-export", move || {
        let written = written(&parent, &files)
            .map_err(|why| Explained(tf("Der Export ließ sich nicht schreiben: {}", &[&why.explain()])));
        main_soon(move || {
            let Some(mtm) = MainThreadMarker::new() else { return };
            if let Some(then) = done.into_inner(mtm).take() {
                then(written);
            }
        });
    });
    if let Err(why) = started
        && let Some(then) = slot.take()
    {
        then(Err(why));
    }
}

/// Writes `files` into a folder in `parent` that did not exist before.
fn written(parent: &Path, files: &[ExportedFile]) -> io::Result<PathBuf> {
    let folder = fresh(parent)?;
    for file in files {
        // Only the last part of a name counts, so none leads out of the folder.
        let name = Path::new(&file.name).file_name();
        let name = name.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidFilename))?;
        atomic_write::write_private(&folder.join(name), file.text.as_bytes())?;
    }
    Ok(folder)
}

fn fresh(parent: &Path) -> io::Result<PathBuf> {
    ide_core::main_guard::blocking("making the folder of an export");
    let name = t("Zentrale");
    for number in 1..1000 {
        let folder = parent.join(if number == 1 {
            name.to_owned()
        } else {
            format!("{name} {number}")
        });
        match std::fs::create_dir(&folder) {
            Err(why) if why.kind() == io::ErrorKind::AlreadyExists => {}
            made => return made.map(|()| folder),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> ExportedFile {
        ExportedFile {
            name: name.into(),
            text: "x\n".into(),
        }
    }

    #[test]
    fn every_export_gets_a_folder_of_its_own_and_no_name_leads_out_of_it() {
        let parent = ide_core::testing::scratch("central-export");
        let first = written(&parent, &[file("Notizen.md"), file("../../out.md")]).expect("the first export");
        let second = written(&parent, &[file("Notizen.md")]).expect("the second export");
        let names = |folder: &Path| {
            let entries = std::fs::read_dir(folder).expect("the folder");
            let mut names: Vec<_> = entries.map(|entry| entry.expect("an entry").file_name()).collect();
            names.sort();
            names
        };
        assert_ne!(first, second);
        assert_eq!(names(&first), ["Notizen.md", "out.md"]);
        assert_eq!(names(&second), ["Notizen.md"]);
        assert!(written(&parent, &[file("..")]).is_err());
    }
}

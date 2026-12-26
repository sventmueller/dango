//! The third part of the `remote` scenario (phase 16, stage 3): the file list makes a file on the server, the editor
//! saves it there, and the file list renames it, makes a folder and deletes both again (E211); after each step the
//! scenario asks the server for the checksum of what it holds, which does not trust the copy. It leaves the folder
//! there as it found it.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use ide_core::LockIgnoringPoison;
use ide_ui_remote::Remote;
use objc2::rc::Retained;
use objc2_foundation::NSRange;
use splat_i18n::t;

use super::{CONNECT, SCENARIO};
use crate::selftest::helpers::{type_at, wait_within};
use crate::selftest::{check, give_up};
use crate::window::WindowController;

/// What the scenario types into the file it made.
const TYPED: &str = "written by the remote self-test\n";

/// The names of what the scenario makes there, unique to this run.
struct Names {
    file: PathBuf,
    renamed: PathBuf,
    folder: PathBuf,
}

impl Names {
    fn of(base: &Path) -> Names {
        let stem = format!("ide-selftest-{}", std::process::id());
        Names {
            file: base.join(format!("{stem}.txt")),
            renamed: base.join(format!("{stem}-renamed.txt")),
            folder: base.join(format!("{stem}-folder")),
        }
    }
}

/// The steps that change files there, then `then`.
pub(super) fn run(controller: Retained<WindowController>, remote: Rc<Remote>, then: impl FnOnce() + 'static) {
    let names = Rc::new(Names::of(&remote.base));
    let made = ide_ui_files::probe::create(controller.context().files(), &*controller, &names.file, false);
    check("the file list makes a file", made, names.file.display().to_string());
    let probe = names.clone();
    wait_within(
        CONNECT,
        move || probe.file.is_file(),
        move |landed| {
            let file = names.file.clone();
            there(remote.clone(), file.clone(), move |sum| {
                check(
                    "a new file of the file list is made on the server and lands in the copy",
                    landed && sum.as_deref() == Some(sum_of(b"").as_str()),
                    format!("{} {sum:?}", file.display()),
                );
                let titles = ide_ui_files::probe::menu_titles(controller.context().files(), &*controller, &file);
                check(
                    "its menu deletes on the server in place of the Trash",
                    titles.iter().any(|title| title == t("Löschen …"))
                        && !titles.iter().any(|title| title == t("In den Papierkorb legen")),
                    format!("{titles:?}"),
                );
                saved(controller, remote, names, then);
            });
        },
    );
}

/// The editor saves the new file on the server.
fn saved(controller: Retained<WindowController>, remote: Rc<Remote>, names: Rc<Names>, then: impl FnOnce() + 'static) {
    controller.tabs().open_file(&names.file);
    let (probe, file) = (controller.clone(), names.file.clone());
    wait_within(
        CONNECT,
        move || super::copy::editor_of(&probe, &file).is_some(),
        move |shown| {
            let Some(view) = super::copy::editor_of(&controller, &names.file).filter(|_| shown) else {
                return give_up(SCENARIO, "the new file of the copy opens in an editor");
            };
            check(
                "the editor lets the user change a file of the copy",
                view.isEditable() && view.document().read_only().is_none(),
                format!("{:?}", view.document().read_only()),
            );
            type_at(&view, NSRange::new(0, 0), TYPED);
            ide_ui_editor::probe::save_view(&view);
            let probe = view.clone();
            wait_within(
                CONNECT,
                move || !probe.document().is_dirty() && !ide_ui_editor::probe::writing(&probe),
                move |done| {
                    let file = names.file.clone();
                    there(remote.clone(), file.clone(), move |sum| {
                        let here = std::fs::read_to_string(&file).unwrap_or_default();
                        check(
                            "saving writes the file on the server, and the copy holds what it wrote",
                            done && sum.as_deref() == Some(sum_of(TYPED.as_bytes()).as_str()) && here == TYPED,
                            format!("{sum:?}, here {here:?}, dirty {}", view.document().is_dirty()),
                        );
                        check(
                            "the copy stays read-only after the save",
                            std::fs::OpenOptions::new().append(true).open(&file).is_err(),
                            "",
                        );
                        renamed(controller, remote, names, then);
                    });
                },
            );
        },
    );
}

/// The file list renames the file and makes a folder on the server.
fn renamed(
    controller: Retained<WindowController>,
    remote: Rc<Remote>,
    names: Rc<Names>,
    then: impl FnOnce() + 'static,
) {
    ide_ui_files::probe::rename(controller.context().files(), &*controller, &names.file, &names.renamed);
    ide_ui_files::probe::create(controller.context().files(), &*controller, &names.folder, true);
    let probe = names.clone();
    wait_within(
        CONNECT,
        move || probe.renamed.is_file() && !probe.file.exists() && probe.folder.is_dir(),
        move |landed| {
            let (old, new) = (names.file.clone(), names.renamed.clone());
            there(remote.clone(), old.clone(), move |before| {
                there(remote.clone(), new.clone(), move |after| {
                    check(
                        "the file list renames on the server and makes a folder there, and the copy follows",
                        landed && before.is_none() && after.as_deref() == Some(sum_of(TYPED.as_bytes()).as_str()),
                        format!("{before:?} -> {after:?}"),
                    );
                    deleted(controller, remote, names, then);
                });
            });
        },
    );
}

/// The file list deletes the renamed file and the folder on the server, as it does once the user confirmed.
fn deleted(
    controller: Retained<WindowController>,
    remote: Rc<Remote>,
    names: Rc<Names>,
    then: impl FnOnce() + 'static,
) {
    ide_ui_files::probe::delete(controller.context().files(), &*controller, &names.renamed);
    ide_ui_files::probe::delete(controller.context().files(), &*controller, &names.folder);
    let probe = names.clone();
    wait_within(
        CONNECT,
        move || !probe.renamed.exists() && !probe.folder.exists(),
        move |gone| {
            let file = names.renamed.clone();
            there(remote.clone(), file.clone(), move |sum| {
                check(
                    "the file list deletes on the server, and the copy follows",
                    gone && sum.is_none(),
                    format!("{} {sum:?}", file.display()),
                );
                drop(controller);
                then();
            });
        },
    );
}

/// Asks the server on the workspace's queue for the checksum of what `path` of the copy holds there, `None` for
/// nothing there; `answered` hears it on the main thread.
pub(super) fn there(remote: Rc<Remote>, path: PathBuf, answered: impl FnOnce(Option<String>) + 'static) {
    let mirror = remote.mirror();
    let slot: Arc<Mutex<Option<Option<String>>>> = Arc::default();
    let put = slot.clone();
    let queued = remote.store().lane().ask(
        move || mirror.checksum_there(&path),
        move |result| {
            let sum = match result {
                Some(Ok(sum)) => sum,
                Some(Err(error)) => Some(format!("<{error}>")),
                None => Some("<the queue failed>".to_string()),
            };
            *put.lock_ignoring_poison() = Some(sum);
        },
    );
    if queued.is_err() {
        return give_up(SCENARIO, "the workspace's queue takes a question for the server");
    }
    let probe = slot.clone();
    wait_within(
        CONNECT,
        move || probe.lock_ignoring_poison().is_some(),
        move |_| {
            let sum = slot.lock_ignoring_poison().take();
            answered(sum.unwrap_or_else(|| Some("<no answer>".to_string())));
        },
    );
}

/// The checksum the server tells for a file holding `bytes`.
pub(super) fn sum_of(bytes: &[u8]) -> String {
    ide_document::Checksum::of(bytes).hex()
}
